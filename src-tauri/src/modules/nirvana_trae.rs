//! 无忧小助手 — Trae IDE 模块。
//!
//! 移植自无忧小助手 v2.8.4 的 Trae 相关 IPC handler（11 个通道）。

use std::fs;
use std::path::PathBuf;
use std::time::Duration;

use serde_json::Value;

use super::nirvana_common::*;

/// Trae OAuth ClientID（移植自原版 `Ca` 常量）。
const TRAE_CLIENT_ID: &str = "ono9krqynydwx5";
/// Trae OAuth ExchangeToken 路径。
const TRAE_EXCHANGE_PATH: &str = "/trae/api/v3/oauth/ExchangeToken";
/// Trae API 默认 host 列表。
const TRAE_DEFAULT_HOSTS: &[&str] = &[
    "https://grow-normal.traeapi.us",
    "https://ug-normal.us.trae.ai",
    "https://ug-normal.trae.ai",
];
/// Trae 额度查询路径。
const TRAE_ENTITLEMENT_PATH: &str = "/trae/api/v1/pay/user_current_entitlement_list";

fn trae_data_dir() -> PathBuf {
    ide_data_dir(NirvanaIde::Trae)
}

pub fn detect_install_path() -> InstallPathResult {
    super::nirvana_common::detect_install_path(NirvanaIde::Trae)
}

/// 检测 Trae 版本（`trae:detect-edition`）。
pub fn detect_edition() -> Value {
    let data_dir = trae_data_dir();
    let is_cn = data_dir.join(".trae-cn").exists();
    serde_json::json!({
        "success": true,
        "edition": if is_cn { "CN" } else { "Global" },
    })
}

pub fn get_local_account() -> NirvanaLocalAccount {
    let accounts = crate::modules::trae_account::list_accounts();
    if accounts.is_empty() {
        return NirvanaLocalAccount {
            success: false,
            email: None,
            account_type: None,
            token_preview: None,
            message: Some("未检测到本地 Trae 账号".into()),
        };
    }
    let a = &accounts[0];
    let a_json = serde_json::to_value(a).unwrap_or_default();
    NirvanaLocalAccount {
        success: true,
        email: a_json.get("email").and_then(|v| v.as_str()).map(String::from),
        account_type: a_json.get("plan").and_then(|v| v.as_str()).map(String::from),
        token_preview: a_json.get("access_token").and_then(|v| v.as_str()).map(|t| {
            if t.len() > 20 { format!("{}...", &t[..20]) } else { t.to_string() }
        }),
        message: None,
    }
}

pub fn switch_with_token(email: String, token: String) -> Value {
    let email = email.trim().to_string();
    let token = token.trim().to_string();
    if email.is_empty() || token.is_empty() {
        return serde_json::json!({"success": false, "message": "邮箱或 Token 不能为空"});
    }

    // 只更新 access_token，不能把 refresh_token / trae_auth_raw 等字段清空。
    // 否则 inject_trae_account 的“切号前刷新”会报 refresh token 缺失。
    let existing = crate::modules::trae_account::list_accounts()
        .into_iter()
        .find(|account| account.email.eq_ignore_ascii_case(&email));

    let payload = match existing {
        Some(account) => crate::models::trae::TraeImportPayload {
            email: account.email,
            user_id: account.user_id,
            nickname: account.nickname,
            access_token: token,
            refresh_token: account.refresh_token,
            token_type: account.token_type,
            expires_at: account.expires_at,
            plan_type: account.plan_type,
            plan_reset_at: account.plan_reset_at,
            trae_auth_raw: account.trae_auth_raw,
            trae_profile_raw: account.trae_profile_raw,
            trae_entitlement_raw: account.trae_entitlement_raw,
            trae_usage_raw: account.trae_usage_raw,
            trae_server_raw: account.trae_server_raw,
            trae_usertag_raw: account.trae_usertag_raw,
            status: account.status,
            status_reason: account.status_reason,
        },
        None => crate::models::trae::TraeImportPayload {
            email: email.clone(),
            user_id: None,
            nickname: None,
            access_token: token,
            refresh_token: None,
            token_type: None,
            expires_at: None,
            plan_type: None,
            plan_reset_at: None,
            trae_auth_raw: None,
            trae_profile_raw: None,
            trae_entitlement_raw: None,
            trae_usage_raw: None,
            trae_server_raw: None,
            trae_usertag_raw: None,
            status: None,
            status_reason: None,
        },
    };
    match crate::modules::trae_account::upsert_account(payload) {
        Ok(_) => {
            let _ = append_switch_log(SwitchLogEntry {
                timestamp: now_timestamp(),
                ide: "trae".into(),
                from_email: None,
                to_email: email.clone(),
                success: true,
                message: Some("切换成功".into()),
            });
            serde_json::json!({"success": true, "message": format!("已切换到 {email}"), "email": email})
        }
        Err(e) => serde_json::json!({"success": false, "message": format!("切换失败: {e}")}),
    }
}

