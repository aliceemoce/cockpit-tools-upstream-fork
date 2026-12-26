//! 本地 wuxian-assistant 无感 HTTP 服务 — 对齐原版 `seamless_server.py`。
//!
//! 注入到 Cursor 的 JS 通过 http://127.0.0.1:<port>/api/* 读写 token / 配额 / 自动换号。
//! Cockpit 启动后在后台线程监听端口，前端 toggle 可启停。

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU16, Ordering};
use std::thread;
use std::time::Duration;

use serde_json::{json, Value};

use crate::modules::logger;
use crate::modules::xubei_renewal_prefs;

/// 默认端口列表（与原版一致）。
const DEFAULT_PORTS: &[u16] = &[
    14520, 14521, 14522, 14523, 14524, 35420, 35421, 35422, 35423, 35424,
];

static RUNNING: AtomicBool = AtomicBool::new(false);
static ACTIVE_PORT: AtomicU16 = AtomicU16::new(0);
/// 用于优雅关闭的共享标志。
static SHUTDOWN: AtomicBool = AtomicBool::new(false);
/// 兼容旧状态接口的字段。0043 起 Cockpit 不再接管外部监听，因此运行时始终为 false。
static ADOPTED_EXTERNAL: AtomicBool = AtomicBool::new(false);

// ─── 状态文件路径 ───

fn wuxian_dir() -> PathBuf {
    dirs::home_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join(".wuxian-assistant")
}

fn state_path() -> PathBuf {
    wuxian_dir().join("seamless_state.json")
}

fn load_state() -> Value {
    let p = state_path();
    if !p.is_file() {
        // 模块一修复（病根A）：文件缺失时只返回内存态，绝不构造 `auto_switch: false` 哨兵值。
        // 否则 ack-new / pending-resume / resume-done 三个端点会 load_state -> save_state 把
        // false 写回磁盘固化（偷关主因）。调用方应以 auto_switch_pref.json / config.json 用户偏好为准。
        return json!({ "config": { "enabled": true } });
    }
    std::fs::read_to_string(&p)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_else(|| {
            // 解析失败：同样不表态 auto_switch，避免 false 污染下游并被 save_state 固化。
            logger::log_warn(
                "[偷关防御] seamless_state.json 解析失败，按内存态返回，不构造 auto_switch=false",
            );
            json!({ "config": { "enabled": true } })
        })
}

fn save_state(st: &Value) {
    let p = state_path();
    let _ = std::fs::create_dir_all(p.parent().unwrap());
    let tmp = p.with_extension("tmp");
    if let Ok(s) = serde_json::to_string_pretty(st) {
        let _ = std::fs::write(&tmp, s);
        let _ = std::fs::rename(&tmp, &p);
    }
}

/// Cursor 应用数据根目录（与 /api/ratelimit-check 同一路径约定：`%APPDATA%\Cursor`）。
fn cursor_root() -> PathBuf {
    dirs::home_dir()
        .unwrap_or_default()
        .join("AppData")
        .join("Roaming")
        .join("Cursor")
}

fn load_auto_switch_pref() -> bool {
    // 规则5：与 xubei_renewal_prefs::resolve_auto_switch_enabled 同一优先级链。
    // pref > config.json > 默认 true；绝不把 seamless_state.config.auto_switch 当判据。
    xubei_renewal_prefs::resolve_auto_switch_enabled()
}

/// 延迟到点判定（0024）：state 无 `resume_available_at_ms` → 未设延迟，视为可下发
/// （与旧行为逐字一致）；有字段则必须 `now_ms >= available_at_ms` 才可下发。
fn resume_delay_reached(now_ms: i64, available_at_ms: Option<i64>) -> bool {
    match available_at_ms {
        Some(at) => now_ms >= at,
        None => true,
    }
}

// ─── HTTP 解析 ───

struct HttpRequest {
    method: String,
    path: String,
    body: Value,
}

