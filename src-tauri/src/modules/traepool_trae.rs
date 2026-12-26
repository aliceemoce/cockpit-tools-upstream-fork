//! TraePool 拉号源（原生拉取 provider）
//!
//! TraePool 桌面端的「拉号」不是注册新号，而是向它的服务端
//! `POST {serverUrl}/api/v1/pool/lease` 领取一个**已注册好**的账号：
//! 服务端从账号池里挑一个 available 的号分配给当前卡密（毫秒级返回，
//! 不打开浏览器、不触发注册）。本模块只复刻这一条官方领取接口。
//!
//! 领到的账号直接组装成 Cockpit 的 `TraeImportPayload` 入库，
//! 之后的注入/启动仍由 Cockpit 自己的实例流程完成。

use base64::Engine as _;
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use std::fs;
use std::path::PathBuf;
use std::time::Duration;

const DEFAULT_SERVER: &str = "https://t0ym.xyz";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TraePoolConfig {
    #[serde(default, rename = "serverUrl")]
    pub server_url: String,
    #[serde(default)]
    pub code: String,
    #[serde(default, rename = "machineId")]
    pub machine_id: String,
}

impl Default for TraePoolConfig {
    fn default() -> Self {
        Self {
            server_url: DEFAULT_SERVER.to_string(),
            code: String::new(),
            machine_id: String::new(),
        }
    }
}

pub fn config_path() -> PathBuf {
    dirs::data_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join(".cockpit_tools")
        .join("traepool.json")
}

/// TraePool 桌面端自己的机器码（`%LOCALAPPDATA%\TraePool\machine.id`）。
fn detect_machine_id() -> String {
    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Some(local) = dirs::data_local_dir() {
        candidates.push(local.join("TraePool").join("machine.id"));
    }
    if let Ok(custom) = std::env::var("LOCALAPPDATA") {
        candidates.push(PathBuf::from(custom).join("TraePool").join("machine.id"));
    }
    for path in candidates {
        if let Ok(text) = fs::read_to_string(&path) {
            let trimmed = text.trim().to_string();
            if !trimmed.is_empty() {
                return trimmed;
            }
        }
    }
    String::new()
}

pub fn load_config() -> TraePoolConfig {
    let path = config_path();
    let mut cfg = if path.exists() {
        fs::read_to_string(&path)
            .ok()
            .and_then(|text| serde_json::from_str::<TraePoolConfig>(&text).ok())
            .unwrap_or_default()
    } else {
        TraePoolConfig::default()
    };
    if cfg.server_url.trim().is_empty() {
        cfg.server_url = DEFAULT_SERVER.to_string();
    }
    if cfg.machine_id.trim().is_empty() {
        cfg.machine_id = detect_machine_id();
    }
    cfg
}

pub fn save_config(
    server_url: Option<String>,
    code: Option<String>,
    machine_id: Option<String>,
) -> Result<TraePoolConfig, String> {
    let mut cfg = load_config();
    if let Some(url) = server_url {
        let trimmed = url.trim().trim_end_matches('/').to_string();
        cfg.server_url = if trimmed.is_empty() {
            DEFAULT_SERVER.to_string()
        } else {
            trimmed
        };
    }
    if let Some(code) = code {
        cfg.code = code.trim().to_uppercase();
    }
    if let Some(machine) = machine_id {
        let trimmed = machine.trim().to_string();
        if !trimmed.is_empty() {
            cfg.machine_id = trimmed;
        }
    }
    if cfg.machine_id.trim().is_empty() {
        cfg.machine_id = detect_machine_id();
    }

    let path = config_path();
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("创建配置目录失败: {e}"))?;
    }
    let text = serde_json::to_string_pretty(&cfg).map_err(|e| e.to_string())?;
    fs::write(&path, text).map_err(|e| format!("写入配置失败: {e}"))?;
    Ok(cfg)
}

fn mask_code(code: &str) -> String {
    let trimmed = code.trim();
    if trimmed.len() <= 6 {
        return if trimmed.is_empty() {
            String::new()
        } else {
            "******".to_string()
        };
    }
    let tail = &trimmed[trimmed.len() - 4..];
    format!("{}-****-****-{}", &trimmed[..4], tail)
}