/// 云端拉号（对齐无忧 TraeSwitchPage：pre-pull → confirm-pull → 入库 Cockpit）。
pub fn pull_account(account_type: Option<String>, use_points: Option<bool>) -> Value {
    let account_type = account_type.unwrap_or_else(|| "FREE".into());
    let use_points = use_points.unwrap_or(false);
    let api_base =
        std::env::var("VITE_API_BASE_URL").unwrap_or_else(|_| "https://api.jzzcg.com".into());

    let client = match reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(45))
        .build()
    {
        Ok(c) => c,
        Err(e) => {
            return serde_json::json!({"success": false, "message": format!("创建 HTTP 客户端失败: {e}")});
        }
    };

    let Some(auth) = get_stored_jzzcg_auth_token() else {
        return serde_json::json!({
            "success": false,
            "message": "未找到无忧登录态（jzzcg_auth_token）。请先在无忧/本控制台登录后再拉号。"
        });
    };

    let pre_url = format!("{api_base}/api/trae-pool/pre-pull");
    let pre_body = serde_json::json!({
        "account_type": account_type,
        "use_points": use_points,
    });

    let pre_resp = match client
        .post(&pre_url)
        .header("Content-Type", "application/json")
        .header("Authorization", format!("Bearer {auth}"))
        .json(&pre_body)
        .send()
    {
        Ok(r) => r,
        Err(e) => {
            return serde_json::json!({"success": false, "message": format!("Trae 预拉号网络失败: {e}")});
        }
    };
    let pre_text = pre_resp.text().unwrap_or_default();
    let pre_json: Value = match serde_json::from_str(&pre_text) {
        Ok(v) => v,
        Err(e) => {
            return serde_json::json!({
                "success": false,
                "message": format!("Trae 预拉号响应解析失败: {e}"),
                "raw_preview": pre_text.chars().take(240).collect::<String>(),
            });
        }
    };
    let pre_ok = pre_json.get("success").and_then(|v| v.as_bool()).unwrap_or(false);
    if !pre_ok {
        let mut out = serde_json::json!({
            "success": false,
            "message": pre_json.get("message").and_then(|v| v.as_str()).unwrap_or("预拉号失败"),
        });
        if let Some(w) = pre_json.get("wait_seconds") {
            out["wait_seconds"] = w.clone();
        }
        return out;
    }
    let lock_token = pre_json
        .pointer("/data/lock_token")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let is_subscription_pull = pre_json
        .pointer("/data/is_subscription_pull")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    if lock_token.is_empty() {
        return serde_json::json!({"success": false, "message": "预拉号成功但缺少 lock_token"});
    }

    let confirm_url = format!("{api_base}/api/trae-pool/confirm-pull");
    let confirm_body = serde_json::json!({
        "lock_token": lock_token,
        "is_subscription_pull": is_subscription_pull,
    });
    let confirm_resp = match client
        .post(&confirm_url)
        .header("Content-Type", "application/json")
        .header("Authorization", format!("Bearer {auth}"))
        .json(&confirm_body)
        .send()
    {
        Ok(r) => r,
        Err(e) => {
            let _ = cancel_trae_pull(&client, &api_base, &auth, &lock_token, "network");
            return serde_json::json!({"success": false, "message": format!("Trae 确认拉号网络失败: {e}")});
        }
    };
    let confirm_text = confirm_resp.text().unwrap_or_default();
    let confirm_json: Value = match serde_json::from_str(&confirm_text) {
        Ok(v) => v,
        Err(e) => {
            let _ = cancel_trae_pull(&client, &api_base, &auth, &lock_token, "parse");
            return serde_json::json!({
                "success": false,
                "message": format!("Trae 确认拉号响应解析失败: {e}"),
                "raw_preview": confirm_text.chars().take(240).collect::<String>(),
            });
        }
    };
    let confirm_ok = confirm_json.get("success").and_then(|v| v.as_bool()).unwrap_or(false);
    let account = confirm_json.pointer("/data/account").cloned().unwrap_or(Value::Null);
    if !confirm_ok || account.is_null() {
        return serde_json::json!({
            "success": false,
            "message": confirm_json.get("message").and_then(|v| v.as_str()).unwrap_or("确认拉号失败，请重试"),
        });
    }

    let email = account
        .get("email")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    let access_token = account
        .get("access_token")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    if email.is_empty() || access_token.is_empty() {
        return serde_json::json!({"success": false, "message": "拉号成功但账号缺少 email/access_token"});
    }
    let refresh_token = account
        .get("refresh_token")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());
    let user_id = account
        .get("trae_user_id")
        .or_else(|| account.get("user_id"))
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());
    let nickname = account
        .get("username")
        .or_else(|| account.get("nickname"))
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());
    let plan_type = account
        .get("account_type")
        .or_else(|| account.get("plan_type"))
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());

    let payload = crate::models::trae::TraeImportPayload {
        email: email.clone(),
        user_id,
        nickname,
        access_token: access_token.clone(),
        refresh_token,
        token_type: Some("Bearer".into()),
        expires_at: None,
        plan_type,
        plan_reset_at: None,
        trae_auth_raw: Some(account.clone()),
        trae_profile_raw: None,
        trae_entitlement_raw: None,
        trae_usage_raw: None,
        trae_server_raw: None,
        trae_usertag_raw: None,
        status: Some("ready".into()),
        status_reason: Some("wuyou-trae-cloud-pull".into()),
    };

    match crate::modules::trae_account::upsert_account(payload) {
        Ok(saved) => serde_json::json!({
            "success": true,
            "email": email,
            "id": saved.id,
            "access_token": access_token,
            "message": "拉号成功并已写入 Cockpit Trae 账号池",
            "account": account,
        }),
        Err(e) => serde_json::json!({
            "success": false,
            "email": email,
            "access_token": access_token,
            "message": format!("拉号成功但写入 Cockpit 失败: {e}"),
            "account": account,
        }),
    }
}