fn parse_request(stream: &mut TcpStream) -> Option<HttpRequest> {
    let mut buf = [0u8; 8192];
    let n = stream.read(&mut buf).ok()?;
    if n == 0 {
        return None;
    }
    let raw = String::from_utf8_lossy(&buf[..n]);
    let first_line = raw.lines().next()?;
    let parts: Vec<&str> = first_line.split_whitespace().collect();
    if parts.len() < 2 {
        return None;
    }
    let method = parts[0].to_uppercase();
    let path = parts[1].split('?').next().unwrap_or("/").to_string();

    // 解析 body（Content-Length 之后）
    let body = if let Some(cl_pos) = raw.to_lowercase().find("content-length:") {
        let after = &raw[cl_pos + 15..];
        let len_str: String = after.chars().take_while(|c| c.is_ascii_digit()).collect();
        let content_length: usize = len_str.parse().unwrap_or(0);
        if content_length > 0 {
            // 找到 body 起始位置（\r\n\r\n 之后）
            if let Some(body_start) = raw.find("\r\n\r\n") {
                let body_bytes = &buf[body_start + 4..];
                let take = content_length.min(body_bytes.len());
                serde_json::from_slice(&body_bytes[..take]).unwrap_or(json!({}))
            } else {
                json!({})
            }
        } else {
            json!({})
        }
    } else {
        json!({})
    };

    Some(HttpRequest { method, path, body })
}

fn send_json(stream: &mut TcpStream, code: u16, obj: &Value) {
    let body = serde_json::to_string(obj).unwrap_or_default();
    let reason = match code {
        200 => "OK",
        204 => "No Content",
        404 => "Not Found",
        500 => "Internal Server Error",
        _ => "OK",
    };
    let resp = format!(
        "HTTP/1.1 {code} {reason}\r\n\
         Content-Type: application/json; charset=utf-8\r\n\
         Content-Length: {len}\r\n\
         Access-Control-Allow-Origin: *\r\n\
         Access-Control-Allow-Methods: GET, POST, OPTIONS\r\n\
         Access-Control-Allow-Headers: Content-Type\r\n\
         Connection: close\r\n\
         \r\n\
         {body}",
        code = code,
        reason = reason,
        len = body.len(),
        body = body
    );
    let _ = stream.write_all(resp.as_bytes());
    let _ = stream.flush();
}