pub fn get_config_view() -> Value {
    let cfg = load_config();
    json!({
        "serverUrl": cfg.server_url,
        "codeMasked": mask_code(&cfg.code),
        "hasCode": !cfg.code.trim().is_empty(),
        "machineId": cfg.machine_id,
        "configPath": config_path().to_string_lossy().to_string(),
    })
}

fn http_client() -> Result<reqwest::blocking::Client, String> {
    reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(30))
        .user_agent("Cockpit-TraePool/1.0")
        .build()
        .map_err(|e| format!("创建 HTTP 客户端失败: {e}"))
}

pub(crate) fn decode_jwt_claims(jwt: &str) -> Option<Value> {
    let payload = jwt.split('.').nth(1)?;
    let engine = base64::engine::general_purpose::URL_SAFE_NO_PAD;
    let bytes = match engine.decode(payload) {
        Ok(bytes) => bytes,
        Err(_) => {
            let padded = format!("{}{}", payload, "=".repeat((4 - payload.len() % 4) % 4));
            base64::engine::general_purpose::URL_SAFE.decode(padded).ok()?
        }
    };
    serde_json::from_slice::<Value>(&bytes).ok()
}

/// 把 TraePool 账号 + JWT claims 归一化成 Trae 官方 iCubeAuthInfo 结构。
///
/// 对齐 TraePool 官方 `switch_login.py::build_trae_auth_info`（即 trae 国际版助手
/// newSwitchManager.buildReferenceAuthData）：
///   - region=US → host=https://grow-normal.traeapi.us, userTag=usttp, storeRegion=USTTP
///     （官方明确注释：US 号用别名 api-us-east.trae.ai 会「注入后秒失效」，只有 grow-normal.traeapi.us 稳定）
///   - region=CN → host=https://api.trae.com.cn, userTag=cn, storeRegion=CN
///   - 其余 → host=https://api-sg-central.trae.ai, userTag=usttp, storeRegion=SG
///
/// Cockpit 的 `ensure_auth_raw_for_inject` 会从这些字段里读 host/region/userTag/account，
/// 并写出 `iCubeAuthInfo://icube.cloudide`。若缺这些字段，host 会回落到默认域名
/// https://grow-normal.trae.ai，导致 US 号的 session JWT 在错误域名下校验失败、
/// Trae 启动后删除 auth 字段并登出。
pub(crate) fn build_official_auth_raw(
    account: &Value,
    jwt: &str,
    user_id: &str,
    email: &str,
    exp: Option<i64>,
    iat: Option<i64>,
) -> Value {
    let region_hint = account
        .get("regionHint")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    let region = match region_hint.trim().to_ascii_uppercase().as_str() {
        "CN" | "CHINA" | "CHINA-NORTH" => "CN",
        "US" | "USEAST" | "US-EAST" | "US-EAST-1" => "US",
        _ => "SG",
    };
    let (host, user_tag, store_region, store_country_code) = match region {
        "CN" => (
            "https://api.trae.com.cn",
            "cn",
            "CN",
            "cn",
        ),
        "US" => (
            "https://grow-normal.traeapi.us",
            "usttp",
            "USTTP",
            "us",
        ),
        _ => (
            "https://api-sg-central.trae.ai",
            "usttp",
            "SG",
            "sg",
        ),
    };

    let now_sec = chrono::Utc::now().timestamp();
    let exp_sec = exp.unwrap_or_else(|| now_sec + 86400);
    let iat_sec = iat.unwrap_or(now_sec);
    let refresh_exp_sec = exp_sec + 30 * 24 * 3600; // 官方：refreshExpiredAt = expiredAt + 30 天
    let iso = |sec: i64| {
        chrono::DateTime::<chrono::Utc>::from_timestamp(sec, 0)
            .map(|v| v.to_rfc3339_opts(chrono::SecondsFormat::Millis, true))
            .unwrap_or_else(|| {
                chrono::DateTime::<chrono::Utc>::from_timestamp(now_sec, 0)
                    .unwrap()
                    .to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
            })
    };

    // 密码随 auth_raw 一起留存，供后续「重登刷新」使用（TraePool lease 只下发邮箱+密码）。
    let password = account
        .get("password")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let nickname = account
        .get("title")
        .and_then(|v| v.as_str())
        .filter(|s| !s.trim().is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| email.split('@').next().unwrap_or(email).to_string());

    // 保留 TraePool 原始 account 字段（含 regionHint / msToken / jwtToken 等），再覆盖
    // 官方注入所需的字段。merge_auth_fields 会原样保留，ensure_auth_raw_for_inject 会消费。
    let mut obj = account.as_object().cloned().unwrap_or_default();
    obj.insert("token".to_string(), Value::String(jwt.to_string()));
    obj.insert("accessToken".to_string(), Value::String(jwt.to_string()));
    obj.insert("refreshToken".to_string(), Value::String(String::new()));
    obj.insert("userId".to_string(), Value::String(user_id.to_string()));
    obj.insert("expiredAt".to_string(), Value::String(iso(exp_sec)));
    obj.insert("refreshExpiredAt".to_string(), Value::String(iso(refresh_exp_sec)));
    obj.insert("tokenReleaseAt".to_string(), Value::String(iso(iat_sec)));
    obj.insert("host".to_string(), Value::String(host.to_string()));
    obj.insert("loginHost".to_string(), Value::String(host.to_string()));
    obj.insert(
        "userRegion".to_string(),
        json!({ "region": region, "_aiRegion": region }),
    );
    obj.insert(
        "account".to_string(),
        json!({
            "username": nickname,
            "storeCountryCode": store_country_code,
            "storeRegion": store_region,
            "userTag": user_tag,
            "email": email,
            "password": password,
            "loginScope": "trae",
            "scope": "marscode",
        }),
    );
    Value::Object(obj)
}