fn cancel_trae_pull(
    client: &reqwest::blocking::Client,
    api_base: &str,
    auth: &str,
    lock_token: &str,
    reason: &str,
) -> Result<(), String> {
    let url = format!("{api_base}/api/trae-pool/cancel-pull");
    let body = serde_json::json!({"lock_token": lock_token, "reason": reason});
    client
        .post(url)
        .header("Content-Type", "application/json")
        .header("Authorization", format!("Bearer {auth}"))
        .json(&body)
        .send()
        .map(|_| ())
        .map_err(|e| e.to_string())
}

pub(crate) fn get_stored_jzzcg_auth_token() -> Option<String> {
    if let Ok(token) = std::env::var("JZZCG_AUTH_TOKEN") {
        if !token.is_empty() {
            return Some(token);
        }
    }

    // Cockpit Local 偏好（兼容字段）
    let mut candidates: Vec<PathBuf> = vec![super::nirvana_common::preferences_path()];
    // 原版无忧安装偏好：%AppData%/Roaming/nirvana/user-preferences.json → auth_token
    if let Some(roaming) = dirs::data_dir() {
        candidates.push(roaming.join("nirvana").join("user-preferences.json"));
        candidates.push(roaming.join("nirvana").join("user_preferences.json"));
    }
    if let Some(local) = dirs::data_local_dir() {
        candidates.push(local.join("nirvana").join("user-preferences.json"));
        candidates.push(local.join("nirvana").join("user_preferences.json"));
    }

    for prefs_path in candidates {
        if !prefs_path.exists() {
            continue;
        }
        let Ok(content) = fs::read_to_string(&prefs_path) else {
            continue;
        };
        let Ok(json) = serde_json::from_str::<Value>(&content) else {
            continue;
        };
        for key in ["auth_token", "jzzcg_auth_token", "token", "accessToken"] {
            if let Some(token) = json.get(key).and_then(|v| v.as_str()) {
                let token = token.trim();
                if !token.is_empty() {
                    return Some(token.to_string());
                }
            }
        }
    }
    None
}


// batch_verify 定义在下方（RT 探活移植版）

/// 查询本地额度（`trae:query-local-quota`）。
pub fn query_local_quota() -> NirvanaUsage {
    let accounts = crate::modules::trae_account::list_accounts();
    if let Some(a) = accounts.first() {
        let a_json = serde_json::to_value(a).unwrap_or_default();
        if let Some(usage) = a_json.get("trae_usage_raw") {
            if let Some(plan) = usage.get("quota") {
                return NirvanaUsage {
                    success: true,
                    usage_type: a_json.get("plan").and_then(|v| v.as_str()).map(String::from),
                    requests_used: plan.get("used").and_then(|v| v.as_u64()),
                    requests_limit: plan.get("limit").and_then(|v| v.as_u64()),
                    reset_date: None,
                    message: None,
                };
            }
        }
    }
    NirvanaUsage {
        success: true,
        usage_type: None,
        requests_used: None,
        requests_limit: None,
        reset_date: None,
        message: Some("无额度数据".into()),
    }
}

/// 查询额度（`trae:query-quota`）。
/// 移植自原版：查 entitlement_list，401 时自动用 RT 刷新重试。
pub fn query_quota(params: Option<Value>) -> Value {
    let params = params.unwrap_or(Value::Null);
    let email = params.get("email").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
    let access_token = params.get("access_token").and_then(|v| v.as_str()).unwrap_or("").to_string();
    let host = params.get("host").and_then(|v| v.as_str()).map(String::from);
    let refresh_token = params.get("refresh_token").and_then(|v| v.as_str()).unwrap_or("").to_string();
    let device_id = params.get("device_id").and_then(|v| v.as_str()).unwrap_or("").to_string();
    let device_private_pem = params.get("device_private_pem").and_then(|v| v.as_str()).unwrap_or("").to_string();
    let device_public_pem = params.get("device_public_pem").and_then(|v| v.as_str()).unwrap_or("").to_string();
    let machine_id = params.get("machine_id").and_then(|v| v.as_str()).unwrap_or("").to_string();
    let oauth_host = params.get("oauth_host").and_then(|v| v.as_str()).map(String::from);
    if access_token.is_empty() {
        return serde_json::json!({"success": false, "message": "缺 access_token"});
    }
    // 第一次尝试查额度
    let mut result = trae_entitlement_query(&access_token, host.as_deref());
    // 401 且有 RT + 设备身份 → 自动刷新重试
    let is_401 = result.get("status").and_then(|v| v.as_u64()).map(|s| s == 401 || s == 403).unwrap_or(false)
        || !result.get("success").and_then(|v| v.as_bool()).unwrap_or(false);
    let has_device_identity = !refresh_token.is_empty() && !device_id.is_empty()
        && !device_private_pem.is_empty() && !device_public_pem.is_empty();
    if is_401 && has_device_identity {
        eprintln!("[trae:query-quota] AT 401, 用 refresh_token 刷新后重试");
        let mid = if !machine_id.is_empty() { machine_id.clone() } else { trae_derive_machine_id(&email) };
        match trae_rt_refresh(&refresh_token, &device_id, &device_private_pem, &device_public_pem, &mid, oauth_host.as_deref()) {
            Ok(refresh_result) => {
                let new_token = refresh_result.get("token").and_then(|v| v.as_str()).unwrap_or("").to_string();
                if !new_token.is_empty() {
                    result = trae_entitlement_query(&new_token, host.as_deref());
                    // 附加新 token 信息
                    if let Some(obj) = result.as_object_mut() {
                        obj.insert("newAccessToken".into(), Value::String(new_token));
                        if let Some(rt) = refresh_result.get("refreshToken").and_then(|v| v.as_str()) {
                            obj.insert("newRefreshToken".into(), Value::String(rt.to_string()));
                        }
                    }
                }
            }
            Err(e) => {
                eprintln!("[trae:query-quota] refresh 失败: {e}");
            }
        }
    } else if is_401 && !has_device_identity {
        eprintln!("[trae:query-quota] AT 401 但缺 refresh_token/设备身份，无法自动刷新");
    }
    result
}