fn handle_request(stream: &mut TcpStream, req: &HttpRequest) {
    match (req.method.as_str(), req.path.as_str()) {
        ("OPTIONS", _) => {
            send_json(stream, 204, &json!({}));
        }
        ("GET", "/api/ping") | ("GET", "/ping") => {
            send_json(
                stream,
                200,
                &json!({
                    "ok": true,
                    "service": "wuxian-assistant",
                    "owner": "cockpit-tools",
                    "ts": chrono::Utc::now().timestamp(),
                }),
            );
        }
        ("GET", "/api/get-token") => {
            let mut st = load_state();
            let cfg = st
                .get_mut("config")
                .cloned()
                .unwrap_or(json!({"enabled": true}));
            // 规则5：响应里的 auto_switch 是派生态回显，判据只走优先级链，不用 state 里的旧值 OR。
            let auto_switch = load_auto_switch_pref();
            let mut out_cfg = cfg.as_object().cloned().unwrap_or_default();
            out_cfg.insert("enabled".into(), json!(true));
            out_cfg.insert("auto_switch".into(), json!(auto_switch));
            let out = json!({
                "config": out_cfg,
                "accessToken": st.get("accessToken"),
                "refreshToken": st.get("refreshToken"),
                "email": st.get("email"),
                "is_new": st.get("is_new").and_then(|v| v.as_bool()).unwrap_or(false),
                "machineIds": st.get("machineIds"),
                "machineIdsRev": st.get("machineIdsRev").and_then(|v| v.as_u64()).unwrap_or(0),
                "mappings": st.get("mappings").cloned().unwrap_or(json!([])),
            });
            send_json(stream, 200, &out);
        }
        ("POST", "/api/ack-new") => {
            let mut st = load_state();
            if let Some(obj) = st.as_object_mut() {
                obj.insert("is_new".into(), json!(false));
            }
            save_state(&st);
            send_json(stream, 200, &json!({ "ok": true }));
        }
        // 对齐原版：注入 AutoResume 轮询此接口；无端点则「自动发送继续」永远不触发
        ("GET", "/api/pending-resume") => {
            let mut st = load_state();
            let pending = st
                .get("pending_resume")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            let available_at = st.get("resume_available_at_ms").and_then(|v| v.as_i64());
            // 0024：延迟未到点则本次不下发（不改 state）；到点才清掉延迟字段。
            if pending && !resume_delay_reached(chrono::Utc::now().timestamp_millis(), available_at)
            {
                send_json(
                    stream,
                    200,
                    &json!({
                        "ok": true,
                        "pending_resume": false,
                        "resume_text": st.get("resume_text").and_then(|v| v.as_str()).unwrap_or("继续"),
                    }),
                );
                return;
            }
            if pending && available_at.is_some() {
                if let Some(obj) = st.as_object_mut() {
                    obj.remove("resume_available_at_ms");
                }
                save_state(&st);
            }
            send_json(
                stream,
                200,
                &json!({
                    "ok": true,
                    "pending_resume": pending,
                    "resume_text": st.get("resume_text").and_then(|v| v.as_str()).unwrap_or("继续"),
                }),
            );
        }
        ("POST", "/api/pending-resume") => {
            let mut st = load_state();
            if let Some(obj) = st.as_object_mut() {
                if let Some(v) = req.body.get("pending_resume") {
                    obj.insert("pending_resume".into(), json!(v.as_bool().unwrap_or(true)));
                } else {
                    obj.insert("pending_resume".into(), json!(true));
                }
                if let Some(t) = req.body.get("resume_text").and_then(|v| v.as_str()) {
                    let clipped: String = t.chars().take(200).collect();
                    obj.insert("resume_text".into(), json!(clipped));
                } else if obj
                    .get("resume_text")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .is_empty()
                {
                    obj.insert("resume_text".into(), json!("继续"));
                }
            }
            let pending = st
                .get("pending_resume")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            let available_at = st.get("resume_available_at_ms").and_then(|v| v.as_i64());
            // 0024：延迟未到点则回 pending_resume=false（保留本次已写入的 state，不改延迟字段）。
            if pending && !resume_delay_reached(chrono::Utc::now().timestamp_millis(), available_at)
            {
                save_state(&st);
                send_json(
                    stream,
                    200,
                    &json!({
                        "ok": true,
                        "pending_resume": false,
                        "resume_text": st.get("resume_text").and_then(|v| v.as_str()).unwrap_or("继续"),
                    }),
                );
                return;
            }
            if pending && available_at.is_some() {
                if let Some(obj) = st.as_object_mut() {
                    obj.remove("resume_available_at_ms");
                }
            }
            save_state(&st);
            send_json(
                stream,
                200,
                &json!({
                    "ok": true,
                    "pending_resume": pending,
                    "resume_text": st.get("resume_text").and_then(|v| v.as_str()).unwrap_or("继续"),
                }),
            );
        }
        ("POST", "/api/resume-done") => {
            let mut st = load_state();
            if let Some(obj) = st.as_object_mut() {
                obj.insert("pending_resume".into(), json!(false));
                obj.remove("resume_text");
            }
            save_state(&st);
            send_json(stream, 200, &json!({ "ok": true, "pending_resume": false }));
        }
        ("POST", "/api/resume-continue") | ("POST", "/api/resume_continue") => {
            // 对齐管家「发送继续」：落盘信号，供 Cursor/热路径消费
            let dir = wuxian_dir();
            let _ = std::fs::create_dir_all(&dir);
            let signal = dir.join("resume_continue_signal.json");
            let body = json!({
                "source": "cockpit-tools",
                "ts": chrono::Utc::now().timestamp_millis(),
                "email": load_state().get("email").cloned().unwrap_or(json!(null)),
                "request": req.body,
            });
            let _ = std::fs::write(
                &signal,
                serde_json::to_string_pretty(&body).unwrap_or_default(),
            );
            send_json(
                stream,
                200,
                &json!({ "ok": true, "signal": signal.display().to_string() }),
            );
        }
        ("POST", "/api/ratelimit-check") => {
            let flag = dirs::home_dir()
                .unwrap_or_default()
                .join("AppData")
                .join("Roaming")
                .join("Cursor")
                .join("wx_ratelimit.flag");
            let should = if flag.is_file() {
                if let Ok(meta) = std::fs::metadata(&flag) {
                    if let Ok(modified) = meta.modified() {
                        modified.elapsed().unwrap_or(Duration::from_secs(999))
                            < Duration::from_secs(120)
                    } else {
                        false
                    }
                } else {
                    false
                }
            } else {
                false
            };
            send_json(stream, 200, &json!({ "should_switch": should }));
        }
        ("POST", "/api/check-usage") => {
            // 服务端闸门：关闭续杯自动换号时不执行任何额度读取。
            if !crate::modules::xubei_renewal_prefs::resolve_auto_switch_enabled() {
                send_json(
                    stream,
                    200,
                    &crate::modules::xubei_auto_switch_driver::disabled_usage_check().to_api_json(),
                );
                return;
            }
            // 0010 模块二：真实额度判定（非 noop）。与续杯主动驱动共用 evaluate_usage_check。
            let check = crate::modules::xubei_auto_switch_driver::evaluate_usage_check();
            send_json(stream, 200, &check.to_api_json());
        }
        ("POST", "/api/auto-switch") => {
            // 规则5：只看优先级链；seamless_state 旧值不得把关闭态「救活」或参与判据。
            let pref_on = load_auto_switch_pref();
            if !pref_on {
                send_json(
                    stream,
                    200,
                    &json!({
                        "success": false,
                        "result": "fail",
                        "message": "auto_switch disabled by pref",
                        "disabled": true,
                        "reason": req.body.get("reason").and_then(|v| v.as_str()).unwrap_or("api/auto-switch"),
                    }),
                );
                return;
            }
            // 触发 Cockpit 侧池内换号并等待真实 Cursor 写入完成。
            // 0021：改为本地号池换号，不再走云端拉号（主人要求自动换号不绑云端）。
            // HTTP 端点必须返回实际落点，不能把“已发起”误报成“已完成”。
            let switch_result = tauri::async_runtime::block_on(
                crate::modules::cursor_account::local_pool_switch_from_wuxian_state_async(),
            );
            match switch_result {
                Ok(email) => {
                    send_json(
                        stream,
                        200,
                        &json!({
                            "success": true,
                            "email": email,
                            "account_destination": "cursor.default_profile",
                            "provider_request_attempted": false,
                        }),
                    );
                }
                Err(e) => {
                    send_json(
                        stream,
                        200,
                        &json!({
                            "success": false,
                            "message": e,
                            "account_destination": "none",
                            "provider_request_attempted": false,
                        }),
                    );
                }
            }
        }
        // 本机重置机器码（对齐管家 seamless_server.py:396-422）
        ("POST", "/api/reset-machine") | ("GET", "/api/reset-machine") => {
            match reset_machine_endpoint() {
                Ok(out) => send_json(stream, 200, &out),
                Err(e) => send_json(
                    stream,
                    200,
                    &json!({ "ok": false, "success": false, "message": clip_message(&e) }),
                ),
            }
        }
        // 应用账号到 Cursor 存储（对齐管家 seamless_server.py:425-461）
        ("POST", "/api/apply-account") | ("GET", "/api/apply-account") => {
            let body = if req.body.is_object() {
                req.body.clone()
            } else {
                json!({})
            };
            // 管家 :427-434：email / token（兼容 accessToken、access_token）/ refresh
            let email = body
                .get("email")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .trim()
                .to_string();
            let token = ["token", "accessToken", "access_token"]
                .iter()
                .find_map(|k| {
                    body.get(*k)
                        .and_then(|v| v.as_str())
                        .filter(|s| !s.is_empty())
                })
                .unwrap_or("")
                .trim()
                .to_string();
            let refresh = body
                .get("refresh_token")
                .or_else(|| body.get("refreshToken"))
                .and_then(|v| v.as_str())
                .map(|s| s.to_string());
            if email.is_empty() || token.is_empty() {
                // 管家 :436-440
                send_json(
                    stream,
                    200,
                    &json!({
                        "ok": false,
                        "success": false,
                        "message": "email and token required",
                    }),
                );
                return;
            }
            // 管家 :445-447：machineIds 必须是对象，否则视为未提供
            let mids = match body.get("machineIds") {
                Some(Value::Object(_)) => body.get("machineIds").cloned(),
                _ => None,
            };
            match apply_account_to_cursor(&email, &token, refresh.as_deref(), mids) {
                // 管家 :454：原样转发 apply_account 结果
                Ok(result) => send_json(stream, 200, &result),
                Err(e) => send_json(
                    stream,
                    200,
                    &json!({ "ok": false, "success": false, "message": clip_message(&e) }),
                ),
            }
        }
        // 多号检测：管家 seamless_server.py:464-471 明确返回未实现，禁止伪造成功
        ("POST", "/api/toomany-check") | ("GET", "/api/toomany-check") => {
            send_json(
                stream,
                200,
                &json!({
                    "ok": false,
                    "implemented": false,
                    "should_switch": false,
                    "message": "toomany-check: no local evidence of response schema; refusing fake success",
                }),
            );
        }
        _ => {
            send_json(
                stream,
                404,
                &json!({ "ok": false, "message": format!("unknown {}", req.path) }),
            );
        }
    }
}