/// 从 lease / current 响应里取 account 对象。
fn lease_account(lease: &Value) -> Option<Value> {
    let account = lease.get("account")?;
    if account.is_null() {
        return None;
    }
    Some(account.clone())
}

fn lease_error_message(body: &Value) -> (String, String) {
    let detail = body.get("detail").unwrap_or(&Value::Null);
    let code = detail
        .get("code")
        .and_then(|v| v.as_str())
        .or_else(|| body.get("code").and_then(|v| v.as_str()))
        .unwrap_or("")
        .to_string();
    let message = detail
        .get("message")
        .and_then(|v| v.as_str())
        .or_else(|| body.get("message").and_then(|v| v.as_str()))
        .or_else(|| body.get("error").and_then(|v| v.as_str()))
        .unwrap_or("TraePool 领取失败")
        .to_string();
    (code, message)
}

fn fetch_current(client: &reqwest::blocking::Client, server: &str, code: &str) -> Option<Value> {
    let url = format!(
        "{}/api/v1/pool/current?code={}",
        server.trim_end_matches('/'),
        urlencoding_encode(code)
    );
    let resp = client.get(url).send().ok()?;
    let body: Value = resp.json().ok()?;
    body.get("lease").cloned().filter(|v| !v.is_null())
}

/// 一次取回 `(当前持有的 lease, 服务端节流状态)`。
///
/// `/api/v1/pool/current` 同时返回 `lease` 与 `throttle`，服务端已把冷却剩余秒数
/// (`cooldownRemainingSec`)、封禁剩余秒数 (`blockRemainingSec`)、违规次数算好，
/// 客户端直接消费这些字段，避免本地时钟与服务端时差导致误判。
fn fetch_pool_snapshot(
    client: &reqwest::blocking::Client,
    server: &str,
    code: &str,
) -> (Option<Value>, Value) {
    let url = format!(
        "{}/api/v1/pool/current?code={}",
        server.trim_end_matches('/'),
        urlencoding_encode(code)
    );
    let body = client
        .get(url)
        .send()
        .ok()
        .and_then(|resp| resp.json::<Value>().ok())
        .unwrap_or(Value::Null);
    let lease = body.get("lease").cloned().filter(|v| !v.is_null());
    let throttle = body.get("throttle").cloned().unwrap_or(Value::Null);
    (lease, throttle)
}

