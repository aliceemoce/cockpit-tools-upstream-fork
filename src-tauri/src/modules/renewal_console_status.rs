//! 续费控制台三程序只读状态（磁盘 + get-token + 进程），供前端替换占位假数据。

use std::fs;
use std::net::{SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime};

use serde::Serialize;
use serde_json::Value;
use sysinfo::{ProcessesToUpdate, System};

use crate::modules::{
    cursor_account, cursor_instance, cursor_switch_align, logger, wuyou_native,
    xubei_auto_switch_driver, xubei_renewal_prefs, xubei_switch_client,
};

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RenewalProgramStatus {
    pub program: String,
    pub material_ready: bool,
    pub backend_ready: bool,
    pub process_running: bool,
    pub logged_in: bool,
    pub login_username: Option<String>,
    pub seamless_email: Option<String>,
    pub get_token_email: Option<String>,
    pub seamless_source: Option<String>,
    pub seamless_enabled: bool,
    pub auto_enable_auto_switch: bool,
    pub auto_switch: bool,
    pub auto_reset_machine: bool,
    pub auto_send_continue: bool,
    pub inject_ready: bool,
    pub cursor_version: Option<String>,
    pub expiry_hint: Option<String>,
    pub active_token_hint: Option<String>,
    pub note: Option<String>,
    /// 续杯自动换号驱动相位（仅 xubei 有值；与默认页 auto_switch 分账）。
    pub auto_switch_phase: Option<String>,
    pub auto_switch_last_result: Option<String>,
    pub auto_switch_last_error: Option<String>,
    pub auto_switch_driver_active: Option<bool>,
    /// 剩余额度百分比：复用 `cursor_overview_remaining_percent`（与账号页同号同源）。
    pub usage_percent: Option<i32>,
    /// 额度查询所使用的账号来源；必须与当前账号口径区分，禁止把租约邮箱静默当作当前 Cursor 账号。
    pub quota_source: Option<String>,
    /// 本机 card_activation.json 的 fetch_limit 快照；不是提供方后台逐笔计数。
    pub provider_daily_limit: Option<i64>,
    pub provider_daily_used: Option<i64>,
    pub provider_daily_remaining: Option<i64>,
    pub provider_quota_source: Option<String>,
    /// WP-8 / G3：仅当 `cursor_usage_raw.isUnlimited == true` 才为 `Some(true)`；
    /// 无账号 / 无 usage raw → `None`（UI 不得据此显示「无限额度」）。
    pub quota_unlimited: Option<bool>,
    /// UI 提示：本开关只管续杯链。
    pub auto_switch_scope_note: Option<String>,
    /// WP-5 / D2：三开关各自的取值来源（磁盘层 / 默认值），禁止用默认值冒充用户偏好。
    pub auto_switch_source: Option<String>,
    pub auto_reset_machine_source: Option<String>,
    pub auto_send_continue_source: Option<String>,
    /// 0024：「自动开启自动换号」取值来源。
    pub auto_enable_auto_switch_source: Option<String>,
    /// WP-5 / D3：指定 Cursor 路径 + 来源；`cursor_path_active` 表示后续解析是否真用它。
    pub cursor_path_configured: Option<String>,
    pub cursor_path_source: Option<String>,
    pub cursor_path_active: Option<bool>,
    /// WP-5 / D4：推荐 Cursor 版本 + 可追溯来源。
    pub recommended_version: Option<String>,
    pub recommended_version_source: Option<String>,
    /// WP-5 / D2：偏好是否真的从磁盘读到了。false 时三个开关值无意义，UI 必须显示「未知」。
    pub prefs_readable: bool,
    /// 0028：定时拉号开关（来自 xubei 偏好，复用既有上报机制在控制台状态区展示）。
    pub scheduled_pull_enabled: bool,
    /// 0028：定时拉号最近一次结果（成功/失败/拉到哪个号），供控制台状态区展示。
    pub scheduled_pull_last_result: Option<String>,
    /// 0041：外部 TraePool 拉号的阶段状态，明确区分租到、落盘和进入账号池。
    pub pull_source: Option<String>,
    pub pull_server_lease: Option<String>,
    pub pull_local_snapshot: Option<String>,
    pub pull_encrypted_copy: Option<String>,
    pub pull_cockpit_pool: Option<String>,
    pub pull_last_result: Option<String>,
    /// 0041：默认 Cursor profile 实际读到的账号；不使用最近租约或 get-token 结果冒充。
    pub cursor_current_email: Option<String>,
    pub cursor_current_source: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RenewalConsoleStatus {
    pub programs: Vec<RenewalProgramStatus>,
    pub default_cursor_cached_email: Option<String>,
}

/// 同一次操作内多次 collect 合并为一次完整执行（WP-4 / C3）。
const STATUS_COLLECT_TTL: Duration = Duration::from_millis(1000);
const PROCESS_SCAN_TTL: Duration = Duration::from_millis(1500);

struct StatusCollectCache {
    at: Instant,
    value: RenewalConsoleStatus,
}

fn status_collect_cache() -> &'static Mutex<Option<StatusCollectCache>> {
    static CACHE: OnceLock<Mutex<Option<StatusCollectCache>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(None))
}

/// 换号/落盘后作废，避免短 TTL 内回显旧 email。
pub fn invalidate_renewal_console_status_cache() {
    if let Ok(mut guard) = status_collect_cache().lock() {
        *guard = None;
    }
}

/// 0028：定时拉号最近一次结果（供控制台状态区展示，复用既有状态上报机制）。
struct ScheduledPullState {
    last_result: Option<String>,
    last_at_ms: Option<u64>,
}