/// 管家 :420 / :459：异常消息截断到 500 字符。
fn clip_message(s: &str) -> String {
    s.chars().take(500).collect()
}

/// 把机器码重置结果的 5 维键转成 switch_flow 短键形式（管家 machine_reset.py:410-418）。
fn short_mids_json(short: &std::collections::HashMap<String, String>) -> Value {
    json!({
        "machineId": short.get("machineId"),
        "macMachineId": short.get("macMachineId"),
        "devDeviceId": short.get("devDeviceId"),
        "sqmId": short.get("sqmId"),
    })
}

fn mids_machine_id(mids: &Value) -> &str {
    mids.get("machineId").and_then(|v| v.as_str()).unwrap_or("")
}

fn write_json_file(path: &std::path::Path, value: &Value) -> Result<(), String> {
    let s = serde_json::to_string(value).map_err(|e| e.to_string())?;
    crate::modules::atomic_write::write_string_atomic(path, &s)
}

/// 对齐管家 `switch_flow.write_machine_id_file`（:136-171）：
/// Cursor/machineId（纯文本）+ machineid.json + User/globalStorage/machine-id。
fn write_machine_id_file(mids: &Value) -> Result<(), String> {
    let root = cursor_root();
    std::fs::create_dir_all(&root).map_err(|e| format!("创建 Cursor 目录失败: {e}"))?;
    let machine_id = mids_machine_id(mids).to_string();
    let mac = mids.get("macMachineId").cloned().unwrap_or(Value::Null);
    crate::modules::atomic_write::write_string_atomic(&root.join("machineId"), &machine_id)?;
    write_json_file(
        &root.join("machineid.json"),
        &json!({ "machineId": machine_id, "macMachineId": mac }),
    )?;
    let gs = root.join("User").join("globalStorage");
    std::fs::create_dir_all(&gs).map_err(|e| format!("创建 globalStorage 失败: {e}"))?;
    crate::modules::atomic_write::write_string_atomic(&gs.join("machine-id"), &machine_id)
}