fn throttle_u64(throttle: &Value, key: &str) -> u64 {
    throttle.get(key).and_then(|v| v.as_u64()).unwrap_or(0)
}

fn throttle_f64(throttle: &Value, key: &str) -> f64 {
    throttle.get(key).and_then(|v| v.as_f64()).unwrap_or(0.0)
}

/// 领取前门禁，逐条对齐服务端 `pool_logic._check_anti_abuse`：
///
/// ```text
/// 1. lease_block_until > now                → 直接拒绝（lease_blocked，不计新违规）
/// 2. last_lease_at == 0                     → 放行
/// 3. 距上次 >= 服务端下发的 cooldownSec     → 放行（**不写死**：线上服务端为 60s，
///    客户端自带的本地 server 是 180s，两套不同，必须以 `throttle.cooldownSec` 为准）
/// 4. 上一个号用够服务端下发的 minUsageRatio → 放行（线上当前为 0，即不校验用量）
/// 5. 其余                                    → record_violation + 封禁 10min/1d/7d
/// ```
///
/// 第 5 条是硬封禁，客户端必须在调用 `abandon` **之前**拦住：
/// 否则号已弃用、新号又领不到，还会把激活码封掉。
/// 返回 `Some(错误 JSON)` 表示不能继续。
fn lease_gate_error(
    throttle: &Value,
    usage_ratio: f64,
    min_ratio: f64,
    stage: &str,
    force: bool,
) -> Option<Value> {
    if throttle.is_null() {
        return None; // 服务端没给 throttle 时不额外拦截，交给服务端自己判
    }
    let block_remain = throttle_u64(throttle, "blockRemainingSec");
    let blocked = throttle
        .get("blocked")
        .and_then(|v| v.as_bool())
        .unwrap_or(false)
        || block_remain > 0;
    if blocked {
        return Some(json!({
            "success": false,
            "stage": stage,
            "code": "lease_blocked",
            "blocked": true,
            "blockRemainingSec": block_remain,
            "violationCount": throttle_u64(throttle, "violationCount"),
            "throttle": throttle.clone(),
            "message": format!(
                "TraePool 风控封禁中，还需 {} 才能领取。违规累计 {} 次。封禁期内任何领取都会被服务端拒绝，不会增加新违规，但也领不到号。",
                humanize_secs(block_remain),
                throttle_u64(throttle, "violationCount")
            ),
        }));
    }

    let cooldown_remain = throttle_u64(throttle, "cooldownRemainingSec");
    let last_lease_at = throttle_u64(throttle, "lastLeaseAt");
    if last_lease_at == 0 || cooldown_remain == 0 {
        return None; // 从未领过，或冷却已过
    }
    // 冷却未过：服务端的判据是「上一个号用够 minUsageRatio 就放行」。
    // 线上服务端当前下发 minUsageRatio=0 → `used/total >= 0` 恒成立 → 服务端**永远放行**，
    // 冷却期内领取不会判违规。只有 min_ratio > 0 且没用到门槛时才真会被判违规。
    if min_ratio <= 0.0 {
        return None; // 服务端不校验用量，冷却期内也会放行，不拦
    }
    if usage_ratio >= min_ratio {
        return None;
    }
    if force {
        return None; // 用户已确认，交给服务端判（此路径服务端才会记违规）
    }
    Some(json!({
        "success": false,
        "stage": stage,
        "code": "lease_cooldown",
        "cooldown": true,
        "need_confirm": true,
        "cooldownRemainingSec": cooldown_remain,
        "cooldownSec": throttle_u64(throttle, "cooldownSec"),
        "usageRatio": usage_ratio,
        "minUsageRatio": min_ratio,
        "violationCount": throttle_u64(throttle, "violationCount"),
        "throttle": throttle.clone(),
        "message": format!(
            "距上次领取仅过去 {}，服务端要求间隔 ≥ {} 或上一个号用够 {:.0}%（当前 {:.0}%）。此时领取会被判定为「恶意换号」：第 {} 次违规将封禁 {}。已阻止本次操作，未弃用任何账号。",
            humanize_secs(throttle_u64(throttle, "cooldownSec").saturating_sub(cooldown_remain)),
            humanize_secs(throttle_u64(throttle, "cooldownSec")),
            min_ratio * 100.0,
            usage_ratio * 100.0,
            throttle_u64(throttle, "violationCount") + 1,
            humanize_secs(if throttle_u64(throttle, "violationCount") == 0 {
                600
            } else if throttle_u64(throttle, "violationCount") == 1 {
                86400
            } else {
                604800
            }),
        ),
    }))
}