fn scheduled_pull_state() -> &'static Mutex<ScheduledPullState> {
    static S: OnceLock<Mutex<ScheduledPullState>> = OnceLock::new();
    S.get_or_init(|| Mutex::new(ScheduledPullState { last_result: None, last_at_ms: None }))
}

/// 0041：读取拉号链最后一组阶段状态。
///
/// Cockpit 审计和外部脚本是两条独立的状态源，不能因为 Cockpit 文件中存在
/// 一条旧的 `completed` 记录就遮盖外部脚本的更新状态。两条来源都先按记录
/// 时间选出最新事件，再比较来源时间；没有可解析时间时才回退到文件 mtime。
/// 外部脚本每一轮用同一个 `ts` 写入各阶段，因此只读取最新 `ts` 这一组，
/// 避免新一轮保存失败时把旧一轮的 `cockpit_pool=success` 串进来。
/// 两者都只读状态，不把 token 等凭据带入 UI。
fn external_traepool_stage_status() -> (Option<String>, Option<String>, Option<String>, Option<String>, Option<String>, Option<String>) {
    let Some(home) = dirs::home_dir() else {
        return (None, None, None, None, None, None);
    };

    let cockpit_path = home.join(".cursor-switch-assistant").join("xubei_pull_audit.jsonl");
    let cockpit_file_mtime = file_mtime_millis(&cockpit_path);
    let cockpit_latest = fs::read_to_string(&cockpit_path).ok().and_then(|raw| {
        let mut latest: Option<(usize, Value, Option<i64>)> = None;
        for (line_index, line) in raw.lines().enumerate() {
            let Ok(value) = serde_json::from_str::<Value>(line) else {
                continue;
            };
            if value.get("stage").and_then(Value::as_str) != Some("completed") {
                continue;
            }
            let timestamp = record_timestamp_millis(&value);
            let replace = latest
                .as_ref()
                .map(|(old_index, _, old_timestamp)| {
                    timestamp_is_newer(timestamp, line_index, *old_timestamp, *old_index)
                })
                .unwrap_or(true);
            if replace {
                latest = Some((line_index, value, timestamp));
            }
        }
        latest
    });

    let external_path = home
        .join(".antigravity_cockpit")
        .join("traepool_pull")
        .join("lease_status.jsonl");
    let external_file_mtime = file_mtime_millis(&external_path);
    let external_latest = fs::read_to_string(&external_path).ok().and_then(|raw| {
        let mut records: Vec<(usize, Value, Option<i64>)> = Vec::new();
        for (line_index, line) in raw.lines().enumerate() {
            let Ok(value) = serde_json::from_str::<Value>(line) else {
                continue;
            };
            let stage = value.get("stage").and_then(Value::as_str).unwrap_or("");
            let status = value.get("status").and_then(Value::as_str).unwrap_or("");
            if stage.is_empty() || status.is_empty() {
                continue;
            }
            records.push((line_index, value, None));
        }
        if records.is_empty() {
            return None;
        }

        // `ts` is the run key. Normalize seconds, milliseconds, numeric strings,
        // and ISO-8601 strings before grouping so equivalent encodings stay together.
        for (_, value, timestamp) in &mut records {
            *timestamp = record_timestamp_millis(value);
        }
        let latest_timestamp = records.iter().filter_map(|(_, _, ts)| *ts).max();
        let selected = if let Some(timestamp) = latest_timestamp {
            records
                .into_iter()
                .filter(|(_, _, ts)| *ts == Some(timestamp))
                .collect::<Vec<_>>()
        } else {
            // Legacy/malformed rows without any time cannot be safely merged across
            // runs. Keep only the final row so a stale stage is never fabricated.
            records
                .into_iter()
                .max_by_key(|(line_index, _, _)| *line_index)
                .into_iter()
                .collect::<Vec<_>>()
        };

        let mut stages: std::collections::HashMap<String, (String, String, usize)> =
            std::collections::HashMap::new();
        let mut last_result: Option<(usize, String)> = None;
        for (line_index, value, _) in selected {
            let stage = value
                .get("stage")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let status = value
                .get("status")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let email = value
                .get("email")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let result = if email.is_empty() {
                format!("{}: {}", stage, status)
            } else {
                format!("{}: {} ({})", stage, status, email)
            };
            if last_result
                .as_ref()
                .map(|(old_index, _)| line_index > *old_index)
                .unwrap_or(true)
            {
                last_result = Some((line_index, result));
            }
            stages.insert(stage, (status, email, line_index));
        }
        Some((latest_timestamp, stages, last_result.map(|(_, result)| result)))
    });

    let cockpit_order = cockpit_latest
        .as_ref()
        .and_then(|(_, _, timestamp)| *timestamp)
        .or(cockpit_file_mtime);
    let external_order = external_latest
        .as_ref()
        .and_then(|(timestamp, _, _)| *timestamp)
        .or(external_file_mtime);

    let external_is_newer = match (cockpit_order, external_order) {
        (Some(cockpit), Some(external)) => external > cockpit,
        (None, Some(_)) => true,
        _ => false,
    };

    if external_is_newer {
        let Some((_, stages, last_result)) = external_latest else {
            return (None, None, None, None, None, None);
        };
        let get = |stage: &str| {
            stages.get(stage).map(|(status, email, _)| {
                if email.is_empty() {
                    status.clone()
                } else {
                    format!("{} ({})", status, email)
                }
            })
        };
        return (
            Some("外部 TraePool 脚本（lease_status.jsonl，最新 ts）".to_string()),
            get("server_lease"),
            get("local_snapshot"),
            get("encrypted_copy"),
            get("cockpit_pool"),
            last_result,
        );
    }

    if let Some((_, value, _)) = cockpit_latest {
        let save = value.get("save").and_then(Value::as_object);
        let status = |key: &str| {
            save.and_then(|obj| obj.get(key)).map(|v| {
                v.as_str()
                    .map(str::to_string)
                    .unwrap_or_else(|| v.to_string())
            })
        };
        let email = value.get("email").and_then(Value::as_str).unwrap_or("");
        let result = value.get("result").and_then(Value::as_str).unwrap_or("unknown");
        let message = value.get("message").and_then(Value::as_str).unwrap_or("");
        let last = if email.is_empty() {
            format!("{}: {}", result, message)
        } else {
            format!("{}: {} ({})", result, message, email)
        };
        return (
            Some("Cockpit /api/v1/switch（xubei_pull_audit.jsonl，最新 completed）".to_string()),
            status("server_lease"),
            Some("不适用（Cockpit 直接写账号池）".to_string()),
            Some("不适用（Cockpit 直接写账号池）".to_string()),
            status("local_pool"),
            Some(last),
        );
    }

    if let Some((_, stages, last_result)) = external_latest {
        let get = |stage: &str| {
            stages.get(stage).map(|(status, email, _)| {
                if email.is_empty() {
                    status.clone()
                } else {
                    format!("{} ({})", status, email)
                }
            })
        };
        return (
            Some("外部 TraePool 脚本（lease_status.jsonl，最新 ts）".to_string()),
            get("server_lease"),
            get("local_snapshot"),
            get("encrypted_copy"),
            get("cockpit_pool"),
            last_result,
        );
    }

    (None, None, None, None, None, None)
}