/// 缓存操作（`trae:cache:*`）。
pub fn cache_get(key: String) -> Value {
    let cache_dir = dirs::data_local_dir().unwrap_or_default().join("nirvana").join("trae_cache");
    let path = cache_dir.join(&key);
    if path.exists() {
        match fs::read_to_string(&path) {
            Ok(content) => serde_json::json!({"success": true, "value": content}),
            Err(e) => serde_json::json!({"success": false, "message": format!("读取失败: {e}")}),
        }
    } else {
        serde_json::json!({"success": false, "message": "缓存不存在"})
    }
}

pub fn cache_set(key: String, value: String) -> Value {
    let cache_dir = dirs::data_local_dir().unwrap_or_default().join("nirvana").join("trae_cache");
    if let Err(e) = fs::create_dir_all(&cache_dir) {
        return serde_json::json!({"success": false, "message": format!("创建缓存目录失败: {e}")});
    }
    match fs::write(cache_dir.join(&key), value) {
        Ok(_) => serde_json::json!({"success": true}),
        Err(e) => serde_json::json!({"success": false, "message": format!("写入失败: {e}")}),
    }
}

pub fn cache_delete(key: String) -> Value {
    let cache_dir = dirs::data_local_dir().unwrap_or_default().join("nirvana").join("trae_cache");
    let path = cache_dir.join(&key);
    if path.exists() {
        let _ = fs::remove_file(&path);
    }
    serde_json::json!({"success": true})
}

pub fn cache_list() -> Value {
    let cache_dir = dirs::data_local_dir().unwrap_or_default().join("nirvana").join("trae_cache");
    let mut keys = Vec::new();
    if cache_dir.exists() {
        if let Ok(entries) = fs::read_dir(&cache_dir) {
            for entry in entries.flatten() {
                if let Some(name) = entry.file_name().to_str() {
                    keys.push(name.to_string());
                }
            }
        }
    }
    serde_json::json!({"success": true, "keys": keys})
}

/// 列出账号（`trae:accounts-list`）。
pub fn accounts_list() -> Vec<Value> {
    crate::modules::trae_account::list_accounts()
        .into_iter()
        .map(|a| serde_json::to_value(a).unwrap_or_default())
        .collect()
}

/// 删除账号（`trae:accounts-delete`）。
pub fn accounts_delete(email: String) -> Value {
    let accounts = crate::modules::trae_account::list_accounts();
    if let Some(acc) = accounts.iter().find(|a| a.email == email) {
        match crate::modules::trae_account::remove_account(&acc.id) {
            Ok(_) => serde_json::json!({"success": true, "message": "已删除"}),
            Err(e) => serde_json::json!({"success": false, "message": format!("删除失败: {e}")}),
        }
    } else {
        serde_json::json!({"success": false, "message": "未找到该账号"})
    }
}

pub fn cleaner_run() -> NirvanaCleanResult {
    eprintln!("[nirvana:trae:cleaner] 开始环境清理");
    if let Err(e) = close_ide(NirvanaIde::Trae) {
        return NirvanaCleanResult { success: false, message: format!("关闭 Trae 失败: {e}") };
    }
    std::thread::sleep(Duration::from_secs(2));
    let data_dir = trae_data_dir();
    let targets = ["Cache", "CachedData", "Code Cache", "GPUCache", "logs"];
    let mut cleaned = 0u32;
    for name in &targets {
        let path = data_dir.join(name);
        if path.exists() {
            if path.is_dir() { if fs::remove_dir_all(&path).is_ok() { cleaned += 1; } }
            else if fs::remove_file(&path).is_ok() { cleaned += 1; }
        }
    }
    if let Err(e) = start_ide(NirvanaIde::Trae) { eprintln!("[nirvana:trae:cleaner] 重启失败: {e}"); }
    NirvanaCleanResult { success: true, message: format!("已清理 {cleaned} 项") }
}

// ──────────────────────────── Trae 真实 API 调用（移植自原版 `hx` 处理器） ────────────────────────────