/// 对齐管家 `switch_flow.patch_storage_json`（:174-209）：写 telemetry.* 四键，失败返回 false。
fn patch_storage_json(mids: &Value) -> bool {
    let p = cursor_root()
        .join("User")
        .join("globalStorage")
        .join("storage.json");
    if !p.exists() {
        return false;
    }
    let Ok(txt) = std::fs::read_to_string(&p) else {
        return false;
    };
    let Ok(mut data) = serde_json::from_str::<Value>(&txt) else {
        return false;
    };
    let Some(obj) = data.as_object_mut() else {
        return false;
    };
    for key in ["machineId", "macMachineId", "devDeviceId", "sqmId"] {
        obj.insert(
            format!("telemetry.{key}"),
            mids.get(key).cloned().unwrap_or(Value::Null),
        );
    }
    let Ok(s) = serde_json::to_string_pretty(&data) else {
        return false;
    };
    crate::modules::atomic_write::write_string_atomic(&p, &s).is_ok()
}

/// 对齐管家 `switch_flow.patch_vscdb_auth`（:212-265）：state.vscdb UPSERT 认证 + 遥测键。
fn patch_vscdb_auth(email: &str, access_token: &str, mids: &Value) -> bool {
    let p = cursor_root()
        .join("User")
        .join("globalStorage")
        .join("state.vscdb");
    if !p.exists() {
        return false;
    }
    let Ok(conn) = rusqlite::Connection::open(&p) else {
        return false;
    };
    let mut pairs: Vec<(String, String)> = vec![
        ("cursorAuth/accessToken".into(), access_token.to_string()),
        ("cursorAuth/cachedEmail".into(), email.to_string()),
    ];
    for key in ["machineId", "macMachineId", "devDeviceId", "sqmId"] {
        if let Some(v) = mids.get(key).and_then(|v| v.as_str()) {
            pairs.push((format!("telemetry.{key}"), v.to_string()));
        }
    }
    for (k, v) in pairs {
        if conn
            .execute(
                "INSERT INTO ItemTable (key, value) VALUES (?1, ?2) \
                 ON CONFLICT(key) DO UPDATE SET value=excluded.value",
                rusqlite::params![k, v],
            )
            .is_err()
        {
            return false;
        }
    }
    true
}