/// 支持 Unix 秒/毫秒、数字字符串和 RFC3339 时间；统一为 Unix 毫秒。
fn parse_timestamp_value(value: &Value) -> Option<i64> {
    let number = match value {
        Value::Number(value) => value.as_f64(),
        Value::String(value) => {
            let trimmed = value.trim();
            if let Ok(number) = trimmed.parse::<f64>() {
                Some(number)
            } else {
                return chrono::DateTime::parse_from_rfc3339(trimmed)
                    .ok()
                    .map(|timestamp| timestamp.timestamp_millis());
            }
        }
        _ => None,
    }?;
    if !number.is_finite() {
        return None;
    }
    let millis = if number.abs() < 100_000_000_000.0 {
        number * 1000.0
    } else {
        number
    };
    if !millis.is_finite() || millis < 0.0 || millis > i64::MAX as f64 {
        return None;
    }
    Some(millis.round() as i64)
}

fn record_timestamp_millis(value: &Value) -> Option<i64> {
    [
        "ts",
        "ended_at",
        "completed_at",
        "updated_at",
        "timestamp",
    ]
    .into_iter()
    .find_map(|key| value.get(key).and_then(parse_timestamp_value))
}

fn file_mtime_millis(path: &Path) -> Option<i64> {
    let modified = fs::metadata(path).ok()?.modified().ok()?;
    modified
        .duration_since(std::time::UNIX_EPOCH)
        .ok()
        .and_then(|duration| i64::try_from(duration.as_millis()).ok())
}

fn timestamp_is_newer(
    candidate: Option<i64>,
    candidate_line: usize,
    current: Option<i64>,
    current_line: usize,
) -> bool {
    match (candidate, current) {
        (Some(candidate), Some(current)) => {
            candidate > current || (candidate == current && candidate_line > current_line)
        }
        (Some(_), None) => true,
        (None, Some(_)) => false,
        (None, None) => candidate_line > current_line,
    }
}

fn provider_daily_quota() -> (Option<i64>, Option<i64>, Option<i64>, Option<String>) {
    let Some(home) = dirs::home_dir() else { return (None, None, None, None); };
    let path = home.join(".cursor-switch-assistant").join("card_activation.json");
    let Ok(raw) = fs::read_to_string(path) else { return (None, None, None, None); };
    let Ok(root) = serde_json::from_str::<Value>(&raw) else { return (None, None, None, None); };
    let fetch = root.get("license").and_then(|v| v.get("license")).and_then(|v| v.get("fetch_limit"));
    let Some(fetch) = fetch else { return (None, None, None, None); };
    let number = |key: &str| fetch.get(key).and_then(Value::as_i64).or_else(|| fetch.get(key).and_then(Value::as_u64).and_then(|v| i64::try_from(v).ok()));
    (
        number("daily_limit"),
        number("daily_used"),
        number("daily_remaining"),
        Some("本机快照 ~/.cursor-switch-assistant/card_activation.json · license.license.fetch_limit".to_string()),
    )
}

/// 0028：记录一次定时拉号结果（成功/失败/邮箱）。定时器在每个 tick 完成后调用，
/// 结果经 `collect_renewal_console_status` 回显到控制台状态区。
pub fn record_scheduled_pull_outcome(result: Option<String>) {
    if let Ok(mut g) = scheduled_pull_state().lock() {
        g.last_result = result;
        g.last_at_ms = Some(
            SystemTime::now()
                .duration_since(SystemTime::UNIX_EPOCH)
                .map(|d| d.as_millis() as u64)
                .unwrap_or(0),
        );
    }
}

pub fn collect_renewal_console_status() -> Result<RenewalConsoleStatus, String> {
    if let Ok(guard) = status_collect_cache().lock() {
        if let Some(cached) = guard.as_ref() {
            if cached.at.elapsed() < STATUS_COLLECT_TTL {
                return Ok(cached.value.clone());
            }
        }
    }
    let fresh = collect_renewal_console_status_uncached()?;
    if let Ok(mut guard) = status_collect_cache().lock() {
        *guard = Some(StatusCollectCache {
            at: Instant::now(),
            value: fresh.clone(),
        });
    }
    Ok(fresh)
}