/// 批量验证 Trae 账号（移植自原版 `trae:accounts:batch-verify` — RT 探活）。
/// 对每个账号用 refresh_token + 设备身份做 ExchangeToken 刷新，成功即有效。
pub fn batch_verify(accounts: Vec<Value>) -> BatchVerifyResult {
    if accounts.is_empty() {
        return BatchVerifyResult { success: false, results: Vec::new(), message: Some("账号列表为空".into()) };
    }
    eprintln!("[trae:batch-verify] 开始 RT 探活 {} 个账号", accounts.len());
    let mut results: Vec<BatchVerifyItem> = Vec::new();
    for item in &accounts {
        let email = item.get("email").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
        let refresh_token = item.get("refreshToken").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
        let device_id = item.get("deviceId").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
        let device_private_pem = item.get("devicePrivatePem").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
        let device_public_pem = item.get("devicePublicPem").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
        let machine_id = item.get("machineId").and_then(|v| v.as_str()).unwrap_or("").to_string();
        let oauth_host = item.get("oauthHost").and_then(|v| v.as_str()).map(String::from);
        // 检查必要字段
        if email.is_empty() || refresh_token.is_empty() || device_id.is_empty()
            || device_private_pem.is_empty() || device_public_pem.is_empty() {
            results.push(BatchVerifyItem {
                email, valid: false, account_type: None,
                message: Some("账号缺 refresh_token 或设备身份".into()),
            });
            continue;
        }
        let mid = if !machine_id.is_empty() { machine_id } else { trae_derive_machine_id(&email) };
        // RT 探活：尝试 ExchangeToken
        match trae_rt_refresh(&refresh_token, &device_id, &device_private_pem, &device_public_pem, &mid, oauth_host.as_deref()) {
            Ok(refresh_result) => {
                let token = refresh_result.get("token").and_then(|v| v.as_str()).unwrap_or("");
                if !token.is_empty() {
                    results.push(BatchVerifyItem {
                        email, valid: true,
                        account_type: Some("PRO".into()),
                        message: Some(format!("RT 探活成功 | bind={}",
                            refresh_result.get("deviceBindStatus").and_then(|v| v.as_str()).unwrap_or("?"))),
                    });
                } else {
                    results.push(BatchVerifyItem {
                        email, valid: false, account_type: None,
                        message: Some("RT 刷新返回空 token".into()),
                    });
                }
            }
            Err(e) => {
                let err_msg = e.to_string();
                let is_network = err_msg.contains("timeout") || err_msg.contains("ENOTFOUND")
                    || err_msg.contains("ECONN") || err_msg.contains("socket");
                results.push(BatchVerifyItem {
                    email, valid: false,
                    account_type: if is_network { Some("NETWORK".into()) } else { None },
                    message: Some(err_msg),
                });
            }
        }
    }
    let valid_count = results.iter().filter(|r| r.valid).count();
    eprintln!("[trae:batch-verify] 完成: {}/{} 有效", valid_count, accounts.len());
    BatchVerifyResult {
        success: true,
        results,
        message: Some(format!("RT 探活完成: {}/{} 有效", valid_count, accounts.len())),
    }
}

// ──────────── Trae API 辅助函数（移植自原版 `Tr`, `Xr`, `jr`, `ox`） ────────────

/// Trae RT 刷新（移植自原版 `Tr(refreshToken, deviceIdentity)`）。
/// 用 refresh_token + 设备身份向多个 host 发 ExchangeToken 请求。
fn trae_rt_refresh(
    refresh_token: &str,
    device_id: &str,
    private_key_pem: &str,
    public_key_pem: &str,
    machine_id: &str,
    oauth_host: Option<&str>,
) -> Result<Value, String> {
    if refresh_token.is_empty() {
        return Err("缺 refresh_token".into());
    }
    if device_id.is_empty() || private_key_pem.is_empty() || public_key_pem.is_empty() {
        return Err("缺设备身份 (device_id / 私钥 / 公钥)".into());
    }
    // 构造 DeviceInfo（移植自原版 `cx(deviceIdentity)`）
    let machine_id_hash = {
        use sha2::Digest;
        let result = sha2::Sha256::digest(machine_id.as_bytes());
        format!("{:x}", result)
    };
    let device_info = serde_json::json!({
        "DeviceID": device_id,
        "MachineID": machine_id_hash,
        "PlatformCode": "IDE_PC",
        "DeviceType": "PC",
        "DeviceName": std::env::var("COMPUTERNAME").unwrap_or_else(|_| "DESKTOP-TRAE".into()),
        "DeviceModel": "",
        "ClientVersion": "3.5.66",
        "DevicePublicKey": public_key_pem,
        "DeviceBrand": "System Product Name",
        "DeviceCPU": "",
        "OSInfo": "Windows",
        "OSVersion": "10.0.19045"
    });
    // 构造 host 列表（oauthHost 优先）
    let mut hosts: Vec<String> = Vec::new();
    if let Some(oh) = oauth_host {
        if !oh.is_empty() { hosts.push(oh.to_string()); }
    }
    for h in TRAE_DEFAULT_HOSTS {
        if !hosts.contains(&h.to_string()) { hosts.push(h.to_string()); }
    }
    let client = reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(30))
        .build()
        .map_err(|e| format!("创建 HTTP 客户端失败: {e}"))?;
    let mut last_error = String::new();
    for host in &hosts {
        let timestamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);
        let nonce = format!("{:032x}", rand_u64());
        // 构造签名（移植自原版 `ax("POST", ExchangePath, ClientID, refreshToken, privateKeyPEM)`）
        let sign_content = format!("POST\n{TRAE_EXCHANGE_PATH}\n{TRAE_CLIENT_ID}\n{refresh_token}\n{timestamp}\n{nonce}");
        let signature = match trae_rsa_sign(sign_content.as_bytes(), private_key_pem) {
            Ok(s) => s,
            Err(e) => {
                last_error = format!("{host}: RSA 签名失败: {e}");
                eprintln!("[trae:rt-refresh] {last_error}");
                continue;
            }
        };
        let body = serde_json::json!({
            "ClientID": TRAE_CLIENT_ID,
            "ClientSecret": "",
            "RefreshToken": refresh_token,
            "DeviceInfo": device_info,
            "DeviceProof": {
                "Signature": signature,
                "Timestamp": timestamp,
                "Nonce": nonce,
            },
            "IDEVersion": "3.5.66"
        });
        let url = format!("{host}{TRAE_EXCHANGE_PATH}");
        eprintln!("[trae:rt-refresh] ExchangeToken(RT) -> {url}");
        let resp = client
            .post(&url)
            .header("Content-Type", "application/json")
            .header("Accept", "application/json")
            .json(&body)
            .send();
        let resp = match resp {
            Ok(r) => r,
            Err(e) => {
                last_error = format!("{host}: {e}");
                continue;
            }
        };
        let text = match resp.text() {
            Ok(t) => t,
            Err(e) => { last_error = format!("{host}: 读取响应失败: {e}"); continue; }
        };
        let json: Value = match serde_json::from_str(&text) {
            Ok(j) => j,
            Err(_) => { last_error = format!("{host}: HTTP {} 非 JSON", &text[..text.len().min(120)]); continue; }
        };
        let result = json.get("Result").cloned().unwrap_or(Value::Null);
        let error = json.get("ResponseMetadata").and_then(|m| m.get("Error")).cloned();
        if let Some(err) = error {
            let code = err.get("Code").and_then(|v| v.as_str()).unwrap_or("?");
            let msg = err.get("Message").and_then(|v| v.as_str()).unwrap_or(&text[..text.len().min(160)]);
            last_error = format!("{host}: {code} {msg}");
            if code == "20403" {
                return Err(format!("设备身份与该号不匹配: {msg}"));
            }
            continue;
        }
        let token = result.get("Token").and_then(|v| v.as_str()).unwrap_or("").to_string();
        if token.is_empty() {
            last_error = format!("{host}: Result.Token 为空");
            continue;
        }
        // 检查 token source
        let source = trae_jwt_source(&token);
        if source != "refresh_token" {
            last_error = format!("{host}: AT 的 source={source} 不是 refresh_token");
            continue;
        }
        eprintln!("[trae:rt-refresh] ✓ {host} 出 token (bind={})",
            result.get("DeviceBindStatus").and_then(|v| v.as_str()).unwrap_or("?"));
        return Ok(serde_json::json!({
            "token": token,
            "refreshToken": result.get("RefreshToken").and_then(|v| v.as_str()).unwrap_or(""),
            "tokenExpireAt": result.get("TokenExpireAt").and_then(|v| v.as_i64()).unwrap_or(0),
            "refreshExpireAt": result.get("RefreshExpireAt").and_then(|v| v.as_i64()).unwrap_or(0),
            "deviceBindStatus": result.get("DeviceBindStatus").and_then(|v| v.as_str()).unwrap_or(""),
            "boundDeviceId": result.get("BoundDeviceID").and_then(|v| v.as_str()).unwrap_or(""),
            "host": host,
        }));
    }
    Err(format!("所有 host 都失败: {last_error}"))
}

