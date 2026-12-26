//! 无忧小助手 — Warp IDE 模块。
//!
//! 移植自无忧小助手 v2.8.4 的 Warp 相关 IPC handler（8 个通道）。

use std::fs;
use std::path::PathBuf;
use std::time::Duration;

use serde_json::Value;

use super::nirvana_common::*;

/// Warp Firebase API Key（移植自原版 `Fl` 常量）。
const WARP_FIREBASE_API_KEY: &str = "AIzaSyBdy3O3S9hrdayLJxJ7mriBR4qgUaUygAs";

/// Warp GraphQL 端点 host。
const WARP_API_HOST: &str = "app.warp.dev";

fn warp_data_dir() -> PathBuf {
    ide_data_dir(NirvanaIde::Warp)
}

fn warp_accounts_file() -> PathBuf {
    dirs::data_local_dir()
        .unwrap_or_default()
        .join("nirvana")
        .join("warp_accounts.json")
}

pub fn detect_install_path() -> InstallPathResult {
    super::nirvana_common::detect_install_path(NirvanaIde::Warp)
}

pub fn get_local_account() -> NirvanaLocalAccount {
    let path = warp_accounts_file();
    if !path.exists() {
        return NirvanaLocalAccount {
            success: false, email: None, account_type: None, token_preview: None,
            message: Some("未检测到本地 Warp 账号".into()),
        };
    }
    match fs::read_to_string(&path) {
        Ok(content) => {
            let accounts: Vec<Value> = serde_json::from_str(&content).unwrap_or_default();
            if let Some(a) = accounts.first() {
                NirvanaLocalAccount {
                    success: true,
                    email: a.get("email").and_then(|v| v.as_str()).map(String::from),
                    account_type: a.get("plan").and_then(|v| v.as_str()).map(String::from),
                    token_preview: a.get("token").and_then(|v| v.as_str()).map(|t| {
                        if t.len() > 20 { format!("{}...", &t[..20]) } else { t.to_string() }
                    }),
                    message: None,
                }
            } else {
                NirvanaLocalAccount {
                    success: false, email: None, account_type: None, token_preview: None,
                    message: Some("账号列表为空".into()),
                }
            }
        }
        Err(_) => NirvanaLocalAccount {
            success: false, email: None, account_type: None, token_preview: None,
            message: Some("读取账号文件失败".into()),
        },
    }
}

pub fn switch_account(email: String, token: String) -> NirvanaSwitchResult {
    let email = email.trim().to_string();
    let token = token.trim().to_string();
    if email.is_empty() || token.is_empty() {
        return NirvanaSwitchResult { success: false, message: "邮箱或 Token 不能为空".into(), email: None };
    }
    let path = warp_accounts_file();
    let dir = path.parent().unwrap();
    if let Err(e) = fs::create_dir_all(dir) {
        return NirvanaSwitchResult { success: false, message: format!("创建目录失败: {e}"), email: None };
    }
    let mut accounts: Vec<Value> = if path.exists() {
        fs::read_to_string(&path).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
    } else {
        Vec::new()
    };
    // 更新或添加账号
    let new_account = serde_json::json!({"email": email, "token": token, "plan": "pro", "switchedAt": now_timestamp()});
    if let Some(existing) = accounts.iter_mut().find(|a| a.get("email").and_then(|v| v.as_str()) == Some(&email)) {
        *existing = new_account;
    } else {
        accounts.push(new_account);
    }
    match fs::write(&path, serde_json::to_string_pretty(&accounts).unwrap_or_default()) {
        Ok(_) => {
            let _ = append_switch_log(SwitchLogEntry {
                timestamp: now_timestamp(), ide: "warp".into(),
                from_email: None, to_email: email.clone(), success: true,
                message: Some("切换成功".into()),
            });
            NirvanaSwitchResult { success: true, message: format!("已切换到 {email}"), email: Some(email) }
        }
        Err(e) => NirvanaSwitchResult { success: false, message: format!("写入失败: {e}"), email: None },
    }
}