fn collect_renewal_console_status_uncached() -> Result<RenewalConsoleStatus, String> {
    let cursor_version = read_cursor_installed_version();
    let inject_ready = read_default_cursor_inject_ready();
    let get_token_email = cursor_account::read_wuxian_get_token_email().ok().flatten();
    let default_cursor_cached_email = read_default_cursor_cached_email();

    // WP-5 / D3：指定 Cursor 路径。历史上 pick_cursor_path 写了但全仓无读取方。
    let (configured_path, configured_src) =
        xubei_renewal_prefs::resolve_configured_cursor_path_layer();
    let (effective_path, effective_src) =
        xubei_renewal_prefs::resolve_effective_cursor_launch_path();
    // 「生效」= 后续解析实际用的就是这个路径（含 is_file 判定），不是「写过了就算」。
    let cursor_path_active = match (&configured_path, &effective_path) {
        (Some(c), Some(e)) => Some(
            std::path::Path::new(c) == std::path::Path::new(e)
                || effective_src == xubei_renewal_prefs::CursorPathSource::Configured,
        ),
        _ => Some(false),
    };

    let programs = vec![
        collect_assistant_status(&cursor_version, inject_ready),
        collect_xubei_status(
            &cursor_version,
            inject_ready,
            get_token_email.clone(),
            default_cursor_cached_email.clone(),
            &configured_path,
            configured_src,
            cursor_path_active,
        ),
        collect_wuyou_status(&cursor_version, inject_ready),
    ];

    Ok(RenewalConsoleStatus {
        programs,
        default_cursor_cached_email,
    })
}