/// Trae 额度查询（移植自原版 `Xr(accessToken, host)`）。
/// 尝试多个 host 查 entitlement_list。
fn trae_entitlement_query(access_token: &str, preferred_host: Option<&str>) -> Value {
    if access_token.is_empty() {
        return serde_json::json!({"success": false, "message": "no access_token"});
    }
    let mut hosts: Vec<String> = Vec::new();
    if let Some(h) = preferred_host {
        if !h.is_empty() { hosts.push(h.trim_end_matches('/').to_string()); }
    }
    for h in TRAE_DEFAULT_HOSTS {
        let h = h.trim_end_matches('/').to_string();
        if !hosts.contains(&h) { hosts.push(h); }
    }
    let client = match reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(20))
        .build() {
        Ok(c) => c,
        Err(e) => return serde_json::json!({"success": false, "message": format!("创建 HTTP 客户端失败: {e}")}),
    };
    let body = serde_json::json!({"require_usage": true}).to_string();
    let mut last_error = String::new();
    let mut last_status: u16 = 0;
    for host in &hosts {
        let url = format!("{host}{TRAE_ENTITLEMENT_PATH}");
        let resp = client
            .post(&url)
            .header("Content-Type", "application/json")
            .header("Accept", "application/json, text/plain, */*")
            .header("Origin", "https://www.trae.ai")
            .header("Referer", "https://www.trae.ai/")
            .header("User-Agent", "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/124.0.0.0 Safari/537.36")
            .header("Authorization", format!("Cloud-IDE-JWT {access_token}"))
            .body(body.clone())
            .send();
        match resp {
            Ok(r) => {
                last_status = r.status().as_u16();
                if last_status == 200 {
                    if let Ok(text) = r.text() {
                        if text.contains("user_entitlement_pack_list") {
                            if let Ok(json) = serde_json::from_str::<Value>(&text) {
                                let parsed = trae_parse_entitlement(&json);
                                return serde_json::json!({"success": true, "data": parsed, "status": 200});
                            }
                        }
                    }
                }
                last_error = format!("{host} HTTP {last_status}");
            }
            Err(e) => {
                last_error = format!("{host} {e}");
            }
        }
    }
    serde_json::json!({"success": false, "message": last_error, "status": last_status})
}