/// 列出账号（`warp:accounts-list`）。
pub fn accounts_list() -> Vec<Value> {
    let path = warp_accounts_file();
    if !path.exists() { return Vec::new(); }
    fs::read_to_string(&path)
        .ok()
        .and_then(|s| serde_json::from_str::<Vec<Value>>(&s).ok())
        .unwrap_or_default()
}

/// 删除账号（`warp:accounts-delete`）。
pub fn accounts_delete(email: String) -> Value {
    let path = warp_accounts_file();
    if !path.exists() {
        return serde_json::json!({"success": false, "message": "无账号文件"});
    }
    let mut accounts: Vec<Value> = match fs::read_to_string(&path) {
        Ok(s) => serde_json::from_str(&s).unwrap_or_default(),
        Err(_) => return serde_json::json!({"success": false, "message": "读取失败"}),
    };
    let before = accounts.len();
    accounts.retain(|a| a.get("email").and_then(|v| v.as_str()) != Some(&email));
    if accounts.len() == before {
        return serde_json::json!({"success": false, "message": "未找到该账号"});
    }
    match fs::write(&path, serde_json::to_string_pretty(&accounts).unwrap_or_default()) {
        Ok(_) => serde_json::json!({"success": true, "message": "已删除"}),
        Err(e) => serde_json::json!({"success": false, "message": format!("写入失败: {e}")}),
    }
}

// batch_verify 和 verify_token 定义在下方（真实 API 移植版）


pub fn smart_import_check() -> Value {
    serde_json::json!({"success": true, "canImport": false, "message": "暂无可导入的 Warp 账号"})
}

pub fn force_clean() -> NirvanaCleanResult {
    eprintln!("[nirvana:warp:force-clean] 开始强制清理");
    if let Err(e) = close_ide(NirvanaIde::Warp) {
        return NirvanaCleanResult { success: false, message: format!("关闭 Warp 失败: {e}") };
    }
    std::thread::sleep(Duration::from_secs(2));
    let data_dir = warp_data_dir();
    let targets = ["Cache", "CachedData", "Code Cache", "GPUCache", "logs", "Local Storage"];
    let mut cleaned = 0u32;
    for name in &targets {
        let path = data_dir.join(name);
        if path.exists() {
            if path.is_dir() { if fs::remove_dir_all(&path).is_ok() { cleaned += 1; } }
            else if fs::remove_file(&path).is_ok() { cleaned += 1; }
        }
    }
    NirvanaCleanResult { success: true, message: format!("已清理 {cleaned} 项") }
}

pub fn restore_machine_guid() -> NirvanaRestoreResult {
    super::nirvana_common::restore_original_machine_guid()
}

// ──────────────────────────── Warp 真实 API 调用（移植自原版 `wy` 处理器） ────────────────────────────

/// 验证 Warp Token（移植自原版 `warp:verify-token`）。
/// 流程：Firebase JWT 刷新 → GraphQL 额度查询 + 封禁检测。
pub fn verify_token(token: Option<String>) -> Value {
    let id_token = token.unwrap_or_default().trim().to_string();
    if id_token.is_empty() {
        return serde_json::json!({"success": false, "message": "Token 不能为空"});
    }
    // 尝试刷新 token（如果 id_token 返回 401 则用 refresh_token 刷新）
    let refresh_result = warp_refresh_token(&id_token, "");
    let (actual_token, refreshed) = match refresh_result {
        Some(r) => (r.token.clone(), r.refreshed),
        None => return serde_json::json!({"success": false, "message": "Token 无效且 refreshToken 刷新失败"}),
    };
    // 并行查额度和封禁状态
    let usage = warp_get_usage(&actual_token);
    let ban = warp_check_ban(&actual_token);
    if ban.banned {
        return serde_json::json!({
            "success": false,
            "message": format!("账号已被封禁 (AI HTTP {})", ban.http_status),
            "isBanned": true
        });
    }
    match usage {
        Some(u) => serde_json::json!({
            "success": true,
            "isBanned": false,
            "tokenRefreshed": refreshed,
            "data": {
                "plan": u.plan,
                "totalLimit": u.total_limit,
                "usedLimit": u.used_limit,
                "remaining": u.remaining,
                "isUnlimited": u.is_unlimited,
                "customerType": u.customer_type,
            }
        }),
        None => serde_json::json!({"success": false, "message": "Token 无效或已过期"}),
    }
}