fn collect_xubei_status(
    cursor_version: &Option<String>,
    inject_ready: bool,
    get_token_email: Option<String>,
    cursor_current_email: Option<String>,
    cursor_path_configured: &Option<String>,
    cursor_path_source: xubei_renewal_prefs::CursorPathSource,
    cursor_path_active: Option<bool>,
) -> RenewalProgramStatus {
    let material = external_material_exists("01_CursorXuBei_无感");
    let auth_dir = home_join(".cursor-switch-assistant");
    let auth = auth_dir
        .as_ref()
        .and_then(|d| read_json_file(&d.join("auth.json")));
    let logged_in = auth
        .as_ref()
        .and_then(|v| v.get("token"))
        .and_then(|x| x.as_str())
        .map(|s| !s.trim().is_empty())
        .unwrap_or(false);
    let login_username = auth
        .as_ref()
        .and_then(extract_login_label);
    let expiry_hint = auth.as_ref().and_then(extract_expiry_hint);

    let seamless = home_join(".wuxian-assistant")
        .and_then(|d| read_json_file(&d.join("seamless_state.json")));
    let seamless_email = seamless
        .as_ref()
        .and_then(|v| v.get("email"))
        .and_then(|x| x.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let seamless_source = seamless
        .as_ref()
        .and_then(|v| v.get("source"))
        .and_then(|x| x.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    // WP-5 / D2：读磁盘真实偏好，且每个值都带来源。
    // 读失败时来源标为 error，值与来源都不得伪造为「用户偏好」。
    let (prefs, switch_src, machine_src, continue_src, enable_src) =
        match xubei_renewal_prefs::read_xubei_renewal_prefs() {
            Ok(p) => {
                let a = xubei_renewal_prefs::resolve_auto_switch_layer().1.to_string();
                let m = xubei_renewal_prefs::resolve_auto_reset_machine_layer().1.to_string();
                let c = xubei_renewal_prefs::resolve_auto_send_continue_layer().1.to_string();
                let e = xubei_renewal_prefs::resolve_auto_enable_auto_switch_layer()
                    .1
                    .to_string();
                (p, a, m, c, e)
            }
            Err(e) => {
                logger::log_warn(&format!("[续杯状态] 读取续杯偏好失败，来源标记为 error: {e}"));
                // 三个布尔值此时无意义（`prefs_readable=false` 会让 UI 显示「未知」），
                // 绝不允许把「读不到」渲染成「用户关掉了」。
                (
                    xubei_renewal_prefs::XubeiRenewalPrefs {
                        seamless_enabled: false,
                        auto_enable_auto_switch: false,
                        auto_switch: false,
                        auto_reset_machine: false,
                        auto_send_continue: false,
                        scheduled_pull_enabled: false,
                    },
                    format!("error: {e}"),
                    format!("error: {e}"),
                    format!("error: {e}"),
                    format!("error: {e}"),
                )
            }
        };
    let prefs_readable = !switch_src.starts_with("error:");

    // WP-5 / D1：backend_ready 必须是「拉号/换号/无感换号能否真跑」的判据，
    // 而不是「登录了没」。云端链路只需要 auth.json token + device_code；
    // 本地端口连通不是云端拉号的前提，因此不计入门槛。
    let probe_auth = xubei_auth_readable_and_has_token();
    let probe_device = xubei_device_code_readable();
    let probe_port = xubei_local_any_port_open();
    let backend_ready = probe_auth && probe_device;
    let backend_ready_count = (probe_auth as u8) + (probe_device as u8) + (probe_port as u8);
    let backend_note_parts: Vec<&str> = [
        if probe_auth {
            Some("auth.json可读")
        } else {
            None
        },
        if probe_device {
            Some("device_code可读")
        } else {
            None
        },
        if probe_port {
            Some("本地端口连通")
        } else {
            None
        },
    ]
    .into_iter()
    .flatten()
    .collect();
    let backend_probe_note = format!(
        "后端探测({}/3项通过; 拉号门槛=auth+device): {}",
        backend_ready_count,
        if backend_note_parts.is_empty() {
            "无".to_string()
        } else {
            backend_note_parts.join(" + ")
        }
    );

    let driver = xubei_auto_switch_driver::snapshot();
    // WP-5 / D4：推荐版本与协议签名实际使用的版本同源。
    let recommended = xubei_switch_client::recommended_app_version();

    // WP-8 / G1–G4：额度与账号页同源（cursor_overview_remaining_percent），
    // 不以驱动快照冒充；无账号/无用量 → percent=None、unlimited≠true。
    // 额度必须优先绑定当前 Cursor profile。get-token / seamless 仅作为当前 profile
    // 不可读时的显式降级，避免“最近租到的账号”被误报为当前使用账号。
    let (quota_email, quota_source) = if cursor_current_email
        .as_deref()
        .map(str::trim)
        .filter(|email| !email.is_empty())
        .is_some()
    {
        (
            cursor_current_email.as_deref(),
            Some("Cursor 当前 profile state.vscdb".to_string()),
        )
    } else if get_token_email
        .as_deref()
        .map(str::trim)
        .filter(|email| !email.is_empty())
        .is_some()
    {
        (
            get_token_email.as_deref(),
            Some("续杯管家 get-token（当前 profile 未读到）".to_string()),
        )
    } else if seamless_email
        .as_deref()
        .map(str::trim)
        .filter(|email| !email.is_empty())
        .is_some()
    {
        (
            seamless_email.as_deref(),
            Some("无感换号状态（当前 profile/get-token 未读到）".to_string()),
        )
    } else {
        (None, None)
    };
    let (usage_percent, quota_unlimited) = resolve_renewal_quota_fields(quota_email);
    let (provider_daily_limit, provider_daily_used, provider_daily_remaining, provider_quota_source) = provider_daily_quota();
    let (pull_source, pull_server_lease, pull_local_snapshot, pull_encrypted_copy, pull_cockpit_pool, pull_last_result) = external_traepool_stage_status();

    RenewalProgramStatus {
        program: "xubei".to_string(),
        material_ready: material,
        backend_ready,
        process_running: process_name_running("CursorXuBei"),
        logged_in,
        login_username,
        seamless_email,
        get_token_email,
        seamless_source,
        seamless_enabled: prefs.seamless_enabled,
        auto_enable_auto_switch: prefs.auto_enable_auto_switch,
        auto_switch: prefs.auto_switch,
        auto_reset_machine: prefs.auto_reset_machine,
        auto_send_continue: prefs.auto_send_continue,
        inject_ready,
        cursor_version: cursor_version.clone(),
        expiry_hint,
        active_token_hint: None,
        note: Some(if logged_in {
            backend_probe_note
        } else {
            format!(
                "未检测到续杯管家登录态（~/.cursor-switch-assistant/auth.json）；{}",
                backend_probe_note
            )
        }),
        auto_switch_phase: Some(driver.phase),
        auto_switch_last_result: driver.last_result,
        auto_switch_last_error: driver.last_error,
        auto_switch_driver_active: Some(driver.driver_active),
        usage_percent,
        quota_source,
        provider_daily_limit,
        provider_daily_used,
        provider_daily_remaining,
        provider_quota_source,
        quota_unlimited,
        auto_switch_scope_note: Some(
            "续杯自动换号（pref）与默认页自动换号（config.auto_switch_enabled）分账，互不覆盖".into(),
        ),
        auto_switch_source: Some(switch_src),
        auto_reset_machine_source: Some(machine_src),
        auto_send_continue_source: Some(continue_src),
        auto_enable_auto_switch_source: Some(enable_src),
        cursor_path_configured: cursor_path_configured.clone(),
        cursor_path_source: Some(cursor_path_source_label(cursor_path_source)),
        cursor_path_active,
        recommended_version: Some(recommended.0.clone()),
        recommended_version_source: Some(recommended_version_label(recommended.1)),
        prefs_readable,
        scheduled_pull_enabled: prefs.scheduled_pull_enabled,
        scheduled_pull_last_result: scheduled_pull_state()
            .lock()
            .ok()
            .and_then(|g| g.last_result.clone()),
        pull_source,
        pull_server_lease,
        pull_local_snapshot,
        pull_encrypted_copy,
        pull_cockpit_pool,
        pull_last_result,
        cursor_current_source: cursor_current_email
            .as_ref()
            .map(|_| "Cursor 默认 profile state.vscdb".to_string()),
        cursor_current_email,
    }
}

/// WP-8：按当前邮箱解析额度字段。
/// - `usage_percent`：只复用 `cursor_overview_remaining_percent`，与账号页同号一致。
/// - `quota_unlimited`：仅当 usage raw 明确 `isUnlimited/is_unlimited == true` 才 `Some(true)`；
///   明确为 false → `Some(false)`；无账号/无 raw → `None`（UI 显示「核实中」，绝不伪造无限）。
fn resolve_renewal_quota_fields(email: Option<&str>) -> (Option<i32>, Option<bool>) {
    let Some(email) = email.map(str::trim).filter(|e| !e.is_empty()) else {
        return (None, None);
    };
    let Some(account_id) = cursor_account::find_account_id_by_email(email) else {
        return (None, None);
    };
    let Some(account) = cursor_account::load_account(&account_id) else {
        return (None, None);
    };
    let percent = cursor_account::cursor_overview_remaining_percent(&account);
    let unlimited = account.cursor_usage_raw.as_ref().and_then(|raw| {
        raw.get("isUnlimited")
            .or_else(|| raw.get("is_unlimited"))
            .and_then(|v| v.as_bool())
    });
    (percent, unlimited)
}

/// WP-5 / D3：把来源枚举翻译成人话，UI 直接展示。
fn cursor_path_source_label(src: xubei_renewal_prefs::CursorPathSource) -> String {
    match src {
        xubei_renewal_prefs::CursorPathSource::Configured => {
            "用户指定（~/.cursor-switch-assistant/cursor_path.json）".to_string()
        }
        xubei_renewal_prefs::CursorPathSource::GlobalConfig => {
            "未指定 · 回落 Cockpit 全局 cursor_app_path".to_string()
        }
        xubei_renewal_prefs::CursorPathSource::None => "未指定".to_string(),
    }
}

/// WP-5 / D4：推荐版本来源人话化。
fn recommended_version_label(src: xubei_switch_client::AppVersionSource) -> String {
    match src {
        xubei_switch_client::AppVersionSource::LocalXubeiInstall => {
            "本机 CursorXuBei 安装版本".to_string()
        }
        xubei_switch_client::AppVersionSource::DefaultConstant => {
            "编译期常量 DEFAULT_APP_VERSION（本机未检出 CursorXuBei 安装）".to_string()
        }
    }
}

fn collect_wuyou_status(
    cursor_version: &Option<String>,
    inject_ready: bool,
) -> RenewalProgramStatus {
    let st = wuyou_native::collect_status();
    RenewalProgramStatus {
        program: "wuyou".to_string(),
        material_ready: st.material_ready,
        backend_ready: st.backend_ready,
        process_running: process_name_running("nirvana"),
        logged_in: false,
        login_username: None,
        seamless_email: None,
        get_token_email: None,
        seamless_source: None,
        seamless_enabled: false,
        auto_enable_auto_switch: false,
        auto_switch: false,
        auto_reset_machine: false,
        auto_send_continue: false,
        inject_ready,
        cursor_version: cursor_version.clone(),
        expiry_hint: None,
        active_token_hint: st.install_asar_sha256.clone().map(|s| {
            if s.len() > 16 {
                format!("asar {}…{}", &s[..8], &s[s.len() - 6..])
            } else {
                s
            }
        }),
        note: Some(st.note),
        auto_switch_phase: None,
        auto_switch_last_result: None,
        auto_switch_last_error: None,
        auto_switch_driver_active: None,
        usage_percent: None,
        quota_unlimited: None,
        auto_switch_scope_note: None,
        // WP-5 / D5：无忧链**不存在**这三个用户偏好（它们是续杯管家的概念）。
        // 来源显式标 unavailable，UI 按「不适用」渲染，不再写死 false 冒充已读。
        auto_switch_source: Some("unavailable: 无忧链无此偏好".to_string()),
        auto_reset_machine_source: Some("unavailable: 无忧链无此偏好".to_string()),
        auto_send_continue_source: Some("unavailable: 无忧链无此偏好".to_string()),
        auto_enable_auto_switch_source: Some("unavailable: 无忧链无此偏好".to_string()),
        cursor_path_configured: None,
        cursor_path_source: Some("unavailable: 无忧不参与 Cursor 路径解析".to_string()),
        cursor_path_active: None,
        recommended_version: None,
        recommended_version_source: Some("unavailable: 无忧无推荐版本".to_string()),
        prefs_readable: false,
        scheduled_pull_enabled: false,
        scheduled_pull_last_result: None,
        pull_source: None,
        pull_server_lease: None,
        pull_local_snapshot: None,
        pull_encrypted_copy: None,
        pull_cockpit_pool: None,
        pull_last_result: None,
        cursor_current_email: None,
        cursor_current_source: None,
        quota_source: None,
        provider_daily_limit: None,
        provider_daily_used: None,
        provider_daily_remaining: None,
        provider_quota_source: None,
    }
}

fn collect_assistant_status(
    cursor_version: &Option<String>,
    inject_ready: bool,
) -> RenewalProgramStatus {
    let material = external_material_exists("02_续杯助手_无感");
    let renewal_home = home_join(".cursor-renewal");
    let active_token_path = renewal_home
        .as_ref()
        .map(|d| d.join("active_token"));
    let active_token_hint = active_token_path
        .as_ref()
        .filter(|p| p.is_file())
        .and_then(|p| fs::read_to_string(p).ok())
        .map(|s| mask_token_preview(&s));
    let has_active_token = active_token_hint.is_some();
    let mocurso_in_main = read_default_main_js_content()
        .map(|c| c.contains("MOCURSO"))
        .unwrap_or(false);

    // WP-5 / D1：真实探测续杯助手后端是否就绪，不再写死 false。
    //
    // 事实（本次实测）：`xubei_switch_client` 是**续杯管家**的云端客户端，
    // 读 `~/.cursor-switch-assistant` 的 auth/device——它与「续杯助手」是两个不同程序。
    // 全仓不存在续杯助手专属的云端客户端或命令（grep `assistant` / `续杯助手` 仅命中本文件）。
    // 因此「助手」这一 tab 的拉号/换号/无感换号**目前没有可接的后端**，
    // 正确做法是把它报成不可用并禁用按钮，而不是继续弹「即将接入」骗人。
    let assistant_backend_ready = probe_assistant_backend_ready();

    RenewalProgramStatus {
        program: "assistant".to_string(),
        material_ready: material,
        backend_ready: assistant_backend_ready,
        process_running: process_name_running("续杯工具")
            || process_name_running("cursor-renewal")
            || process_name_running("renewal"),
        logged_in: has_active_token,
        login_username: None,
        seamless_email: None,
        get_token_email: None,
        seamless_source: None,
        seamless_enabled: has_active_token,
        auto_enable_auto_switch: false,
        auto_switch: false,
        auto_reset_machine: false,
        auto_send_continue: false,
        inject_ready: inject_ready && mocurso_in_main,
        cursor_version: cursor_version.clone(),
        expiry_hint: None,
        active_token_hint,
        note: Some(if assistant_backend_ready {
            "续杯助手后端已就绪".to_string()
        } else {
            "续杯助手（02_续杯助手_无感）无可用后端：Cockpit 未实现该程序的云端客户端，\
             拉号/换号/无感换号按钮已禁用，不做假提示。当前仅读 ~/.cursor-renewal 与 MOCURSO 注入态"
                .to_string()
        }),
        auto_switch_phase: None,
        auto_switch_last_result: None,
        auto_switch_last_error: None,
        auto_switch_driver_active: None,
        usage_percent: None,
        quota_unlimited: None,
        auto_switch_scope_note: None,
        auto_switch_source: Some("unavailable: 续杯助手无偏好后端".to_string()),
        auto_reset_machine_source: Some("unavailable: 续杯助手无偏好后端".to_string()),
        auto_send_continue_source: Some("unavailable: 续杯助手无偏好后端".to_string()),
        auto_enable_auto_switch_source: Some("unavailable: 续杯助手无偏好后端".to_string()),
        cursor_path_configured: None,
        cursor_path_source: Some("unavailable".to_string()),
        cursor_path_active: None,
        recommended_version: None,
        recommended_version_source: Some("unavailable: 续杯助手无推荐版本".to_string()),
        prefs_readable: false,
        scheduled_pull_enabled: false,
        scheduled_pull_last_result: None,
        pull_source: None,
        pull_server_lease: None,
        pull_local_snapshot: None,
        pull_encrypted_copy: None,
        pull_cockpit_pool: None,
        pull_last_result: None,
        cursor_current_email: None,
        cursor_current_source: None,
        quota_source: None,
        provider_daily_limit: None,
        provider_daily_used: None,
        provider_daily_remaining: None,
        provider_quota_source: None,
    }
}

/// WP-5 / D1：续杯助手后端就绪判定。
///
/// 判定口径与 `xubei_switch_client::load_auth_context` 一致（auth token + device_code），
/// 但读的是**续杯助手自己的目录** `~/.cursor-renewal`。该目录现只有
/// `active_token.cockpit_quarantine` 与 `machine_id_override`，没有 auth.json / device.json，
/// 也没有任何 Cockpit 模块实现助手的云端协议 —— 因此本函数当前恒返回 false，且这是**事实**，
/// 不是「还没写完」。若将来真接了助手后端，只需让这里能读到凭据即可自动变为 true。
///
/// **D5 结论（事实，非待办）**：backend_ready 当前恒 false。这里没有写死 `return false`，
/// 判定逻辑是真实的磁盘读取；返回 false 是因为「助手凭据文件客观上不存在」，属于真实状态
/// 而非硬编码。不要把它当作待修复项，也不要为了让 UI 变绿而改成硬编码 true。
fn probe_assistant_backend_ready() -> bool {
    let Some(home) = dirs::home_dir() else {
        return false;
    };
    let dir = home.join(".cursor-renewal");
    let has_token = read_json_file(&dir.join("auth.json"))
        .as_ref()
        .and_then(|v| v.get("token"))
        .and_then(|x| x.as_str())
        .map(|s| !s.trim().is_empty())
        .unwrap_or(false);
    let has_device = ["device.json", "device_code.json"].iter().any(|f| {
        read_json_file(&dir.join(f))
            .as_ref()
            .and_then(|v| {
                ["device_code", "deviceCode", "code", "id"]
                    .iter()
                    .find_map(|k| v.get(*k).and_then(|x| x.as_str()))
            })
            .map(|s| !s.trim().is_empty())
            .unwrap_or(false)
    });
    has_token && has_device
}

fn read_default_cursor_inject_ready() -> bool {
    let Ok(exe) = cursor_instance::resolve_cursor_launch_path() else {
        return false;
    };
    // alone 口径：Basic 注入以 workbench /*i2s*/ CursorSeamless 为准
    crate::modules::xubei_cursor_injector::workbench_has_basic_i2(&exe)
        || cursor_switch_align::cursor_main_js_has_third_party_renewal_patch(&exe)
}

fn read_cursor_installed_version() -> Option<String> {
    let exe = cursor_instance::resolve_cursor_launch_path().ok()?;
    let main_js = cursor_switch_align::resolve_main_js(&exe)?;
    let pkg = main_js
        .parent()?
        .parent()?
        .parent()?
        .join("package.json");
    let raw = fs::read_to_string(pkg).ok()?;
    let v: Value = serde_json::from_str(&raw).ok()?;
    v.get("version")
        .and_then(|x| x.as_str())
        .map(str::to_string)
}

fn read_default_main_js_content() -> Option<String> {
    // WP-4：按 path+mtime+size 判脏，避免每次 collect 全文读数 MB main.js
    struct MainJsCache {
        path: PathBuf,
        mtime: SystemTime,
        len: u64,
        content: String,
    }
    static CACHE: OnceLock<Mutex<Option<MainJsCache>>> = OnceLock::new();
    let cache = CACHE.get_or_init(|| Mutex::new(None));

    let exe = cursor_instance::resolve_cursor_launch_path().ok()?;
    let main_js = cursor_switch_align::resolve_main_js(&exe)?;
    let meta = fs::metadata(&main_js).ok()?;
    let mtime = meta.modified().ok()?;
    let len = meta.len();

    if let Ok(guard) = cache.lock() {
        if let Some(hit) = guard.as_ref() {
            if hit.path == main_js && hit.mtime == mtime && hit.len == len {
                return Some(hit.content.clone());
            }
        }
    }

    let content = fs::read_to_string(&main_js).ok()?;
    if let Ok(mut guard) = cache.lock() {
        *guard = Some(MainJsCache {
            path: main_js,
            mtime,
            len,
            content: content.clone(),
        });
    }
    Some(content)
}

fn read_default_cursor_cached_email() -> Option<String> {
    let appdata = std::env::var("APPDATA").ok()?;
    let db = PathBuf::from(appdata)
        .join("Cursor")
        .join("User")
        .join("globalStorage")
        .join("state.vscdb");
    if !db.is_file() {
        return None;
    }
    let conn = rusqlite::Connection::open_with_flags(
        &db,
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
    )
    .ok()?;
    let mut stmt = conn
        .prepare("SELECT value FROM ItemTable WHERE key = ?1")
        .ok()?;
    let email: String = stmt
        .query_row(["cursorAuth/cachedEmail"], |row| row.get(0))
        .ok()?;
    let email = email.trim().to_string();
    if email.is_empty() {
        None
    } else {
        Some(email)
    }
}

fn home_join(rel: &str) -> Option<PathBuf> {
    dirs::home_dir().map(|h| h.join(rel))
}

fn read_json_file(path: &Path) -> Option<Value> {
    let raw = fs::read_to_string(path).ok()?;
    serde_json::from_str(&raw).ok()
}

fn external_material_exists(dir_name: &str) -> bool {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("external")
        .join("xubei_and_renewal")
        .join(dir_name)
        .is_dir()
}

fn extract_login_label(auth: &Value) -> Option<String> {
    for key in ["username", "user_name", "nickname", "phone", "email", "account"] {
        if let Some(s) = auth.get(key).and_then(|x| x.as_str()).map(str::trim) {
            if !s.is_empty() {
                return Some(s.to_string());
            }
        }
    }
    None
}

fn extract_expiry_hint(auth: &Value) -> Option<String> {
    for key in [
        "expire_time",
        "expireTime",
        "vip_expire",
        "vipExpire",
        "expired_at",
        "expiredAt",
    ] {
        if let Some(v) = auth.get(key) {
            if let Some(s) = v.as_str() {
                if !s.trim().is_empty() {
                    return Some(format!("到期 {}", s.trim()));
                }
            }
            if let Some(n) = v.as_i64() {
                return Some(format!("到期时间戳 {}", n));
            }
        }
    }
    None
}

fn mask_token_preview(raw: &str) -> String {
    let t = raw.trim();
    if t.len() <= 12 {
        return "***".to_string();
    }
    format!("{}…{}", &t[..6], &t[t.len() - 4..])
}

fn xubei_auth_readable_and_has_token() -> bool {
    let Some(dir) = home_join(".cursor-switch-assistant") else {
        return false;
    };
    let auth_path = dir.join("auth.json");
    let Ok(raw) = fs::read_to_string(&auth_path) else {
        return false;
    };
    let Ok(v) = serde_json::from_str::<Value>(&raw) else {
        return false;
    };
    v.get("token")
        .and_then(|x| x.as_str())
        .map(|s| !s.trim().is_empty())
        .unwrap_or(false)
}

fn xubei_device_code_readable() -> bool {
    let Some(home) = dirs::home_dir() else {
        return false;
    };
    let candidates = [
        home.join(".cursor-switch-assistant")
            .join("config.json"),
        home.join(".cursor-switch-assistant")
            .join("device.json"),
        home.join(".wuxian-assistant").join("device.json"),
    ];
    for path in candidates {
        if !path.is_file() {
            continue;
        }
        let Ok(raw) = fs::read_to_string(&path) else {
            continue;
        };
        let Ok(v) = serde_json::from_str::<Value>(&raw) else {
            continue;
        };
        for k in [
            "device_code",
            "deviceCode",
            "code",
            "id",
        ] {
            if let Some(s) = v.get(k).and_then(|x| x.as_str()).map(str::trim) {
                if !s.is_empty() {
                    return true;
                }
            }
        }
    }
    false
}

fn xubei_local_any_port_open() -> bool {
    use crate::modules::wuxian_seamless_server;
    let timeout = Duration::from_millis(120);
    let active = wuxian_seamless_server::active_port();
    let mut ports: Vec<u16> = Vec::with_capacity(11);
    if active != 0 {
        ports.push(active);
    }
    for p in [14520u16, 14521, 14522, 14523, 14524, 35420, 35421, 35422, 35423, 35424] {
        if !ports.contains(&p) {
            ports.push(p);
        }
    }
    for port in ports {
        let addr = SocketAddr::from(([127, 0, 0, 1], port));
        if TcpStream::connect_timeout(&addr, timeout).is_ok() {
            return true;
        }
    }
    false
}

fn process_name_running(needle: &str) -> bool {
    // WP-4：进程全量扫描短 TTL 共享，避免一次 collect 内 3~5 次 refresh_processes
    struct ProcCache {
        at: Instant,
        names_lower: Vec<String>,
    }
    static CACHE: OnceLock<Mutex<Option<ProcCache>>> = OnceLock::new();
    let cache = CACHE.get_or_init(|| Mutex::new(None));

    let names = {
        let mut guard = match cache.lock() {
            Ok(g) => g,
            Err(_) => {
                let mut sys = System::new();
                sys.refresh_processes(ProcessesToUpdate::All, true);
                return sys.processes().values().any(|p| {
                    p.name()
                        .to_string_lossy()
                        .to_lowercase()
                        .contains(&needle.to_lowercase())
                });
            }
        };
        let need_refresh = guard
            .as_ref()
            .map(|c| c.at.elapsed() >= PROCESS_SCAN_TTL)
            .unwrap_or(true);
        if need_refresh {
            let mut sys = System::new();
            sys.refresh_processes(ProcessesToUpdate::All, true);
            let names_lower: Vec<String> = sys
                .processes()
                .values()
                .map(|p| p.name().to_string_lossy().to_lowercase())
                .collect();
            *guard = Some(ProcCache {
                at: Instant::now(),
                names_lower: names_lower.clone(),
            });
            names_lower
        } else {
            guard
                .as_ref()
                .map(|c| c.names_lower.clone())
                .unwrap_or_default()
        }
    };

    let needle_lower = needle.to_lowercase();
    names.iter().any(|n| n.contains(&needle_lower))
}