/// 解析 Trae entitlement 响应（移植自原版 `ox(response)`）。
fn trae_parse_entitlement(json: &Value) -> Value {
    let mut plan_type = "Free".to_string();
    let mut reset_time: i64 = 0;
    let mut total_dollar_limit: f64 = 0.0;
    let mut total_dollar_used: f64 = 0.0;
    let mut fast_limit: f64 = 0.0;
    let mut fast_used: f64 = 0.0;
    let mut slow_limit: f64 = 0.0;
    let mut slow_used: f64 = 0.0;
    let mut advanced_limit: f64 = 0.0;
    let mut advanced_used: f64 = 0.0;
    let mut autocomplete_limit: f64 = 0.0;
    let mut autocomplete_used: f64 = 0.0;
    let packs = json.get("user_entitlement_pack_list").and_then(|v| v.as_array()).cloned().unwrap_or_default();
    for pack in &packs {
        let info = pack.get("entitlement_base_info").cloned().unwrap_or(Value::Null);
        let usage = pack.get("usage").cloned().unwrap_or(Value::Null);
        let quota = info.get("quota").cloned().unwrap_or(Value::Null);
        let product_type = info.get("product_type").and_then(|v| v.as_i64()).unwrap_or(0);
        if product_type == 2 {
            // 额外额度包
            total_dollar_limit += quota.get("bonus_usage_limit").and_then(|v| v.as_f64()).unwrap_or(0.0);
            total_dollar_used += usage.get("bonus_usage_amount").and_then(|v| v.as_f64()).unwrap_or(0.0);
        } else {
            let product_id = info.get("product_id").and_then(|v| v.as_i64()).unwrap_or(0);
            plan_type = if product_id == 0 { "Free".into() } else { "Pro".into() };
            reset_time = info.get("end_time").and_then(|v| v.as_i64()).unwrap_or(0).max(reset_time);
            total_dollar_limit += quota.get("basic_usage_limit").and_then(|v| v.as_f64()).unwrap_or(0.0);
            total_dollar_used += usage.get("basic_usage_amount").and_then(|v| v.as_f64()).unwrap_or(0.0);
            total_dollar_limit += quota.get("bonus_usage_limit").and_then(|v| v.as_f64()).unwrap_or(0.0);
            total_dollar_used += usage.get("bonus_usage_amount").and_then(|v| v.as_f64()).unwrap_or(0.0);
            fast_limit += quota.get("premium_model_fast_request_limit").and_then(|v| v.as_f64()).unwrap_or(0.0);
            fast_used += usage.get("premium_model_fast_amount").and_then(|v| v.as_f64()).unwrap_or(0.0);
            slow_limit += quota.get("premium_model_slow_request_limit").and_then(|v| v.as_f64()).unwrap_or(0.0);
            slow_used += usage.get("premium_model_slow_amount").and_then(|v| v.as_f64()).unwrap_or(0.0);
            advanced_limit += quota.get("advanced_model_request_limit").and_then(|v| v.as_f64()).unwrap_or(0.0);
            advanced_used += usage.get("advanced_model_amount").and_then(|v| v.as_f64()).unwrap_or(0.0);
            autocomplete_limit += quota.get("auto_completion_limit").and_then(|v| v.as_f64()).unwrap_or(0.0);
            autocomplete_used += usage.get("auto_completion_amount").and_then(|v| v.as_f64()).unwrap_or(0.0);
        }
    }
    serde_json::json!({
        "plan_type": plan_type,
        "reset_time": reset_time,
        "total_dollar_limit": total_dollar_limit,
        "total_dollar_used": total_dollar_used,
        "total_dollar_left": (total_dollar_limit - total_dollar_used).max(0.0),
        "fast_request_limit": fast_limit,
        "fast_request_used": fast_used,
        "slow_request_limit": slow_limit,
        "slow_request_used": slow_used,
        "advanced_limit": advanced_limit,
        "advanced_used": advanced_used,
        "autocomplete_limit": autocomplete_limit,
        "autocomplete_used": autocomplete_used,
    })
}

/// RSA-SHA256 签名（Trae 设备身份验证用）。
fn trae_rsa_sign(data: &[u8], private_key_pem: &str) -> Result<String, String> {
    use rsa::pkcs8::DecodePrivateKey;
    use sha2::Digest;

    let private_key = rsa::RsaPrivateKey::from_pkcs8_pem(private_key_pem)
        .map_err(|e| format!("解析 PKCS8 私钥失败: {e}"))?;

    // SHA-256 哈希
    let hash = sha2::Sha256::digest(data);

    // PKCS#1 v1.5 DigestInfo 前缀 (SHA-256)
    let digest_info_prefix: &[u8] = &[
        0x30, 0x31, 0x30, 0x0d, 0x06, 0x09, 0x60, 0x86,
        0x48, 0x01, 0x65, 0x03, 0x04, 0x02, 0x01, 0x05,
        0x00, 0x04, 0x20,
    ];
    let mut digest_info = Vec::with_capacity(digest_info_prefix.len() + hash.len());
    digest_info.extend_from_slice(digest_info_prefix);
    digest_info.extend_from_slice(&hash);

    // 用 Pkcs1v15Sign::new_unprefixed() 签名（传入完整 DigestInfo）
    let padding = rsa::pkcs1v15::Pkcs1v15Sign::new_unprefixed();
    let sig_bytes = private_key
        .sign(padding, &digest_info)
        .map_err(|e| format!("RSA 签名失败: {e}"))?;

    Ok(base64::Engine::encode(&base64::engine::general_purpose::STANDARD, &sig_bytes))
}

/// 从 JWT 中提取 source 字段（移植自原版 `Fs(token)`）。
fn trae_jwt_source(token: &str) -> String {
    let parts: Vec<&str> = token.split('.').collect();
    if parts.len() != 3 { return String::new(); }
    let payload = parts[1].replace('-', "+").replace('_', "/");
    let padded = format!("{}{}", payload, "=".repeat((4 - payload.len() % 4) % 4));
    match base64::Engine::decode(&base64::engine::general_purpose::STANDARD, &padded) {
        Ok(bytes) => {
            if let Ok(json) = serde_json::from_slice::<Value>(&bytes) {
                json.get("data").and_then(|d| d.get("source")).and_then(|v| v.as_str()).unwrap_or("").to_string()
            } else { String::new() }
        }
        Err(_) => String::new(),
    }
}

/// 从 email 派生 machine_id（移植自原版 `jr(email)`）。
fn trae_derive_machine_id(email: &str) -> String {
    use sha2::Digest;
    let hash = sha2::Sha256::digest(email.trim().to_lowercase().as_bytes());
    let hex = format!("{:x}", hash);
    format!("{}-{}-{}-{}-{}",
        &hex[0..8], &hex[8..12], &hex[12..16], &hex[16..20], &hex[20..32])
}