/// 批量验证 Warp 账号（移植自原版 `warp:accounts:batch-verify`）。
/// 流程：Firebase JWT 刷新 → 额度查询 + 封禁检测，每批 10 个并发。
pub fn batch_verify(accounts: Vec<Value>) -> BatchVerifyResult {
    if accounts.is_empty() {
        return BatchVerifyResult { success: false, results: Vec::new(), message: Some("没有账号需要验证".into()) };
    }
    eprintln!("[warp:batch-verify] 开始验证 {} 个账号", accounts.len());
    let mut results: Vec<BatchVerifyItem> = Vec::new();
    let batch_size = 10;
    for chunk in accounts.chunks(batch_size) {
        for item in chunk {
            let email = item.get("email").and_then(|v| v.as_str()).unwrap_or("").to_string();
            let id_token = item.get("apiKey").or(item.get("idToken")).or(item.get("token"))
                .and_then(|v| v.as_str()).unwrap_or("").to_string();
            let refresh_token = item.get("refreshToken").and_then(|v| v.as_str()).unwrap_or("").to_string();
            // 1. 刷新 token
            let refresh_result = warp_refresh_token(&id_token, &refresh_token);
            let actual_token = match refresh_result {
                Some(r) => r.token,
                None => {
                    results.push(BatchVerifyItem {
                        email, valid: false, account_type: None,
                        message: Some("Token 无效且 refreshToken 刷新失败".into()),
                    });
                    continue;
                }
            };
            // 2. 查额度 + 封禁
            let ban = warp_check_ban(&actual_token);
            if ban.banned {
                results.push(BatchVerifyItem {
                    email, valid: false,
                    account_type: Some("BANNED".into()),
                    message: Some(format!("账号已被封禁 (AI HTTP {})", ban.http_status)),
                });
                continue;
            }
            let usage = warp_get_usage(&actual_token);
            match usage {
                Some(u) => {
                    let account_type = if u.is_unlimited || (u.customer_type != "FREE" && u.customer_type != "N/A") {
                        "PRO".to_string()
                    } else {
                        "FREE".to_string()
                    };
                    results.push(BatchVerifyItem {
                        email, valid: true,
                        account_type: Some(account_type),
                        message: Some(format!("{}/{} ({})", u.remaining, u.total_limit, u.plan)),
                    });
                }
                None => {
                    results.push(BatchVerifyItem {
                        email, valid: false, account_type: None,
                        message: Some("无法获取额度信息".into()),
                    });
                }
            }
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    let valid_count = results.iter().filter(|r| r.valid).count();
    eprintln!("[warp:batch-verify] 完成: 有效 {}/{}", valid_count, accounts.len());
    BatchVerifyResult {
        success: true,
        results,
        message: Some(format!("验证完成: 有效 {}/{}", valid_count, accounts.len())),
    }
}

// ──────────── Warp API 辅助函数（移植自原版 `Pr`, `_s`, `ks`, `Ul`） ────────────

struct WarpTokenRefresh {
    token: String,
    refreshed: bool,
}

struct WarpUsageInfo {
    plan: String,
    customer_type: String,
    total_limit: i64,
    used_limit: i64,
    remaining: i64,
    is_unlimited: bool,
}

struct WarpBanInfo {
    banned: bool,
    http_status: u16,
}

/// Warp token 刷新（移植自原版 `Pr(idToken, refreshToken)`）。
/// 先用 idToken 调 GraphQL 检查是否 401，如果不是 401 则直接返回；
/// 如果是 401 则用 refreshToken 调 Firebase 刷新。
fn warp_refresh_token(id_token: &str, refresh_token: &str) -> Option<WarpTokenRefresh> {
    // 先检查 idToken 是否还有效
    if !id_token.is_empty() {
        let valid = warp_graphql_check(id_token);
        if valid {
            return Some(WarpTokenRefresh { token: id_token.to_string(), refreshed: false });
        }
        eprintln!("[warp:refresh] idToken 返回 401，尝试 Firebase 刷新...");
    }
    // 用 refreshToken 刷新
    if refresh_token.is_empty() {
        if id_token.is_empty() { return None; }
        // idToken 存在但 401 且无 refresh_token
        return None;
    }
    warp_firebase_refresh(refresh_token)
}

/// 检查 idToken 是否有效（移植自原版 `Pr` 中的 GraphQL 检查）。
fn warp_graphql_check(id_token: &str) -> bool {
    let client = match reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(15))
        .no_proxy()
        .build() {
        Ok(c) => c,
        Err(_) => return false,
    };
    let body = serde_json::json!({
        "operationName": "GetRequestLimitInfo",
        "variables": { "requestContext": warp_request_context() },
        "query": "query GetRequestLimitInfo($requestContext: RequestContext!) { user(requestContext: $requestContext) { __typename } }"
    });
    let resp = client
        .post(format!("https://{WARP_API_HOST}/graphql/v2?op=GetRequestLimitInfo"))
        .headers(warp_auth_headers(id_token))
        .body(body.to_string())
        .send();
    match resp {
        Ok(r) => r.status() != 401,
        Err(_) => false,
    }
}

/// Firebase token 刷新（移植自原版 `Ul(refreshToken)`）。
fn warp_firebase_refresh(refresh_token: &str) -> Option<WarpTokenRefresh> {
    let client = match reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(15))
        .build() {
        Ok(c) => c,
        Err(e) => { eprintln!("[warp:firebase] 创建 HTTP 客户端失败: {e}"); return None; }
    };
    let url = format!("https://{WARP_API_HOST}/proxy/token?key={WARP_FIREBASE_API_KEY}");
    let body = format!("grant_type=refresh_token&refresh_token={}", refresh_token);
    let resp = client
        .post(&url)
        .header("Content-Type", "application/x-www-form-urlencoded")
        .header("X-Nirvana-Passthrough", "1")
        .body(body)
        .send();
    match resp {
        Ok(r) => {
            if r.status() != 200 {
                eprintln!("[warp:firebase] Token 刷新失败: HTTP {}", r.status());
                return None;
            }
            match r.text() {
                Ok(text) => {
                    if let Ok(json) = serde_json::from_str::<Value>(&text) {
                        let id_token = json.get("id_token").and_then(|v| v.as_str()).unwrap_or("").to_string();
                        if id_token.is_empty() { return None; }
                        Some(WarpTokenRefresh { token: id_token, refreshed: true })
                    } else { None }
                }
                Err(_) => None,
            }
        }
        Err(e) => { eprintln!("[warp:firebase] 请求失败: {e}"); None }
    }
}