/// 对齐管家 seamless_server.py:396-422（/api/reset-machine）。
fn reset_machine_endpoint() -> Result<Value, String> {
    let outcome = crate::modules::xubei_machine_reset::reset_machine_ids(&cursor_root());
    let mids = short_mids_json(&outcome.short);
    let diagnostics = json!(outcome.diagnostics);
    // 管家 machine_reset.py:456：ok = reset_ok 且 machineId 非空
    let ok = outcome.ok && !mids_machine_id(&mids).is_empty();

    // 管家 :402-409：仅 machineId 有效时才写 machineId 文件并落盘 state
    if !mids_machine_id(&mids).is_empty() {
        write_machine_id_file(&mids)?;
        let mut st = load_state();
        if let Some(obj) = st.as_object_mut() {
            let rev = obj
                .get("machineIdsRev")
                .and_then(|v| v.as_i64())
                .unwrap_or(0)
                + 1;
            obj.insert("machineIds".into(), mids.clone());
            obj.insert("machineIdsRev".into(), json!(rev));
            obj.insert("machine_reset_diagnostics".into(), diagnostics.clone());
            obj.insert(
                "updated_at".into(),
                json!(chrono::Utc::now().timestamp_millis() as f64 / 1000.0),
            );
        }
        save_state(&st);
    }

    // 管家 :410-415
    Ok(json!({
        "ok": ok,
        "success": ok,
        "machineIds": mids,
        "diagnostics": diagnostics,
    }))
}

/// 对齐管家 `switch_flow.apply_account`（:272-371），端点语义见 seamless_server.py:425-454。
fn apply_account_to_cursor(
    email: &str,
    access_token: &str,
    refresh_token: Option<&str>,
    mids: Option<Value>,
) -> Result<Value, String> {
    // 管家 :301-302
    let old = load_state();
    let old_ids = match old.get("machineIds") {
        Some(Value::Object(m)) => Some(m.clone()),
        _ => None,
    };

    // 管家 :305-317：未传 machineIds 时权威走 MachineIDResetter
    let mut reset_diag: Value = json!({});
    let mut used_resetter = false;
    let mids = match mids {
        Some(m) => m,
        None => {
            used_resetter = true;
            let outcome = crate::modules::xubei_machine_reset::reset_machine_ids(&cursor_root());
            reset_diag = json!(outcome.diagnostics);
            let m = short_mids_json(&outcome.short);
            // 管家 :312-313
            if mids_machine_id(&m).is_empty() {
                return Err(format!("machine_reset 未生成 machineId: {}", reset_diag));
            }
            m
        }
    };

    // 管家 :319
    let rev = old
        .get("machineIdsRev")
        .and_then(|v| v.as_i64())
        .unwrap_or(0)
        + 1;

    // 管家 :338-344：old→new 映射（仅等长键）
    let mut mappings: Vec<Value> = Vec::new();
    if let Some(ref o) = old_ids {
        for key in ["machineId", "macMachineId"] {
            let ov = o.get(key).and_then(|v| v.as_str());
            let nv = mids.get(key).and_then(|v| v.as_str());
            if let (Some(a), Some(b)) = (ov, nv) {
                if a.len() == b.len() {
                    mappings.push(json!({ "old": a, "new": b }));
                }
            }
        }
    }

    // 管家 :322-335
    let mut st = json!({
        "config": old.get("config").cloned().unwrap_or(json!({"enabled": true, "auto_switch": true})),
        "accessToken": access_token,
        "refreshToken": refresh_token.unwrap_or(access_token),
        "email": email,
        "is_new": true,
        "machineIds": mids,
        "machineIdsRev": rev,
        "mappings": mappings,
        "reset_ok": true,
        "updated_at": chrono::Utc::now().timestamp_millis() as f64 / 1000.0,
    });
    if reset_diag
        .as_object()
        .map(|o| !o.is_empty())
        .unwrap_or(false)
    {
        if let Some(obj) = st.as_object_mut() {
            obj.insert("machine_reset_diagnostics".into(), reset_diag.clone());
        }
    }
    save_state(&st);

    // 管家 :348-351 write_wx_sidecars：wx_token.txt / wx_mid.json / wx_eh_map.json
    let root = cursor_root();
    std::fs::create_dir_all(&root).map_err(|e| format!("创建 Cursor 目录失败: {e}"))?;
    let _ = crate::modules::xubei_machine_reset::write_token_file(&root, access_token);
    write_json_file(
        &root.join("wx_mid.json"),
        &json!({
            "machineId": mids.get("machineId"),
            "macMachineId": mids.get("macMachineId"),
        }),
    )?;
    write_json_file(
        &root.join("wx_eh_map.json"),
        &json!({ "mappings": mappings }),
    )?;

    // 管家 :352-354
    write_machine_id_file(&mids)?;
    let storage_ok = patch_storage_json(&mids);
    let vscdb_ok = patch_vscdb_auth(email, access_token, &mids);

    // 管家 :356-359：走过 resetter 时系统 GUID 已在其中，仅看诊断键
    let guid_ok = if used_resetter {
        reset_diag.get("system_guid").is_none()
    } else {
        crate::modules::xubei_machine_reset::reset_windows_system_guid().is_ok()
    };

    // 管家 :361-371
    Ok(json!({
        "success": true,
        "email": email,
        "seamless_state": state_path().display().to_string(),
        "storage_ok": storage_ok,
        "vscdb_ok": vscdb_ok,
        "guid_ok": guid_ok,
        "machineIdsRev": rev,
        "used_machine_resetter": used_resetter,
        "machine_reset_diagnostics": reset_diag,
    }))
}