/// 生成随机 u64。
fn rand_u64() -> u64 {
    use std::collections::hash_map::RandomState;
    use std::hash::{BuildHasher, Hasher};
    let s = RandomState::new();
    let mut h = s.build_hasher();
    h.write_u64(std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0));
    h.finish()
}

#[cfg(test)]
mod live_pull_tests {
    use super::*;

    #[test]
    fn live_trae_cloud_pull_saves_to_cockpit() {
        // 订阅拉号：本机积分=0。失败时打印真实错误（冷却/积分）供 qa 留痕。
        let result = pull_account(Some("FREE".into()), Some(false));
        let success = result.get("success").and_then(|v| v.as_bool()).unwrap_or(false);
        let email = result.get("email").and_then(|v| v.as_str()).unwrap_or("").to_string();
        let id = result.get("id").and_then(|v| v.as_str()).unwrap_or("").to_string();
        let message = result
            .get("message")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        eprintln!("[trae live pull] success={success} email={email} id={id} message={message}");

        let evidence = serde_json::json!({
            "success": success,
            "email": email,
            "id": id,
            "message": message,
            "has_access_token": result.get("access_token").and_then(|v| v.as_str()).map(|s| !s.is_empty()).unwrap_or(false),
        });
        let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("docs")
            .join("qa")
            .join("_trae_live_pull_rust.json");
        let _ = fs::write(&path, serde_json::to_string_pretty(&evidence).unwrap_or_default());

        if let Some(wait) = result.get("wait_seconds").and_then(|v| v.as_u64()) {
            eprintln!("[trae live pull] cooling down wait_seconds={wait}");
            // 冷却不算实现失败；由 qa 记录
            return;
        }
        if message.contains("积分不足") {
            eprintln!("[trae live pull] points insufficient; subscription path should be used");
            return;
        }
        assert!(success, "trae cloud pull failed: {message}");
        assert!(!email.is_empty(), "missing email");
        assert!(!id.is_empty(), "missing cockpit account id");
        let saved = crate::modules::trae_account::list_accounts()
            .into_iter()
            .any(|a| a.email.eq_ignore_ascii_case(&email));
        assert!(saved, "pulled account not found in Cockpit Trae pool: {email}");
    }


#[test]
fn upsert_live_trae_artifact_into_cockpit() {
    let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("docs")
        .join("qa")
        .join("_trae_live_account_for_upsert.json");
    let content = fs::read_to_string(&path).expect("missing live account artifact");
    let account: Value = serde_json::from_str(&content).expect("invalid artifact json");
    let email = account.get("email").and_then(|v| v.as_str()).unwrap_or("").to_string();
    let access_token = account.get("access_token").and_then(|v| v.as_str()).unwrap_or("").to_string();
    assert!(!email.is_empty() && !access_token.is_empty());
    let payload = crate::models::trae::TraeImportPayload {
        email: email.clone(),
        user_id: account.get("trae_user_id").and_then(|v| v.as_str()).map(str::to_string),
        nickname: account.get("username").and_then(|v| v.as_str()).map(str::to_string),
        access_token,
        refresh_token: account.get("refresh_token").and_then(|v| v.as_str()).map(str::to_string),
        token_type: Some("Bearer".into()),
        expires_at: None,
        plan_type: account.get("account_type").and_then(|v| v.as_str()).map(str::to_string),
        plan_reset_at: None,
        trae_auth_raw: Some(account.clone()),
        trae_profile_raw: None,
        trae_entitlement_raw: None,
        trae_usage_raw: None,
        trae_server_raw: None,
        trae_usertag_raw: None,
        status: Some("ready".into()),
        status_reason: Some("wuyou-trae-cloud-pull-live".into()),
    };
    let saved = crate::modules::trae_account::upsert_account(payload).expect("upsert");
    eprintln!("[trae upsert] id={} email={}", saved.id, saved.email);
    let found = crate::modules::trae_account::list_accounts()
        .into_iter()
        .any(|a| a.id == saved.id || a.email.eq_ignore_ascii_case(&email));
    assert!(found, "saved account missing from cockpit pool");
    let inject_result = crate::modules::trae_account::inject_to_trae(&saved.id);
    eprintln!("[trae inject] {:?}", inject_result);
    let local = crate::modules::nirvana_trae_switcher::read_current_trae_email(
        &crate::modules::nirvana_trae_switcher::get_trae_data_dir().unwrap_or_default(),
    );
    eprintln!("[trae local email after inject] {:?}", local);
    let evidence = serde_json::json!({
        "success": true,
        "email": saved.email,
        "id": saved.id,
        "source": "live-artifact-upsert",
        "inject_ok": inject_result.is_ok(),
        "inject_err": inject_result.err().map(|e| e),
        "local_email_after_inject": local,
    });
    let out = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("docs")
        .join("qa")
        .join("_trae_live_cockpit_upsert.json");
    let _ = fs::write(out, serde_json::to_string_pretty(&evidence).unwrap_or_default());
    assert!(evidence["inject_ok"].as_bool().unwrap_or(false), "inject_to_trae failed");
}


    #[test]
    fn auth_token_readable_from_original_nirvana_prefs() {
        let token = get_stored_jzzcg_auth_token();
        assert!(token.is_some(), "expected Roaming/nirvana/user-preferences.json auth_token");
        assert!(token.unwrap().len() > 20);
    }
}