fn humanize_secs(secs: u64) -> String {
    if secs < 60 {
        format!("{secs} 秒")
    } else if secs < 3600 {
        format!("{} 分 {} 秒", secs / 60, secs % 60)
    } else if secs < 86400 {
        format!("{} 小时 {} 分", secs / 3600, (secs % 3600) / 60)
    } else {
        format!("{} 天", secs / 86400)
    }
}

/// 区域偏好归一化，对齐 TraePool 前端 `[`auto`,`US`,`SG`]`：
/// `auto`/空 → `None`（不传 region，服务端按入库顺序取最早的号）；
/// 其它按大写透传，服务端只认 US / SG / CN。
fn normalize_region(raw: Option<&str>) -> Option<String> {
    let value = raw.unwrap_or("").trim().to_ascii_uppercase();
    match value.as_str() {
        "" | "AUTO" | "自动" => None,
        "US" | "SG" | "CN" => Some(value),
        _ => None,
    }
}

fn urlencoding_encode(raw: &str) -> String {
    let mut out = String::new();
    for byte in raw.as_bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(*byte as char)
            }
            _ => out.push_str(&format!("%{:02X}", byte)),
        }
    }
    out
}

/// 领取（或复用当前持有的）一个 TraePool 账号，写入 Cockpit 账号池。
///
/// `region`：对齐 TraePool 前端的「区域偏好」——`None`=自动（不传，服务端按入库顺序取最早），
/// `Some("US")` / `Some("SG")` 指定区域。
pub fn pull_account(region: Option<String>, force: bool) -> Value {
    let cfg = load_config();
    if cfg.code.trim().is_empty() {
        return json!({
            "success": false,
            "message": "未配置 TraePool 卡密，请先在拉号面板填写卡密",
            "need_config": true,
        });
    }
    if cfg.machine_id.trim().is_empty() {
        return json!({
            "success": false,
            "message": "未找到 TraePool 机器码（%LOCALAPPDATA%\\TraePool\\machine.id）",
            "need_config": true,
        });
    }

    let client = match http_client() {
        Ok(client) => client,
        Err(err) => return json!({"success": false, "message": err}),
    };
    let server = cfg.server_url.trim_end_matches('/').to_string();

    // 先读服务端状态：已持有就直接复用（省一次 lease，避免 already_holding）；
    // 没持有才走门禁 → 领取。
    let (held, throttle) = fetch_pool_snapshot(&client, &server, &cfg.code);
    if let Some(current) = held {
        return import_lease_account(current, true, "traepool-reuse");
    }
    let min_ratio = throttle_f64(&throttle, "minUsageRatio");
    if let Some(err) = lease_gate_error(&throttle, 0.0, min_ratio, "gate", force) {
        return err;
    }

    let lease_url = format!("{server}/api/v1/pool/lease");
    let mut body = json!({ "code": cfg.code, "machineId": cfg.machine_id });
    if let Some(region) = normalize_region(region.as_deref()) {
        if let Some(obj) = body.as_object_mut() {
            obj.insert("region".into(), Value::String(region));
        }
    }

    let resp = match client.post(&lease_url).json(&body).send() {
        Ok(resp) => resp,
        Err(err) => {
            return json!({"success": false, "message": format!("连接 TraePool 服务失败: {err}")})
        }
    };
    let status = resp.status();
    let text = resp.text().unwrap_or_default();
    let parsed: Value = serde_json::from_str(&text).unwrap_or(Value::Null);

    let reused = false;
    let lease = if status.is_success() && parsed.get("ok").and_then(|v| v.as_bool()) == Some(true)
    {
        parsed.get("lease").cloned().unwrap_or(Value::Null)
    } else {
        let (code, message) = lease_error_message(&parsed);
        if code == "already_holding" {
            // 卡密当前已持有一个号：直接复用，不额外领取（避免触发风控）
            match fetch_current(&client, &server, &cfg.code) {
                Some(current) => {
                    current
                }
                None => {
                    return json!({
                        "success": false,
                        "message": "当前已持有账号但读取失败，请先在 TraePool 里「弃用」后再拉号",
                        "code": code,
                    })
                }
            }
        } else {
            return json!({
                "success": false,
                "message": message,
                "code": code,
                "status": status.as_u16(),
                "raw_preview": text.chars().take(240).collect::<String>(),
            });
        }
    };

    import_lease_account(lease, reused, "traepool-lease")
}