// ─── 启动 / 停止 ───

pub fn is_running() -> bool {
    RUNNING.load(Ordering::SeqCst)
}

pub fn active_port() -> u16 {
    ACTIVE_PORT.load(Ordering::SeqCst)
}

pub fn is_adopted_external() -> bool {
    ADOPTED_EXTERNAL.load(Ordering::SeqCst)
}

/// 确保 get-token 可用：只绑定 Cockpit 自己的空闲端口。
/// 外部续杯管家即使监听同一组历史端口，也不会被扫描、探测或接管。
pub fn start(preferred_port: Option<u16>) -> Result<u16, String> {
    if RUNNING.load(Ordering::SeqCst) {
        let port = ACTIVE_PORT.load(Ordering::SeqCst);
        if port > 0 {
            return Ok(port);
        }
    }

    SHUTDOWN.store(false, Ordering::SeqCst);
    ADOPTED_EXTERNAL.store(false, Ordering::SeqCst);

    let mut ports: Vec<u16> = Vec::new();
    if let Some(p) = preferred_port {
        ports.push(p);
    }
    for &p in DEFAULT_PORTS {
        if !ports.contains(&p) {
            ports.push(p);
        }
    }

    let mut last_err = String::new();
    for &port in &ports {
        match TcpListener::bind(("127.0.0.1", port)) {
            Ok(listener) => {
                listener
                    .set_nonblocking(true)
                    .map_err(|e| format!("设置非阻塞失败: {e}"))?;
                let bound_port = listener
                    .local_addr()
                    .map_err(|e| format!("读绑定地址失败: {e}"))?
                    .port();
                ACTIVE_PORT.store(bound_port, Ordering::SeqCst);
                RUNNING.store(true, Ordering::SeqCst);
                ADOPTED_EXTERNAL.store(false, Ordering::SeqCst);

                logger::log_info(&format!(
                    "[WuxianServer] 本进程启动在 http://127.0.0.1:{bound_port}"
                ));

                thread::Builder::new()
                    .name(format!("wuxian-seamless-{bound_port}"))
                    .spawn(move || {
                        serve_loop(listener);
                    })
                    .map_err(|e| format!("启动服务线程失败: {e}"))?;

                thread::sleep(Duration::from_millis(100));
                if RUNNING.load(Ordering::SeqCst) {
                    return Ok(bound_port);
                }
                last_err = "服务线程启动后立即退出".into();
                break;
            }
            Err(e) => {
                last_err = format!("端口 {port} 绑定失败: {e}");
                continue;
            }
        }
    }
    Err(format!("无可用端口且未发现已有 wuxian 服务: {last_err}"))
}

pub fn stop() {
    if !RUNNING.load(Ordering::SeqCst) {
        return;
    }
    // 兼容旧状态分支；0043 起该标志不会被设置为 true。
    if ADOPTED_EXTERNAL.load(Ordering::SeqCst) {
        ADOPTED_EXTERNAL.store(false, Ordering::SeqCst);
        RUNNING.store(false, Ordering::SeqCst);
        ACTIVE_PORT.store(0, Ordering::SeqCst);
        logger::log_info("[WuxianServer] 已解除外部复用标记（未停止外部监听）");
        return;
    }
    SHUTDOWN.store(true, Ordering::SeqCst);
    for _ in 0..20 {
        if !RUNNING.load(Ordering::SeqCst) {
            break;
        }
        thread::sleep(Duration::from_millis(50));
    }
    ACTIVE_PORT.store(0, Ordering::SeqCst);
    logger::log_info("[WuxianServer] 本进程监听已停止");
}

fn serve_loop(listener: TcpListener) {
    while !SHUTDOWN.load(Ordering::SeqCst) {
        match listener.accept() {
            Ok((mut stream, _addr)) => {
                stream.set_read_timeout(Some(Duration::from_secs(5))).ok();
                if let Some(req) = parse_request(&mut stream) {
                    handle_request(&mut stream, &req);
                }
            }
            Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                thread::sleep(Duration::from_millis(50));
            }
            Err(_) => {
                thread::sleep(Duration::from_millis(100));
            }
        }
    }
    RUNNING.store(false, Ordering::SeqCst);
}