/// Warp GraphQL 额度查询（移植自原版 `_s(idToken)`）。
fn warp_get_usage(id_token: &str) -> Option<WarpUsageInfo> {
    let client = match reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(15))
        .build() {
        Ok(c) => c,
        Err(_) => return None,
    };
    let body = serde_json::json!({
        "operationName": "GetRequestLimitInfo",
        "variables": { "requestContext": warp_request_context() },
        "query": r#"query GetRequestLimitInfo($requestContext: RequestContext!) {
            user(requestContext: $requestContext) {
                __typename
                ... on UserOutput {
                    user {
                        workspaces { billingMetadata { customerType tier { name } } }
                        requestLimitInfo { isUnlimited nextRefreshTime requestLimit requestsUsedSinceLastRefresh }
                    }
                }
            }
        }"#
    });
    let resp = client
        .post(format!("https://{WARP_API_HOST}/graphql/v2?op=GetRequestLimitInfo"))
        .headers(warp_auth_headers(id_token))
        .body(body.to_string())
        .send();
    let r = match resp {
        Ok(r) => r,
        Err(e) => { eprintln!("[warp:usage] 请求失败: {e}"); return None; }
    };
    if r.status() != 200 { return None; }
    let text = r.text().ok()?;
    let json: Value = serde_json::from_str(&text).ok()?;
    let user = json.get("data")?.get("data")?.get("user")?;
    if user.get("__typename")?.as_str() != Some("UserOutput") { return None; }
    let user_data = user.get("user")?;
    let limit_info = user_data.get("requestLimitInfo")?;
    let total = limit_info.get("requestLimit").and_then(|v| v.as_i64()).unwrap_or(0);
    let used = limit_info.get("requestsUsedSinceLastRefresh").and_then(|v| v.as_i64()).unwrap_or(0);
    let is_unlimited = limit_info.get("isUnlimited").and_then(|v| v.as_bool()).unwrap_or(false);
    let billing = user_data.get("workspaces")?.as_array()?.first()?.get("billingMetadata")?;
    let plan = billing.get("tier")?.get("name").and_then(|v| v.as_str()).unwrap_or("N/A").to_string();
    let customer_type = billing.get("customerType").and_then(|v| v.as_str()).unwrap_or("N/A").to_string();
    Some(WarpUsageInfo {
        plan, customer_type,
        total_limit: total, used_limit: used,
        remaining: total - used,
        is_unlimited,
    })
}