/// 将 TraePool lease 里的 account 组装成 Cockpit 入库记录（pull 与 switch 共用）。
fn import_lease_account(mut lease: Value, reused: bool, status_reason: &str) -> Value {
    let account = match lease_account(&lease) {
        Some(account) => account,
        None => {
            return json!({"success": false, "message": "TraePool 返回的账号为空（可能池里没有可用号）"})
        }
    };

    let email = account
        .get("email")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    let jwt = account
        .get("jwtToken")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    if email.is_empty() || jwt.is_empty() {
        return json!({"success": false, "message": "TraePool 返回的账号缺少 email/jwtToken"});
    }

    let refresh_token = account
        .get("refreshToken")
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    let claims = decode_jwt_claims(&jwt);
    let user_id = claims
        .as_ref()
        .and_then(|c| c.pointer("/data/id"))
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());
    let exp = claims
        .as_ref()
        .and_then(|c| c.get("exp"))
        .and_then(|v| v.as_i64())
        .or_else(|| {
            account
                .get("jwtExpiredAt")
                .and_then(|v| v.as_i64())
                .map(|ms| ms / 1000)
        });
    let iat = claims
        .as_ref()
        .and_then(|c| c.get("iat"))
        .and_then(|v| v.as_i64());

    // 归一化成 Trae 官方 auth 结构，确保注入写出正确的 host / userTag / storeRegion，
    // 否则 US 号的 session JWT 会在默认域名下校验失败、Trae 启动后登出。
    let official_auth_raw = build_official_auth_raw(
        &account,
        jwt.as_str(),
        user_id.as_deref().unwrap_or(""),
        email.as_str(),
        exp,
        iat,
    );

    let payload = crate::models::trae::TraeImportPayload {
        email: email.clone(),
        user_id: user_id.clone(),
        nickname: Some(email.split('@').next().unwrap_or("").to_string()),
        access_token: jwt.clone(),
        refresh_token,
        token_type: Some("Bearer".into()),
        expires_at: exp,
        plan_type: None,
        plan_reset_at: None,
        trae_auth_raw: Some(official_auth_raw),
        trae_profile_raw: None,
        trae_entitlement_raw: None,
        trae_usage_raw: None,
        trae_server_raw: None,
        trae_usertag_raw: None,
        status: Some("ready".into()),
        status_reason: Some(status_reason.to_string()),
    };

    match crate::modules::trae_account::upsert_account(payload) {
        Ok(saved) => {
            let message = if reused {
                "卡密当前已持有该号，已直接导入 Cockpit 账号池（未重复领取）"
            } else {
                "TraePool 拉号成功，已写入 Cockpit Trae 账号池"
            };
            json!({
                "success": true,
                "email": email,
                "id": saved.id,
                "access_token": jwt,
                "reused": reused,
                "message": message,
                "account": account,
                "lease": lease.take(),
            })
        }
        Err(err) => json!({
            "success": false,
            "email": email,
            "message": format!("拉号成功但写入 Cockpit 失败: {err}"),
        }),
    }
}

