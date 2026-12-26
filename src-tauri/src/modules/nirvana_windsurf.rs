//! 无忧小助手 — Windsurf IDE 模块。
//!
//! 移植自无忧小助手 v2.8.4 的 Windsurf 相关 IPC handler（5 个通道）。

use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use serde_json::Value;

use super::nirvana_common::*;

/// Windsurf self-serve API 端点（移植自原版 `WINDSURF_AUTH1_API_SERVER_URL` + `GET_USER_STATUS`）。
const WINDSURF_SELF_SERVE_URL: &str =
    "https://server.self-serve.windsurf.com/exa.seat_management_pb.SeatManagementService/GetUserStatus";

/// 全局取消标志（`windsurf:abort-verify` 设置）。
static ABORT_VERIFY: AtomicBool = AtomicBool::new(false);

fn windsurf_data_dir() -> PathBuf {
    ide_data_dir(NirvanaIde::Windsurf)
}

fn windsurf_accounts_file() -> PathBuf {
    dirs::data_local_dir()
        .unwrap_or_default()
        .join("nirvana")
        .join("windsurf_accounts.json")
}

pub fn detect_install_path() -> InstallPathResult {
    super::nirvana_common::detect_install_path(NirvanaIde::Windsurf)
}

pub fn get_local_account() -> NirvanaLocalAccount {
    let accounts = crate::modules::windsurf_account::list_accounts();
    if accounts.is_empty() {
        return NirvanaLocalAccount {
            success: false, email: None, account_type: None, token_preview: None,
            message: Some("未检测到本地 Windsurf 账号".into()),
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

// batch_verify 和 batch_verify_json 定义在下方（批量验证段）

/// 列出账号（`windsurf:accounts-list`）。
pub fn accounts_list() -> Vec<Value> {
    crate::modules::windsurf_account::list_accounts()
        .into_iter()
        .map(|a| serde_json::to_value(a).unwrap_or_default())
        .collect()
}

/// 删除账号（`windsurf:accounts-delete`）。
pub fn accounts_delete(email: String) -> Value {
    let accounts = crate::modules::windsurf_account::list_accounts();
    if let Some(acc) = accounts.iter().find(|a| a.github_email.as_deref() == Some(&email) || a.github_login == email) {
        match crate::modules::windsurf_account::remove_account(&acc.id) {
            Ok(_) => serde_json::json!({"success": true, "message": "已删除"}),
            Err(e) => serde_json::json!({"success": false, "message": format!("删除失败: {e}")}),
        }
    } else {
        serde_json::json!({"success": false, "message": "未找到该账号"})
    }
}

/// 执行清理（`windsurf:cleaner:run`）。
pub fn cleaner_run() -> NirvanaCleanResult {
    eprintln!("[nirvana:windsurf:cleaner] 开始环境清理");
    if let Err(e) = close_ide(NirvanaIde::Windsurf) {
        return NirvanaCleanResult { success: false, message: format!("关闭 Windsurf 失败: {e}") };
    }
    std::thread::sleep(Duration::from_secs(2));
    let data_dir = windsurf_data_dir();
    let targets = ["Cache", "CachedData", "Code Cache", "GPUCache", "logs"];
    let mut cleaned = 0u32;
    for name in &targets {
        let path = data_dir.join(name);
        if path.exists() {
            if path.is_dir() { if fs::remove_dir_all(&path).is_ok() { cleaned += 1; } }
            else if fs::remove_file(&path).is_ok() { cleaned += 1; }
        }
    }
    if let Err(e) = start_ide(NirvanaIde::Windsurf) { eprintln!("[nirvana:windsurf:cleaner] 重启失败: {e}"); }
    NirvanaCleanResult { success: true, message: format!("已清理 {cleaned} 项") }
}

/// 还原机器码（`windsurf:restore-machine-guid`）。
pub fn restore_machine_guid() -> NirvanaRestoreResult {
    super::nirvana_common::restore_original_machine_guid()
}

/// 验证 API Key（`windsurf:verify-apikey`）。
/// 移植自原版：直连 + 系统代理双重验证，调用 Windsurf self-serve API。
pub fn verify_apikey(api_key: Option<String>) -> Value {
    let key = api_key.unwrap_or_default().trim().to_string();
    if key.is_empty() {
        return serde_json::json!({"success": false, "message": "API Key 不能为空"});
    }
    // 基本格式检查（原版 `le.isValid(k)` 检查长度 > 20）
    if key.len() <= 20 {
        return serde_json::json!({"success": false, "message": "API Key 格式无效"});
    }

    eprintln!("[windsurf:verify-apikey] 验证 API Key: {}...", &key[..20]);

    let body = serde_json::json!({
        "metadata": {
            "ide_name": "WINDSURF",
            "ide_version": "1.0.0",
            "extension_version": "1.0.0",
            "api_key": key,
        }
    });

    // 1. 尝试直连（超时 15s）
    let direct_result = try_verify_apikey_request(&body, &key, Some(Duration::from_secs(15)));
    match direct_result {
        ApiKeyVerifyOutcome::Success { plan } => {
            eprintln!("[windsurf:verify-apikey] ✓ 直连验证成功, plan: {plan}");
            return serde_json::json!({"success": true, "message": "验证成功", "plan": plan});
        }
        ApiKeyVerifyOutcome::Expired => {
            eprintln!("[windsurf:verify-apikey] ✗ API Key 已失效 (直连)");
            return serde_json::json!({"success": false, "message": "API Key 已失效"});
        }
        ApiKeyVerifyOutcome::Invalid => {
            eprintln!("[windsurf:verify-apikey] ✗ API Key 无效 (直连)");
            return serde_json::json!({"success": false, "message": "API Key 无效"});
        }
        ApiKeyVerifyOutcome::NetworkError(_) => {
            eprintln!("[windsurf:verify-apikey] 直连失败，尝试使用系统代理...");
        }
    }

    // 2. 直连失败，尝试系统代理（不设置 proxy，让 reqwest 自动使用环境变量代理，超时 30s）
    let proxy_result = try_verify_apikey_request_via_proxy(&body, &key);
    match proxy_result {
        ApiKeyVerifyOutcome::Success { plan } => {
            eprintln!("[windsurf:verify-apikey] ✓ 通过代理验证成功, plan: {plan}");
            serde_json::json!({"success": true, "message": "验证成功", "plan": plan})
        }
        ApiKeyVerifyOutcome::Expired => {
            serde_json::json!({"success": false, "message": "API Key 已失效"})
        }
        ApiKeyVerifyOutcome::Invalid => {
            serde_json::json!({"success": false, "message": "API Key 无效"})
        }
        ApiKeyVerifyOutcome::NetworkError(msg) => {
            eprintln!("[windsurf:verify-apikey] 代理请求也失败: {msg}");
            if msg.contains("ECONNREFUSED") || msg.contains("connection refused") {
                serde_json::json!({
                    "success": false,
                    "message": "网络连接失败（代理未运行或网络不通），请检查网络或开启代理",
                    "isNetworkError": true
                })
            } else {
                serde_json::json!({
                    "success": false,
                    "message": format!("验证失败: {msg}"),
                    "isNetworkError": true
                })
            }
        }
    }
}

/// API Key 验证结果。
enum ApiKeyVerifyOutcome {
    Success { plan: String },
    Expired,
    Invalid,
    NetworkError(String),
}

/// 直连验证 API Key（无代理）。
fn try_verify_apikey_request(body: &Value, _key: &str, timeout: Option<Duration>) -> ApiKeyVerifyOutcome {
    let mut builder = reqwest::blocking::Client::builder();
    if let Some(t) = timeout {
        builder = builder.timeout(t);
    } else {
        builder = builder.timeout(Duration::from_secs(30));
    }
    // 禁用代理，直连
    builder = builder.no_proxy();

    let client = match builder.build() {
        Ok(c) => c,
        Err(e) => return ApiKeyVerifyOutcome::NetworkError(format!("创建 HTTP 客户端失败: {e}")),
    };

    let resp = client
        .post(WINDSURF_SELF_SERVE_URL)
        .header("Content-Type", "application/json")
        .header("Connect-Protocol-Version", "1")
        .header("Authorization", format!("Bearer {}", _key))
        .body(body.to_string())
        .send();

    match resp {
        Ok(r) => parse_apikey_response(r),
        Err(e) => {
            let msg = e.to_string();
            if msg.contains("timeout") || msg.contains("aborted") {
                ApiKeyVerifyOutcome::NetworkError("网络请求超时".into())
            } else {
                ApiKeyVerifyOutcome::NetworkError(msg)
            }
        }
    }
}

/// 通过系统代理验证 API Key。
fn try_verify_apikey_request_via_proxy(body: &Value, key: &str) -> ApiKeyVerifyOutcome {
    let client = match reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(30))
        .build()
    {
        Ok(c) => c,
        Err(e) => return ApiKeyVerifyOutcome::NetworkError(format!("创建 HTTP 客户端失败: {e}")),
    };

    let resp = client
        .post(WINDSURF_SELF_SERVE_URL)
        .header("Content-Type", "application/json")
        .header("Connect-Protocol-Version", "1")
        .header("Authorization", format!("Bearer {key}"))
        .body(body.to_string())
        .send();

    match resp {
        Ok(r) => parse_apikey_response(r),
        Err(e) => ApiKeyVerifyOutcome::NetworkError(e.to_string()),
    }
}

/// 解析 API Key 验证 HTTP 响应。
fn parse_apikey_response(resp: reqwest::blocking::Response) -> ApiKeyVerifyOutcome {
    let status = resp.status();
    if status == 401 || status == 403 {
        return ApiKeyVerifyOutcome::Expired;
    }
    if !status.is_success() {
        return ApiKeyVerifyOutcome::Invalid;
    }
    match resp.text() {
        Ok(text) => {
            if let Ok(json) = serde_json::from_str::<Value>(&text) {
                let user_status = json.get("userStatus").cloned().unwrap_or(Value::Null);
                let plan_info = json.get("planInfo")
                    .or(user_status.get("planInfo"))
                    .cloned()
                    .unwrap_or(Value::Null);
                let plan = plan_info
                    .get("planName")
                    .and_then(|v| v.as_str())
                    .unwrap_or("Free")
                    .to_string();
                ApiKeyVerifyOutcome::Success { plan }
            } else {
                ApiKeyVerifyOutcome::Invalid
            }
        }
        Err(_) => ApiKeyVerifyOutcome::NetworkError("读取响应失败".into()),
    }
}

/// 中止验证（`windsurf:abort-verify`）。
pub fn abort_verify() -> Value {
    ABORT_VERIFY.store(true, Ordering::SeqCst);
    eprintln!("[windsurf:abort-verify] 收到取消信号");
    serde_json::json!({"success": true, "message": "验证已中止"})
}

// ──────────────────────────── 批量验证（移植自原版 `windsurf:accounts:batch-verify`） ────────────────────────────

/// 批量验证 Windsurf 账号（返回 JSON Value）。
/// 移植自原版：含 auth1 PostAuth 刷新 + 重试(2次) + 错误分类。
pub fn batch_verify_json(accounts: Vec<Value>) -> Value {
    use serde_json::json;

    if accounts.is_empty() {
        return json!({"success": false, "message": "没有账号需要验证", "results": []});
    }

    ABORT_VERIFY.store(false, Ordering::SeqCst);
    eprintln!("[windsurf:batch-verify] 开始验证 {} 个账号", accounts.len());

    let mut results: Vec<Value> = Vec::new();
    let batch_size = 50;

    for chunk in accounts.chunks(batch_size) {
        if ABORT_VERIFY.load(Ordering::SeqCst) {
            eprintln!("[windsurf:batch-verify] 已取消，已完成 {}/{}", results.len(), accounts.len());
            break;
        }

        for item in chunk {
            let email = item.get("email").and_then(|v| v.as_str()).unwrap_or("").to_string();
            let account_id = item.get("account_id").and_then(|v| v.as_str()).unwrap_or("").to_string();
            let api_key_raw = item.get("apiKey").and_then(|v| v.as_str()).unwrap_or("");
            let auth_one_token = item.get("authOneToken").and_then(|v| v.as_str()).unwrap_or("").to_string();
            let password = item.get("password").and_then(|v| v.as_str()).unwrap_or("").to_string();

            let mut session_token = if !api_key_raw.is_empty() && api_key_raw.len() > 20 {
                Some(api_key_raw.trim().to_string())
            } else {
                None
            };

            // 如果没有有效 apiKey 但有 authOneToken，尝试 PostAuth 刷新
            if session_token.is_none() && !auth_one_token.is_empty() {
                match post_auth_refresh(&auth_one_token) {
                    Ok(new_token) => {
                        eprintln!("[windsurf:batch-verify] Devin {email}: PostAuth 换 session_token");
                        session_token = Some(new_token);
                    }
                    Err(e) => {
                        eprintln!("[windsurf:batch-verify] Devin {email}: auth1 刷新失败: {e}");
                        results.push(json!({
                            "email": email, "account_id": account_id,
                            "valid": false, "error": format!("Devin auth1 刷新失败: {e}"),
                            "failReason": "api_error",
                            "failMessage": "auth1 刷新失败",
                            "retryable": false,
                        }));
                        continue;
                    }
                }
            }

            // 重试最多 3 次（原版 x <= 2）
            let mut last_error = String::new();
            let mut verified = false;
            for attempt in 0..=2 {
                if ABORT_VERIFY.load(Ordering::SeqCst) { break; }
                if attempt > 0 {
                    eprintln!("[windsurf:batch-verify] 重试 {attempt}/2: {email}");
                    std::thread::sleep(Duration::from_secs(3));
                }

                let token = match &session_token {
                    Some(t) => t.clone(),
                    None => { last_error = "API Key 为空".into(); break; }
                };

                match call_get_user_credits(&email, &password, &token) {
                    Ok(credits) => {
                        let plan = credits.get("plan").and_then(|v| v.as_str()).unwrap_or("").to_string();
                        if !plan.is_empty() {
                            let account_type = classify_plan(&plan);
                            results.push(json!({
                                "email": email, "account_id": account_id,
                                "valid": true, "plan": plan,
                                "accountType": account_type,
                                "remainingCredits": credits.get("promptCredits").and_then(|v| v.as_i64()).unwrap_or(0),
                                "totalCredits": credits.get("totalPromptCredits").and_then(|v| v.as_i64()).unwrap_or(0),
                                "planExpiry": credits.get("planEnd").cloned().unwrap_or(Value::Null),
                                "dailyQuotaPct": credits.get("dailyQuotaPct").cloned().unwrap_or(Value::Null),
                                "weeklyQuotaPct": credits.get("weeklyQuotaPct").cloned().unwrap_or(Value::Null),
                                "retryable": false,
                            }));
                            verified = true;
                            break;
                        } else {
                            last_error = "无法获取额度信息".into();
                        }
                    }
                    Err(e) => {
                        let classification = classify_verify_error(&e);
                        if classification.1 && attempt < 2 {
                            eprintln!("[windsurf:batch-verify] ⚠ {email} -> {}，将重试...", classification.0);
                            last_error = classification.0.clone();
                            continue;
                        }
                        results.push(json!({
                            "email": email, "account_id": account_id,
                            "valid": false, "error": classification.0,
                            "failReason": classification.2,
                            "failMessage": classification.0,
                            "retryable": classification.1,
                        }));
                        verified = true;
                        break;
                    }
                }
            }
            if !verified {
                results.push(json!({
                    "email": email, "account_id": account_id,
                    "valid": false, "error": last_error,
                    "failReason": "unknown", "failMessage": last_error,
                    "retryable": false,
                }));
            }
        }
        std::thread::sleep(Duration::from_millis(100));
    }

    let valid_count = results.iter().filter(|r| r.get("valid").and_then(|v| v.as_bool()).unwrap_or(false)).count();
    eprintln!("[windsurf:batch-verify] 验证完成: 有效 {}/{}", valid_count, accounts.len());

    json!({
        "success": true,
        "message": format!("验证完成: 有效 {}/{}", valid_count, accounts.len()),
        "results": results,
    })
}

/// 批量验证 Windsurf 账号（返回 BatchVerifyResult 兼容结构）。
pub fn batch_verify(accounts: Vec<Value>) -> BatchVerifyResult {
    let json_result = batch_verify_json(accounts);
    let success = json_result.get("success").and_then(|v| v.as_bool()).unwrap_or(false);
    let message = json_result.get("message").and_then(|v| v.as_str()).map(String::from);
    let results_json = json_result.get("results").and_then(|v| v.as_array()).cloned().unwrap_or_default();
    let results: Vec<BatchVerifyItem> = results_json.iter().map(|r| {
        BatchVerifyItem {
            email: r.get("email").and_then(|v| v.as_str()).unwrap_or("").to_string(),
            valid: r.get("valid").and_then(|v| v.as_bool()).unwrap_or(false),
            account_type: r.get("accountType").and_then(|v| v.as_str()).map(String::from),
            message: r.get("failMessage").or(r.get("error")).and_then(|v| v.as_str()).map(String::from),
        }
    }).collect();
    BatchVerifyResult { success, results, message }
}

/// 调用 Windsurf GetUserStatus API 获取额度信息。
/// 移植自原版 `switcher.getUserCredits()`。
fn call_get_user_credits(email: &str, _password: &str, session_token: &str) -> Result<Value, String> {
    let client = reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(20))
        .build()
        .map_err(|e| format!("创建 HTTP 客户端失败: {e}"))?;

    let resp = client
        .post(WINDSURF_SELF_SERVE_URL)
        .header("Content-Type", "application/json")
        .header("Connect-Protocol-Version", "1")
        .header("Authorization", format!("Bearer {session_token}"))
        .body(serde_json::json!({
            "metadata": {
                "ide_name": "WINDSURF",
                "ide_version": "1.0.0",
                "extension_version": "1.0.0",
                "api_key": session_token,
            }
        }).to_string())
        .send()
        .map_err(|e| {
            let msg = e.to_string();
            if msg.contains("timeout") || msg.contains("aborted") {
                "请求超时".to_string()
            } else if msg.contains("ECONNREFUSED") || msg.contains("ENOTFOUND") || msg.contains("network") {
                "网络连接失败".to_string()
            } else {
                msg
            }
        })?;

    let status = resp.status();
    if status == 401 || status == 403 {
        return Err(format!("API 认证失败: HTTP {status}"));
    }
    if !status.is_success() {
        return Err(format!("HTTP {status}"));
    }

    let text = resp.text().map_err(|e| format!("读取响应失败: {e}"))?;
    let json: Value = serde_json::from_str(&text).map_err(|e| format!("解析响应失败: {e}"))?;

    let user_status = json.get("userStatus").cloned().unwrap_or(Value::Null);
    let plan_info = json.get("planInfo")
        .or(user_status.get("planInfo"))
        .cloned()
        .unwrap_or(Value::Null);

    let plan = plan_info.get("planName").and_then(|v| v.as_str()).unwrap_or("");
    if plan.is_empty() {
        return Err("响应中无 plan 信息".into());
    }

    Ok(serde_json::json!({
        "plan": plan,
        "promptCredits": json.get("promptCredits").or(user_status.get("promptCredits")).and_then(|v| v.as_i64()).unwrap_or(0),
        "totalPromptCredits": json.get("totalPromptCredits").or(user_status.get("totalPromptCredits")).and_then(|v| v.as_i64()).unwrap_or(0),
        "usedPromptCredits": json.get("usedPromptCredits").or(user_status.get("usedPromptCredits")).and_then(|v| v.as_i64()).unwrap_or(0),
        "planEnd": json.get("planEnd").or(user_status.get("planEnd")).cloned().unwrap_or(Value::Null),
        "dailyQuotaPct": json.get("dailyQuotaPct").cloned().unwrap_or(Value::Null),
        "weeklyQuotaPct": json.get("weeklyQuotaPct").cloned().unwrap_or(Value::Null),
        "dailyResetAt": json.get("dailyResetAt").cloned().unwrap_or(Value::Null),
        "weeklyResetAt": json.get("weeklyResetAt").cloned().unwrap_or(Value::Null),
        "apiKey": json.get("apiKey").or(user_status.get("apiKey")).and_then(|v| v.as_str()).map(String::from),
    }))
}

/// 尝试用 auth1 token 刷新 session token（移植自原版 `windsurfPostAuth(authOneToken)`）。
pub fn post_auth_refresh(auth_one_token: &str) -> Result<String, String> {
    // 调用已有的 windsurf_oauth 模块中的 PostAuth 逻辑
    // 这里用 blocking 方式调用 async 函数
    let rt = tokio::runtime::Runtime::new().map_err(|e| format!("创建 runtime 失败: {e}"))?;
    rt.block_on(async {
        // 调用 exchange_auth1_for_session（但它是 private 的）
        // 改为直接调用 WindsurfPostAuth API
        let client = reqwest::Client::new();
        let url = format!(
            "{}{}",
            "https://server.self-serve.windsurf.com",
            "/exa.seat_management_pb.SeatManagementService/WindsurfPostAuth"
        );
        let body = serde_json::json!({
            "auth1Token": auth_one_token,
            "orgId": ""
        });
        let resp = client
            .post(&url)
            .header("Content-Type", "application/json")
            .header("Accept", "application/json")
            .header("Connect-Protocol-Version", "1")
            .json(&body)
            .send()
            .await
            .map_err(|e| format!("WindsurfPostAuth 请求失败: {e}"))?;

        let status = resp.status();
        if !status.is_success() {
            let text = resp.text().await.unwrap_or_default();
            return Err(format!("WindsurfPostAuth 失败: HTTP {status} ({})", &text[..text.len().min(100)]));
        }

        let json: Value = resp.json().await.map_err(|e| format!("解析响应失败: {e}"))?;
        let session_token = json.get("sessionToken")
            .or(json.get("session_token"))
            .and_then(|v| v.as_str())
            .ok_or("WindsurfPostAuth 未返回 sessionToken")?
            .to_string();
        Ok(session_token)
    })
}

/// 分类 plan 名称为账号类型（移植自原版 batch-verify 中的 plan 分类逻辑）。
fn classify_plan(plan: &str) -> &str {
    let lower = plan.to_lowercase();
    if lower.contains("enterprise") {
        "ENTERPRISE"
    } else if lower.contains("team") {
        "TEAM"
    } else if lower.contains("pro") || lower.contains("trial") {
        "PRO"
    } else {
        "FREE"
    }
}

/// 错误分类（移植自原版 batch-verify 的 `classifyError()` 函数）。
/// 返回 (failMessage, retryable, failReason)。
fn classify_verify_error(err: &str) -> (String, bool, String) {
    let lower = err.to_lowercase();
    if lower.contains("timeout") || lower.contains("timed out") {
        ("请求超时".into(), true, "network_timeout".into())
    } else if lower.contains("network") || lower.contains("econnrefused")
        || lower.contains("enotfound") || lower.contains("econnreset")
        || lower.contains("socket") || lower.contains("dns")
    {
        ("网络连接失败".into(), true, "network_error".into())
    } else if lower.contains("invalid_password") || lower.contains("wrong_password")
        || lower.contains("invalid-login-credentials") || lower.contains("invalid password")
    {
        ("密码错误".into(), false, "password_wrong".into())
    } else if lower.contains("banned") || lower.contains("disabled") || lower.contains("suspended") {
        ("账号已被封禁".into(), false, "account_banned".into())
    } else if lower.contains("401") || lower.contains("403") || lower.contains("unauthorized") {
        ("API 认证失败".into(), false, "api_error".into())
    } else {
        (format!("{err}"), false, "unknown".into())
    }
}