/// Warp 封禁检测（移植自原版 `ks(idToken)`）。
/// 向 `/ai/multi-agent` 发 grpc-web 请求，HTTP 403 = 封禁。
fn warp_check_ban(id_token: &str) -> WarpBanInfo {
    let client = match reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(15))
        .build() {
        Ok(c) => c,
        Err(_) => return WarpBanInfo { banned: false, http_status: 0 },
    };
    // 先发 /client/login 预热（原版做法）
    let _ = client
        .post(format!("https://{WARP_API_HOST}/client/login"))
        .headers(warp_auth_headers(id_token))
        .header("Content-Length", "0")
        .send();
    // 再发 /ai/multi-agent 检测封禁
    let protobuf_body: [u8; 2] = [10, 0]; // 最小 grpc-web protobuf
    let mut headers = warp_auth_headers(id_token);
    headers.insert("Content-Type", "application/grpc-web+proto".parse().unwrap());
    let resp = client
        .post(format!("https://{WARP_API_HOST}/ai/multi-agent"))
        .headers(headers)
        .header("Content-Length", protobuf_body.len().to_string())
        .body(protobuf_body.to_vec())
        .send();
    match resp {
        Ok(r) => {
            let status = r.status().as_u16();
            WarpBanInfo { banned: status == 403, http_status: status }
        }
        Err(_) => WarpBanInfo { banned: false, http_status: 0 },
    }
}

/// 构造 Warp 认证 headers（移植自原版 `Vr(token)`）。
fn warp_auth_headers(token: &str) -> reqwest::header::HeaderMap {
    let mut headers = reqwest::header::HeaderMap::new();
    headers.insert("Content-Type", "application/json".parse().unwrap());
    headers.insert("Authorization", format!("Bearer {token}").parse().unwrap());
    headers.insert("x-warp-client-version", "v0.2026.02.04.08.20.stable_03".parse().unwrap());
    headers.insert("x-warp-client-id", "warp-app".parse().unwrap());
    headers.insert("x-warp-os-name", "Windows".parse().unwrap());
    headers.insert("x-warp-os-category", "Windows".parse().unwrap());
    headers.insert("x-warp-os-version", "10 (19045)".parse().unwrap());
    headers.insert("Host", WARP_API_HOST.parse().unwrap());
    headers
}

/// 构造 Warp GraphQL requestContext（移植自原版 `Ml()`）。
fn warp_request_context() -> Value {
    serde_json::json!({
        "clientContext": { "version": "v0.2026.02.04.08.20.stable_03" },
        "osContext": { "category": "Windows", "name": "Windows", "version": "10 (19045)" }
    })
}