/// 从卡密状态里读取门槛 minUsageRatio（对齐官方前端 Oh(license)）。
/// 该字段为空表示无门槛，返回 0。
fn fetch_min_usage_ratio(
    client: &reqwest::blocking::Client,
    server: &str,
    code: &str,
) -> f64 {
    let license_url = format!(
        "{server}/api/v1/license/status?code={}",
        urlencoding_encode(code)
    );
    let body = client
        .get(license_url)
        .send()
        .ok()
        .and_then(|resp| resp.json::<Value>().ok());
    let license = body
        .as_ref()
        .and_then(|v| v.get("license").or_else(|| Some(v)));
    license
        .and_then(|v| v.get("minUsageRatio").or_else(|| v.get("min_usage_ratio")))
        .and_then(|v| v.as_f64())
        .unwrap_or(0.0)
        .max(0.0)
}

/// 计算当前持有号已用额度比例（对齐官方 Dh(quota, lease)）。
fn lease_usage_ratio(lease: &Value) -> f64 {
    let used = lease
        .get("quotaUsed")
        .and_then(|v| v.as_f64())
        .or_else(|| lease.get("used").and_then(|v| v.as_f64()))
        .unwrap_or(0.0);
    let total = lease
        .get("quotaTotal")
        .and_then(|v| v.as_f64())
        .or_else(|| lease.get("total").and_then(|v| v.as_f64()))
        .unwrap_or(0.0);
    if total <= 0.0 {
        0.0
    } else {
        (used / total).min(1.0).max(0.0)
    }
}