#[cfg(test)]
mod tests_0024_resume_delay {
    use super::*;

    #[test]
    fn resume_delay_not_reached_when_future() {
        let now_ms = 1_000_000;
        // 未来 60 秒：未到点
        assert!(!resume_delay_reached(now_ms, Some(now_ms + 60_000)));
    }

    #[test]
    fn resume_delay_reached_when_past() {
        let now_ms = 1_000_000;
        // 过去时间戳：到点
        assert!(resume_delay_reached(now_ms, Some(now_ms - 1)));
        assert!(resume_delay_reached(now_ms, Some(now_ms)));
    }

    #[test]
    fn resume_delay_absent_field_is_immediate() {
        // state 无该字段：与旧行为一致，视为立即到点
        assert!(resume_delay_reached(1_000_000, None));
    }
}

#[cfg(test)]
mod alone_start_tests {
    use super::*;

    #[test]
    fn start_without_external_listener_is_not_adopted() {
        // 前置：本机 14520 等端口无外部 wuxian（0009 alone 路径）。
        // 若仍有外部监听则 adopt，本断言会失败——这正是 alone 验收要抓住的。
        let port = start(Some(14520)).expect("wuxian start");
        let adopted = is_adopted_external();
        let active = active_port();
        stop();
        assert_eq!(active, port, "active_port should match start return");
        assert!(
            !adopted,
            "alone path must set ADOPTED_EXTERNAL=false; got adopted on port {port}"
        );
        assert_eq!(port, 14520, "preferred free port 14520 should bind");
    }
}

#[cfg(test)]
mod auto_switch_path_static_tests {
    // These tests are intentionally offline. They guard the source-level ownership
    // boundary so a future refactor cannot reconnect the automatic path to the
    // provider pull endpoints without an explicit review.
    #[test]
    fn automatic_endpoint_waits_for_local_pool_and_has_no_provider_pull() {
        let source = include_str!("wuxian_seamless_server.rs");
        let handler_start = source
            .find("(\"POST\", \"/api/auto-switch\")")
            .expect("auto-switch handler must exist");
        let handler_tail = &source[handler_start..];
        let handler_end = handler_tail
            .find("// 本机重置机器码")
            .expect("auto-switch handler boundary must exist");
        let handler = &handler_tail[..handler_end];

        assert!(
            handler.contains("local_pool_switch_from_wuxian_state_async"),
            "automatic HTTP endpoint must wait for the real local-pool switch"
        );
        for forbidden in [
            "pull_account_into_pool",
            "pull_and_xubei_seamless_switch",
            "switch_pool_account_via_xubei",
            "/api/v1/switch",
        ] {
            assert!(
                !handler.contains(forbidden),
                "automatic endpoint must not contain provider pull path: {forbidden}"
            );
        }

        let local_start = source
            .find("pub async fn local_pool_switch_from_wuxian_state_async")
            .expect("local-pool async switch must exist");
        let local_tail = &source[local_start..];
        let local_end = local_tail
            .find("fn wuxian_candidate_ports")
            .expect("local-pool async switch boundary must exist");
        let local_path = &local_tail[..local_end];
        for forbidden in [
            "pull_account_into_pool",
            "pull_and_xubei_seamless_switch",
            "switch_pool_account_via_xubei",
            "/api/v1/switch",
        ] {
            assert!(
                !local_path.contains(forbidden),
                "local-pool automatic path must not contain provider pull path: {forbidden}"
            );
        }
    }

    #[test]
    fn injected_usage_and_ratelimit_polls_are_guarded_by_auto_switch() {
        let payload = include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/resources/xubei_inject/_inject_payloads_318_body.txt"
        ));
        for endpoint in [
            "_csUrl(\"/api/check-usage\")",
            "_csUrl(\"/api/ratelimit-check\")",
        ] {
            let endpoint_at = payload
                .find(endpoint)
                .unwrap_or_else(|| panic!("injected payload must contain {endpoint}"));
            let before_endpoint = &payload[..endpoint_at];
            let guard_at = before_endpoint
                .rfind("if(!_autoSwitchEnabled)return;")
                .unwrap_or_else(|| panic!("{endpoint} must have an auto-switch guard"));
            assert!(
                guard_at < endpoint_at,
                "auto-switch guard must execute before {endpoint}"
            );
        }
    }
}