/// 真换号：复刻 TraePool 前端「弃用并换号」——先 abandon 当前号，再 lease 新号。
///
/// - force=true 时跳过「用够门槛」确认（对应前端二次 confirm 后再次触发）。
/// - 严格遵守 TraePool 自己的风控：只 abandon 一次、只 lease 一次，不重试、不并发；
///   服务端返回的节流 / lease_blocked / 阶梯封禁等错误原样透传，不做任何绕过。
pub fn switch_account(force: bool, region: Option<String>) -> Value {
    let cfg = load_config();
    if cfg.code.trim().is_empty() {
        return json!({"success": false, "message": "未配置 TraePool 卡密", "need_config": true});
    }
    if cfg.machine_id.trim().is_empty() {
        return json!({"success": false, "message": "未找到 TraePool 机器码", "need_config": true});
    }
    let client = match http_client() {
        Ok(client) => client,
        Err(err) => return json!({"success": false, "message": err}),
    };
    let server = cfg.server_url.trim_end_matches('/').to_string();

    // 1) 门禁：先读服务端 throttle，判「封禁中 / 冷却未过」。
    //    必须放在 abandon 之前——否则号已弃用、新号又被服务端拒绝，还白挨一次违规。
    let (current, throttle) = fetch_pool_snapshot(&client, &server, &cfg.code);
    let min_ratio = {
        let from_throttle = throttle_f64(&throttle, "minUsageRatio");
        if from_throttle > 0.0 {
            from_throttle
        } else {
            fetch_min_usage_ratio(&client, &server, &cfg.code)
        }
    };
    let usage = current.as_ref().map(lease_usage_ratio).unwrap_or(0.0);

    // 封禁中 / 冷却未过且用量不足 → 硬拒绝，force 也不放行（服务端必判违规）
    if let Some(err) = lease_gate_error(&throttle, usage, min_ratio, "gate", force) {
        return err;
    }

    // 2) 用够门槛确认（对齐官方二次 confirm）；force=true 表示用户已确认
    if !force && min_ratio > 0.0 && usage < min_ratio {
        return json!({
            "success": false,
            "need_confirm": true,
            "usageRatio": usage,
            "minUsageRatio": min_ratio,
            "cooldownRemainingSec": throttle_u64(&throttle, "cooldownRemainingSec"),
            "throttle": throttle.clone(),
            "message": format!(
                "当前账号才用了 {:.0}%，未到 {:.0}% 的「用够」门槛。冷却已过，服务端不会判违规，但官方仍建议先用完再换。确定要继续吗？",
                usage * 100.0,
                min_ratio * 100.0
            ),
        });
    }

    // 2) 弃用当前号（仅当确实持有；没有持有号直接领取）。只调用一次，不重试。
    if current.is_some() {
        let abandon_url = format!("{server}/api/v1/pool/abandon");
        let abandon_body = json!({
            "code": cfg.code,
            "machineId": cfg.machine_id,
            "reason": "user",
        });
        let ab = match client.post(&abandon_url).json(&abandon_body).send() {
            Ok(resp) => resp,
            Err(err) => {
                return json!({
                    "success": false,
                    "stage": "abandon",
                    "message": format!("调用 TraePool 弃用接口失败: {err}"),
                })
            }
        };
        let ab_status = ab.status();
        let ab_text = ab.text().unwrap_or_default();
        let ab_parsed: Value = serde_json::from_str(&ab_text).unwrap_or(Value::Null);
        if !ab_status.is_success() || ab_parsed.get("ok").and_then(|v| v.as_bool()) != Some(true) {
            let (code, message) = lease_error_message(&ab_parsed);
            return json!({
                "success": false,
                "stage": "abandon",
                "code": code,
                "message": message,
                "throttle": ab_parsed.get("throttle").cloned().unwrap_or(Value::Null),
                "status": ab_status.as_u16(),
            });
        }
    }

    // 3) 领取新号（紧跟弃用之后，一次调用；节流/封禁错误原样透传，不重试）
    let lease_url = format!("{server}/api/v1/pool/lease");
    let mut body = json!({ "code": cfg.code, "machineId": cfg.machine_id });
    if let Some(region) = normalize_region(region.as_deref()) {
        if let Some(obj) = body.as_object_mut() {
            obj.insert("region".into(), Value::String(region));
        }
    }
    let resp = match client.post(&lease_url).json(&body).send() {
        Ok(resp) => resp,
        Err(err) => {
            return json!({
                "success": false,
                "stage": "lease",
                "message": format!("连接 TraePool 服务失败: {err}"),
                "abandoned": true,
            })
        }
    };
    let status = resp.status();
    let text = resp.text().unwrap_or_default();
    let parsed: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
    if !status.is_success() || parsed.get("ok").and_then(|v| v.as_bool()) != Some(true) {
        let (code, message) = lease_error_message(&parsed);
        return json!({
            "success": false,
            "stage": "lease",
            "code": code,
            "message": message,
            "throttle": parsed.get("throttle").cloned().unwrap_or(Value::Null),
            "status": status.as_u16(),
            "abandoned": true,
        });
    }
    let lease = parsed.get("lease").cloned().unwrap_or(Value::Null);

    // 4) 新号入库，返回给前端注入 Trae
    let mut result = import_lease_account(lease, false, "traepool-switch");
    if result.get("success").and_then(|v| v.as_bool()) == Some(true) {
        if let Some(obj) = result.as_object_mut() {
            obj.insert("switched".into(), json!(true));
            obj.insert("message".into(), json!("已弃用旧号并领取新号，新号已写入 Cockpit 账号池"));
        }
    }
    result
}

/// 只读状态：卡密有效期 + 当前持有的号（不领取、不弃用）。
pub fn status() -> Value {
    let cfg = load_config();
    if cfg.code.trim().is_empty() {
        return json!({"ok": false, "message": "未配置卡密", "need_config": true});
    }
    let client = match http_client() {
        Ok(client) => client,
        Err(err) => return json!({"ok": false, "message": err}),
    };
    let server = cfg.server_url.trim_end_matches('/').to_string();
    let license_url = format!(
        "{server}/api/v1/license/status?code={}",
        urlencoding_encode(&cfg.code)
    );
    let license = client
        .get(license_url)
        .send()
        .ok()
        .and_then(|resp| resp.json::<Value>().ok())
        .unwrap_or(Value::Null);
    let (current, throttle) = fetch_pool_snapshot(&client, &server, &cfg.code);
    json!({
        "ok": true,
        "license": license.get("license").cloned().unwrap_or(Value::Null),
        "current": current,
        "throttle": throttle,
        "machineId": cfg.machine_id,
    })
}
