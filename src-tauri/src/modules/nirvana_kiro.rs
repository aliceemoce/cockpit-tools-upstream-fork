//! 无忧小助手 — Kiro IDE 模块。
//!
//! 移植自无忧小助手 v2.8.4 的 Kiro 相关 IPC handler（19 个通道）。
//! Kiro 使用 AWS SSO 认证体系（AWSSSoCacheManager）。

use std::fs;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::Value;
use sha1::Digest as Sha1Digest;

use super::nirvana_common::*;

// ──────────────────────────── OIDC 常量 ────────────────────────────

const OIDC_REGISTER_ENDPOINT: &str = "https://oidc.us-east-1.amazonaws.com/client/register";
const OIDC_TOKEN_ENDPOINT: &str = "https://oidc.us-east-1.amazonaws.com/token";
const OIDC_AUTHORIZE_ENDPOINT: &str = "https://oidc.us-east-1.amazonaws.com/authorize";
const OIDC_ISSUER_URL: &str = "https://view.awsapps.com/start";
const OIDC_CLIENT_NAME: &str = "Kiro IDE";
const OIDC_SCOPES: &[&str] = &[
    "codewhisperer:completions",
    "codewhisperer:analysis",
    "codewhisperer:conversations",
    "codewhisperer:transformations",
    "codewhisperer:taskassist",
];

/// 硬编码的 profileArn（原版 Kiro IDE 内置扩展映射表）。
const PROFILE_ARN_BUILDER_ID: &str =
    "arn:aws:codewhisperer:us-east-1:638616132270:profile/AAAACCCCXXXX";
const _PROFILE_ARN_ANY2API: &str =
    "arn:aws:codewhisperer:us-east-1:699475941385:profile/EHGA3GRVQMUK";

// ──────────────────────────── 注册流程全局状态 ────────────────────────────

struct KiroRegistration {
    status: String,
    email: String,
    callback_port: u16,
    client_id: String,
    client_secret: String,
    #[allow(dead_code)]
    client_id_issued_at: Option<u64>,
    #[allow(dead_code)]
    client_secret_expires_at: Option<u64>,
    #[allow(dead_code)]
    code_verifier: String,
    code_challenge: String,
    #[allow(dead_code)]
    authorization_code: Option<String>,
    should_stop: bool,
    browser_pid: Option<u32>,
    /// 回调服务器收到的授权码（与回调线程共享）。
    shared_code: Arc<Mutex<Option<String>>>,
}

static KIRO_REGISTRATION: Mutex<Option<KiroRegistration>> = Mutex::new(None);

// ──────────────────────────── Kiro 配置路径 ────────────────────────────

/// Kiro 配置目录。
fn kiro_config_path() -> PathBuf {
    if cfg!(target_os = "macos") {
        dirs::home_dir()
            .unwrap_or_default()
            .join("Library/Application Support/Kiro")
    } else if cfg!(target_os = "windows") {
        PathBuf::from(
            std::env::var("APPDATA").unwrap_or_else(|_| {
                dirs::home_dir()
                    .unwrap_or_default()
                    .join("AppData/Roaming")
                    .to_string_lossy()
                    .to_string()
            }),
        )
        .join("Kiro")
    } else {
        dirs::home_dir()
            .unwrap_or_default()
            .join(".config/Kiro")
    }
}

/// Kiro AWS SSO 缓存目录（`~/.aws/sso/cache`）。
fn kiro_sso_cache_path() -> PathBuf {
    if cfg!(target_os = "windows") {
        PathBuf::from(
            std::env::var("USERPROFILE").unwrap_or_else(|_| {
                dirs::home_dir()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .to_string()
            }),
        )
        .join(".aws/sso/cache")
    } else {
        dirs::home_dir()
            .unwrap_or_default()
            .join(".aws/sso/cache")
    }
}

// ──────────────────────────── HTTP 工具 ────────────────────────────

/// 构建 AWS OIDC 请求头（移植自原版 `xa()`）。
fn aws_oidc_headers() -> Vec<(String, String)> {
    vec![
        ("Content-Type".into(), "application/json".into()),
        ("Connection".into(), "keep-alive".into()),
        (
            "X-Amz-User-Agent".into(),
            "aws-sdk-js/3.738.0 ua/2.1 os/other lang/js md/browser#unknown_unknown api/sso-oidc#3.738.0 m/E KiroIDE".into(),
        ),
        ("Accept".into(), "*/*".into()),
        ("Amz-Sdk-Request".into(), "attempt=1; max=3".into()),
    ]
}

/// 根据 source 解析 profileArn（移植自原版 `ry()`）。
#[allow(dead_code)]
fn resolve_profile_arn(source: Option<&str>) -> &str {
    match source.map(|s| s.to_lowercase()) {
        Some(ref s) if s == "github" || s == "google" => _PROFILE_ARN_ANY2API,
        _ => PROFILE_ARN_BUILDER_ID,
    }
}

/// 格式化过期时间（移植自原版 `Os()`）。
fn format_expires_at(expires_at: Option<&str>) -> String {
    if let Some(s) = expires_at {
        if !s.is_empty() {
            return s.to_string();
        }
    }
    let future = std::time::SystemTime::now() + Duration::from_secs(3600);
    let dt: chrono::DateTime<chrono::Utc> = future.into();
    dt.format("%Y-%m-%dT%H:%M:%S+00:00").to_string()
}

/// 格式化 client 过期时间（移植自原版 `ay()`）。
fn format_client_expires_at(
    client_expires_at: Option<u64>,
    client_secret_expires_at: Option<u64>,
) -> String {
    if let Some(ts) = client_expires_at {
        return format_expires_at(Some(&ts.to_string()));
    }
    if let Some(ts) = client_secret_expires_at {
        let dt: chrono::DateTime<chrono::Utc> =
            chrono::DateTime::from_timestamp(ts as i64, 0).unwrap_or_default();
        return dt.format("%Y-%m-%dT%H:%M:%S+00:00").to_string();
    }
    let future = std::time::SystemTime::now() + Duration::from_secs(90 * 24 * 60 * 60);
    let dt: chrono::DateTime<chrono::Utc> = future.into();
    dt.format("%Y-%m-%dT%H:%M:%S+00:00").to_string()
}

/// 计算 clientIdHash（SHA1 of JSON `{startUrl: "https://view.awsapps.com/start"}`）。
fn compute_client_id_hash() -> String {
    let json = r#"{"startUrl":"https://view.awsapps.com/start"}"#;
    let mut hasher = sha1::Sha1::new();
    hasher.update(json.as_bytes());
    format!("{:x}", hasher.finalize())
}

/// 生成 PKCE 参数。
fn generate_pkce() -> (String, String) {
    use base64::Engine;
    let engine = base64::engine::general_purpose::URL_SAFE_NO_PAD;
    let verifier_bytes: Vec<u8> = (0..32).map(|_| rand::random::<u8>()).collect();
    let code_verifier = engine.encode(&verifier_bytes);
    let mut hasher = sha2::Sha256::new();
    hasher.update(code_verifier.as_bytes());
    let code_challenge = engine.encode(hasher.finalize());
    (code_verifier, code_challenge)
}

// ──────────────────────────── 公共包装函数（供 nirvana_kiro_advanced 调用） ────────────────────────────

/// 公共包装：Kiro 配置目录。
pub fn kiro_config_path_pub() -> PathBuf {
    kiro_config_path()
}

/// 公共包装：Kiro AWS SSO 缓存目录。
pub fn kiro_sso_cache_path_pub() -> PathBuf {
    kiro_sso_cache_path()
}

/// 公共包装：clientIdHash。
pub fn compute_client_id_hash_pub() -> String {
    compute_client_id_hash()
}

/// 公共包装：格式化过期时间。
pub fn format_expires_at_pub(expires_at: Option<&str>) -> String {
    format_expires_at(expires_at)
}

/// 公共包装：格式化 client 过期时间。
pub fn format_client_expires_at_pub(
    client_expires_at: Option<u64>,
    client_secret_expires_at: Option<u64>,
) -> String {
    format_client_expires_at(client_expires_at, client_secret_expires_at)
}

// ──────────────────────────── 安装检测 ────────────────────────────

/// 检测 Kiro 安装路径。
pub fn detect_install_path() -> InstallPathResult {
    super::nirvana_common::detect_install_path(NirvanaIde::Kiro)
}

/// 检查 Kiro 安装状态。
pub fn check_installation() -> Value {
    let config_path = kiro_config_path();
    let installed = config_path.exists();
    serde_json::json!({
        "success": true,
        "data": {
            "installed": installed,
            "configPath": config_path.to_string_lossy(),
            "ssoCacheExists": kiro_sso_cache_path().exists(),
        }
    })
}

// ──────────────────────────── 账号管理 ────────────────────────────

/// 从 `kiro-auth-token.json` 读取完整账号信息（移植自原版 `AWSSSoCacheManager.readCachedAccount()`）。
fn read_cached_account() -> Option<Value> {
    let cache_dir = kiro_sso_cache_path();
    let token_file = cache_dir.join("kiro-auth-token.json");
    if !token_file.exists() {
        return None;
    }
    let content = fs::read_to_string(&token_file).ok()?;
    let token_json: Value = serde_json::from_str(&content).ok()?;

    // 从 {clientIdHash}.json 读取 clientId/clientSecret
    let client_id_hash = token_json
        .get("clientIdHash")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    let (client_id, client_secret, client_expires_at) = if !client_id_hash.is_empty() {
        let hash_file = cache_dir.join(format!("{client_id_hash}.json"));
        if hash_file.exists() {
            if let Ok(hash_content) = fs::read_to_string(&hash_file) {
                if let Ok(hash_json) = serde_json::from_str::<Value>(&hash_content) {
                    (
                        hash_json.get("clientId").cloned().unwrap_or(Value::Null),
                        hash_json.get("clientSecret").cloned().unwrap_or(Value::Null),
                        hash_json.get("expiresAt").cloned().unwrap_or(Value::Null),
                    )
                } else {
                    (Value::Null, Value::Null, Value::Null)
                }
            } else {
                (Value::Null, Value::Null, Value::Null)
            }
        } else {
            (Value::Null, Value::Null, Value::Null)
        }
    } else {
        (Value::Null, Value::Null, Value::Null)
    };

    Some(serde_json::json!({
        "email": token_json.get("_email").or(token_json.get("email")).cloned().unwrap_or(Value::Null),
        "ssoToken": token_json.get("accessToken").cloned().unwrap_or(Value::Null),
        "refreshToken": token_json.get("refreshToken").cloned().unwrap_or(Value::Null),
        "clientId": client_id,
        "clientSecret": client_secret,
        "clientIdHash": token_json.get("clientIdHash").cloned().unwrap_or(Value::Null),
        "region": token_json.get("region").cloned().unwrap_or(serde_json::json!("us-east-1")),
        "accountType": "FREE",
        "expiresAt": token_json.get("expiresAt").cloned().unwrap_or(Value::Null),
        "clientExpiresAt": client_expires_at,
    }))
}

/// 获取本地 Kiro 账号。
pub fn get_local_account() -> NirvanaLocalAccount {
    match read_cached_account() {
        Some(cached) => {
            let email = cached
                .get("email")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let token = cached
                .get("ssoToken")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let token_preview = if token.len() > 20 {
                Some(format!("{}...", &token[..20]))
            } else {
                Some(token)
            };
            NirvanaLocalAccount {
                success: true,
                email: if email.is_empty() {
                    None
                } else {
                    Some(email)
                },
                account_type: Some("FREE".into()),
                token_preview,
                message: None,
            }
        }
        None => NirvanaLocalAccount {
            success: false,
            email: None,
            account_type: None,
            token_preview: None,
            message: Some("未检测到本地登录账号".into()),
        },
    }
}

/// 获取缓存的 Kiro 账号。
pub fn get_cached_account() -> Value {
    match read_cached_account() {
        Some(cached) => serde_json::json!({"success": true, "data": cached}),
        None => serde_json::json!({"success": false, "message": "未找到缓存账号"}),
    }
}

/// 使用 token 切换 Kiro 账号（移植自原版 `AWSSSoCacheManager.updateSSOToken()`）。
/// 写入两个文件：`kiro-auth-token.json` + `{clientIdHash}.json`，原子写入。
pub fn switch_with_token(
    email: String,
    sso_token: String,
    region: Option<String>,
    account_type: Option<String>,
) -> Value {
    let email = email.trim().to_string();
    let sso_token = sso_token.trim().to_string();
    if email.is_empty() || sso_token.is_empty() {
        return serde_json::json!({"success": false, "message": "邮箱或 Token 不能为空"});
    }
    let region = region.unwrap_or_else(|| "us-east-1".into());
    let _account_type = account_type.unwrap_or_else(|| "FREE".into());

    let cache_dir = kiro_sso_cache_path();
    if let Err(e) = fs::create_dir_all(&cache_dir) {
        return serde_json::json!({"success": false, "message": format!("创建缓存目录失败: {e}")});
    }

    let client_id_hash = compute_client_id_hash();
    let mut files_written = 0u32;

    // 文件 1: kiro-auth-token.json（原子写入 via .tmp rename）
    let auth_token_file = cache_dir.join("kiro-auth-token.json");
    let auth_token_tmp = cache_dir.join("kiro-auth-token.json.tmp");
    let auth_token_data = serde_json::json!({
        "accessToken": sso_token,
        "refreshToken": sso_token,
        "expiresAt": format_expires_at(None),
        "authMethod": "IdC",
        "provider": "BuilderId",
        "clientIdHash": client_id_hash,
        "region": region,
        "_email": email,
    });
    if let Err(e) = fs::write(&auth_token_tmp, serde_json::to_string_pretty(&auth_token_data).unwrap())
        .and_then(|_| fs::rename(&auth_token_tmp, &auth_token_file))
    {
        eprintln!("[AWSSSoCacheManager] 写入 kiro-auth-token.json 失败: {e}");
    } else {
        files_written += 1;
    }

    // 文件 2: {clientIdHash}.json（原子写入）
    let hash_file = cache_dir.join(format!("{client_id_hash}.json"));
    let hash_tmp = cache_dir.join(format!("{client_id_hash}.json.tmp"));
    let hash_data = serde_json::json!({
        "clientId": "",
        "clientSecret": "",
        "expiresAt": format_client_expires_at(None, None),
    });
    if let Err(e) = fs::write(&hash_tmp, serde_json::to_string_pretty(&hash_data).unwrap())
        .and_then(|_| fs::rename(&hash_tmp, &hash_file))
    {
        eprintln!("[AWSSSoCacheManager] 写入 {{clientIdHash}}.json 失败: {e}");
    } else {
        files_written += 1;
    }

    // 清理旧时间戳备份文件
    if let Ok(entries) = fs::read_dir(&cache_dir) {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            if name.starts_with("kiro-auth-token-")
                && name.ends_with(".json")
                && name != "kiro-auth-token.json"
            {
                let _ = fs::remove_file(entry.path());
            }
        }
    }

    // 清理旧的 kiro-credentials.json
    let credentials_file = cache_dir.join("kiro-credentials.json");
    if credentials_file.exists() {
        let _ = fs::remove_file(&credentials_file);
    }

    if files_written > 0 {
        let _ = append_switch_log(SwitchLogEntry {
            timestamp: now_timestamp(),
            ide: "kiro".into(),
            from_email: None,
            to_email: email.clone(),
            success: true,
            message: Some(format!("切换到 {email}，写入 {files_written} 个文件")),
        });
        serde_json::json!({
            "success": true,
            "message": format!("已切换到 {email}"),
            "email": email,
        })
    } else {
        serde_json::json!({"success": false, "message": "写入缓存文件全部失败"})
    }
}

/// 批量验证 Kiro 账号。
/// 移植自原版（行 26532-26697）：
///   1. 调用 `fetchUsageLimits()` → `GET https://q.us-east-1.amazonaws.com/getUsageLimits`
///   2. 若 accessToken 过期，自动用 refreshToken/clientId/clientSecret 刷新后重试
///   3. 网络错误最多重试 3 次，间隔 5s
///   4. 每批 10 个，批间间隔 1s
pub fn batch_verify(accounts: Vec<Value>) -> BatchVerifyResult {
    if accounts.is_empty() {
        return BatchVerifyResult {
            success: false,
            results: vec![],
            message: Some("没有账号需要验证".into()),
        };
    }
    eprintln!("[kiro:batch-verify] 开始验证 {} 个账号", accounts.len());
    let batch_size = 10;
    let max_retries = 3u32;
    let retry_delay = Duration::from_secs(5);
    let mut all_results: Vec<BatchVerifyItem> = Vec::new();

    for chunk_start in (0..accounts.len()).step_by(batch_size) {
        let chunk_end = (chunk_start + batch_size).min(accounts.len());
        let chunk = &accounts[chunk_start..chunk_end];
        for item in chunk {
            let email = item.get("email").and_then(|v| v.as_str()).unwrap_or("").to_string();
            let access_token = item.get("accessToken").or_else(|| item.get("ssoToken"))
                .or_else(|| item.get("token")).and_then(|v| v.as_str()).unwrap_or("");
            let refresh_token = item.get("refreshToken").and_then(|v| v.as_str()).unwrap_or("");
            let client_id = item.get("clientId").and_then(|v| v.as_str()).unwrap_or("");
            let client_secret = item.get("clientSecret").and_then(|v| v.as_str()).unwrap_or("");

            let mut result: Option<BatchVerifyItem> = None;
            for attempt in 0..=max_retries {
                if attempt > 0 {
                    eprintln!("[kiro:batch-verify] 重试 {}/{}: {email}", attempt, max_retries);
                    std::thread::sleep(retry_delay);
                }
                // 1. 尝试用 accessToken 查额度
                let usage_result = kiro_fetch_usage_limits(access_token, &email);
                if let Some(ref data) = usage_result.data {
                    // 成功拿到额度
                    let plan_str = data.get("plan").and_then(|v| v.as_str()).unwrap_or("").to_string();
                    let plan_lower = plan_str.to_lowercase();
                    let account_type = if plan_lower.contains("power") {
                        "POWER"
                    } else if plan_lower.contains("pro+") || plan_lower.contains("pro plus") {
                        "PRO_PLUS"
                    } else if plan_lower.contains("pro") {
                        "PRO"
                    } else {
                        "FREE"
                    };
                    eprintln!("[kiro:batch-verify] ✓ {email} -> {account_type} | Plan: {:?}", data.get("usageLimit"));
                    result = Some(BatchVerifyItem {
                        email: email.clone(),
                        valid: true,
                        account_type: Some(account_type.into()),
                        message: None,
                    });
                    break;
                }
                // 网络错误 → 重试
                if usage_result.error_type == "network" && attempt < max_retries {
                    eprintln!("[kiro:batch-verify] ⚠ {email} -> 网络错误，将重试...");
                    continue;
                }
                // 2. accessToken 失败，尝试刷新
                if !refresh_token.is_empty() && !client_id.is_empty() && !client_secret.is_empty() {
                    eprintln!("[kiro:batch-verify] {email} accessToken 过期({}: {})，尝试刷新...",
                        usage_result.error_type, usage_result.error);
                    match kiro_refresh_access_token(refresh_token, client_id, client_secret, "us-east-1") {
                        Some(refresh_data) => {
                            let new_token = refresh_data.get("newAccessToken")
                                .and_then(|v| v.as_str()).unwrap_or("").to_string();
                            // 用新 token 再查一次
                            let retry_result = kiro_fetch_usage_limits(&new_token, &email);
                            if let Some(ref data2) = retry_result.data {
                                let plan_str2 = data2.get("plan").and_then(|v| v.as_str()).unwrap_or("").to_string();
                                let plan_lower2 = plan_str2.to_lowercase();
                                let account_type2 = if plan_lower2.contains("power") {
                                    "POWER"
                                } else if plan_lower2.contains("pro+") || plan_lower2.contains("pro plus") {
                                    "PRO_PLUS"
                                } else if plan_lower2.contains("pro") {
                                    "PRO"
                                } else {
                                    "FREE"
                                };
                                eprintln!("[kiro:batch-verify] ✓ {email} -> {account_type2} (token已刷新)");
                                result = Some(BatchVerifyItem {
                                    email: email.clone(),
                                    valid: true,
                                    account_type: Some(account_type2.into()),
                                    message: None,
                                });
                            } else {
                                let msg = format!("刷新成功但新 token 仍失败 ({}: {})",
                                    retry_result.error_type, retry_result.error);
                                eprintln!("[kiro:batch-verify] ✗ {email} -> {msg}");
                                result = Some(BatchVerifyItem {
                                    email: email.clone(),
                                    valid: false,
                                    account_type: None,
                                    message: Some(msg),
                                });
                            }
                        }
                        None => {
                            let msg = "刷新返回空结果".to_string();
                            eprintln!("[kiro:batch-verify] ✗ {email} -> 刷新失败: {msg}");
                            result = Some(BatchVerifyItem {
                                email: email.clone(),
                                valid: false,
                                account_type: None,
                                message: Some(msg),
                            });
                        }
                    }
                } else if usage_result.data.is_none() {
                    let missing = if refresh_token.is_empty() { "refreshToken" }
                        else if client_id.is_empty() { "clientId" }
                        else { "clientSecret" };
                    let msg = format!("缺少{missing}，无法刷新");
                    eprintln!("[kiro:batch-verify] ✗ {email} -> {msg}");
                    result = Some(BatchVerifyItem {
                        email: email.clone(),
                        valid: false,
                        account_type: None,
                        message: Some(msg),
                    });
                }
                break;
            }
            // 如果重试耗尽仍无结果
            if result.is_none() {
                result = Some(BatchVerifyItem {
                    email: email.clone(),
                    valid: false,
                    account_type: None,
                    message: Some("验证失败".into()),
                });
            }
            all_results.push(result.unwrap());
        }
        if chunk_end < accounts.len() {
            std::thread::sleep(Duration::from_secs(1));
        }
    }
    let valid_count = all_results.iter().filter(|r| r.valid).count();
    let free_count = all_results.iter().filter(|r| r.valid && r.account_type.as_deref() == Some("FREE")).count();
    let pro_count = all_results.iter().filter(|r| r.valid && r.account_type.as_deref() == Some("PRO")).count();
    let pro_plus_count = all_results.iter().filter(|r| r.valid && r.account_type.as_deref() == Some("PRO_PLUS")).count();
    let power_count = all_results.iter().filter(|r| r.valid && r.account_type.as_deref() == Some("POWER")).count();
    eprintln!("[kiro:batch-verify] 验证完成: 有效 {}/{}", valid_count, accounts.len());
    BatchVerifyResult {
        success: true,
        results: all_results,
        message: Some(format!(
            "验证完成: 有效 {}/{}，FREE: {free_count}, PRO: {pro_count}, PRO+: {pro_plus_count}, POWER: {power_count}",
            valid_count, accounts.len()
        )),
    }
}

/// 额度查询结果（内部用）。
struct KiroUsageResult {
    data: Option<Value>,
    error: String,
    error_type: String, // "network", "auth", "unknown"
}

/// 移植自原版 `AWSSSoCacheManager.fetchUsageLimits()`（行 24523-24592）。
/// 调用 `GET https://q.{region}.amazonaws.com/getUsageLimits`。
fn kiro_fetch_usage_limits(access_token: &str, _email: &str) -> KiroUsageResult {
    if access_token.is_empty() {
        return KiroUsageResult { data: None, error: "accessToken 为空".into(), error_type: "auth".into() };
    }
    let profile_arn = PROFILE_ARN_BUILDER_ID;
    let query = format!(
        "isEmailRequired=true&origin=AI_EDITOR&profileArn={profile_arn}&resourceType=AGENTIC_REQUEST"
    );
    let url = format!("https://q.us-east-1.amazonaws.com/getUsageLimits?{query}");
    let fingerprint = get_device_fingerprint();
    let machine_id = format!("KiroIDE-unknown-{}", fingerprint.fingerprint.unwrap_or_default());

    let client = match reqwest::blocking::Client::builder().timeout(Duration::from_secs(15)).build() {
        Ok(c) => c,
        Err(e) => return KiroUsageResult { data: None, error: format!("HTTP 客户端失败: {e}"), error_type: "network".into() },
    };
    let resp = client
        .get(&url)
        .header("Authorization", format!("Bearer {access_token}"))
        .header("X-Amz-User-Agent", format!("aws-sdk-js/1.0.0 {machine_id}"))
        .header("User-Agent", format!(
            "aws-sdk-js/1.0.0 ua/2.1 os/win32 lang/js md/nodejs#22.21.1 api/codewhispererruntime#1.0.0 m/N,E {machine_id}"
        ))
        .header("Amz-Sdk-Invocation-Id", uuid::Uuid::new_v4().to_string())
        .header("Amz-Sdk-Request", "attempt=1; max=1")
        .header("Connection", "close")
        .send();

    match resp {
        Ok(r) => {
            let status = r.status();
            if !status.is_success() {
                let body = r.text().unwrap_or_default();
                let body_short = body.trim().chars().take(200).collect::<String>();
                let err_msg = if body_short.is_empty() {
                    format!("HTTP {status}")
                } else {
                    format!("HTTP {status}: {body_short}")
                };
                let err_type = if status == 401 || status == 403 { "auth" }
                    else if status == 429 || status.as_u16() >= 500 { "network" }
                    else { "unknown" };
                return KiroUsageResult { data: None, error: err_msg, error_type: err_type.into() };
            }
            match r.text() {
                Ok(text) => {
                    match serde_json::from_str::<Value>(&text) {
                        Ok(json) => {
                            let breakdown = json.get("usageBreakdownList")
                                .and_then(|v| v.as_array())
                                .and_then(|a| a.first());
                            let subscription = json.get("subscriptionInfo");
                            let free_trial = breakdown.and_then(|b| b.get("freeTrialInfo"));
                            let data = serde_json::json!({
                                "plan": subscription.and_then(|s| s.get("subscriptionTitle")).and_then(|v| v.as_str()),
                                "subscriptionType": subscription.and_then(|s| s.get("type")).and_then(|v| v.as_str()),
                                "usageLimit": breakdown.and_then(|b| b.get("usageLimit")),
                                "usageCount": breakdown.and_then(|b| b.get("currentUsageWithPrecision").or(b.get("currentUsage"))),
                                "remainingCredits": breakdown.and_then(|b| {
                                    let limit = b.get("usageLimit").and_then(|v| v.as_f64());
                                    let used = b.get("currentUsage").and_then(|v| v.as_f64()).unwrap_or(0.0);
                                    limit.map(|l| l - used)
                                }),
                                "freeTrialUsage": free_trial.and_then(|f| f.get("currentUsageWithPrecision").or(f.get("currentUsage"))).and_then(|v| v.as_f64()),
                                "freeTrialLimit": free_trial.and_then(|f| f.get("usageLimit")).and_then(|v| v.as_f64()),
                                "freeTrialExpiry": free_trial.and_then(|f| f.get("freeTrialExpiry")).and_then(|v| v.as_u64()).map(|ts| {
                                    chrono::DateTime::from_timestamp(ts as i64, 0).map(|dt| dt.to_rfc3339()).unwrap_or_default()
                                }),
                                "planExpiry": json.get("nextDateReset").and_then(|v| v.as_u64()).map(|ts| {
                                    chrono::DateTime::from_timestamp(ts as i64, 0).map(|dt| dt.to_rfc3339()).unwrap_or_default()
                                }),
                                "email": json.get("userInfo").and_then(|u| u.get("email")).and_then(|v| v.as_str()),
                            });
                            KiroUsageResult { data: Some(data), error: String::new(), error_type: String::new() }
                        }
                        Err(e) => KiroUsageResult { data: None, error: format!("解析响应失败: {e}"), error_type: "unknown".into() },
                    }
                }
                Err(e) => KiroUsageResult { data: None, error: format!("读取响应失败: {e}"), error_type: "network".into() },
            }
        }
        Err(e) => {
            let msg = e.to_string();
            let err_type = if msg.contains("timeout") || msg.contains("timed out") { "network" }
                else if msg.contains("network") || msg.contains("econnrefused") || msg.contains("enotfound") { "network" }
                else { "unknown" };
            KiroUsageResult { data: None, error: msg, error_type: err_type.into() }
        }
    }
}

/// 移植自原版 `AWSSSoCacheManager.refreshAccessTokenOnly()`（行 24411-24452）。
/// 调用 `POST https://oidc.{region}.amazonaws.com/token` 刷新 accessToken。
fn kiro_refresh_access_token(
    refresh_token: &str, client_id: &str, client_secret: &str, region: &str,
) -> Option<Value> {
    if refresh_token.is_empty() || client_id.is_empty() || client_secret.is_empty() {
        return None;
    }
    let url = format!("https://oidc.{region}.amazonaws.com/token");
    let body = serde_json::json!({
        "clientId": client_id,
        "clientSecret": client_secret,
        "refreshToken": refresh_token,
        "grantType": "refresh_token"
    });
    let client = reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(30))
        .build().ok()?;
    let mut req = client.post(&url);
    for (k, v) in aws_oidc_headers() {
        req = req.header(k.as_str(), v.as_str());
    }
    req = req.body(body.to_string());
    let resp = req.send().ok()?;
    let status = resp.status();
    if !status.is_success() {
        let text = resp.text().unwrap_or_default();
        eprintln!("[kiro:refresh] 刷新失败: HTTP {status}: {}", &text[..text.len().min(100)]);
        return None;
    }
    let json: Value = resp.json().ok()?;
    if json.get("accessToken").and_then(|v| v.as_str()).is_some() {
        Some(serde_json::json!({
            "newAccessToken": json.get("accessToken"),
            "newRefreshToken": json.get("refreshToken"),
            "expiresIn": json.get("expiresIn"),
        }))
    } else {
        None
    }
}

// ──────────────────────────── Token 操作 ────────────────────────────

/// 提取 Kiro Token。
pub fn extract_token() -> Value {
    match read_cached_account() {
        Some(cached) => {
            let token = cached
                .get("ssoToken")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            if token.is_empty() {
                serde_json::json!({"success": false, "error": "未找到 Token"})
            } else {
                serde_json::json!({"success": true, "token": token})
            }
        }
        None => serde_json::json!({"success": false, "error": "未找到缓存账号"}),
    }
}

/// 验证 Kiro Token。
pub fn verify_token(token: Option<String>) -> Value {
    let token = token.unwrap_or_default().trim().to_string();
    if token.is_empty() {
        return serde_json::json!({"valid": false, "error": "Token 不能为空"});
    }
    let valid = token.len() > 20;
    serde_json::json!({
        "valid": valid,
        "message": if valid { "Token 格式有效" } else { "Token 格式无效" },
    })
}

/// 刷新 Token（移植自原版 `AWSSSoCacheManager.refreshAccessToken()`）。
/// 调用 AWS OIDC API: `POST https://oidc.{region}.amazonaws.com/token`。
pub fn refresh_token(
    refresh_token_val: Option<String>,
    client_id: Option<String>,
    client_secret: Option<String>,
) -> Value {
    // 如果没有传入参数，尝试从缓存读取
    let (rt, cid, csec, region) = if refresh_token_val.is_some()
        && client_id.is_some()
        && client_secret.is_some()
    {
        (
            refresh_token_val.unwrap(),
            client_id.unwrap(),
            client_secret.unwrap(),
            "us-east-1".to_string(),
        )
    } else if let Some(cached) = read_cached_account() {
        let rt = cached
            .get("refreshToken")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let cid = cached
            .get("clientId")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let csec = cached
            .get("clientSecret")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let reg = cached
            .get("region")
            .and_then(|v| v.as_str())
            .unwrap_or("us-east-1")
            .to_string();
        if rt.is_empty() || cid.is_empty() || csec.is_empty() {
            return serde_json::json!({
                "success": false,
                "message": "缺少 refreshToken 或 client 信息，无法刷新",
            });
        }
        (rt, cid, csec, reg)
    } else {
        return serde_json::json!({
            "success": false,
            "message": "未找到缓存账号信息，无法刷新 token",
        });
    };

    let token_url = format!("https://oidc.{region}.amazonaws.com/token");
    let body = serde_json::json!({
        "clientId": cid,
        "clientSecret": csec,
        "refreshToken": rt,
        "grantType": "refresh_token",
    });

    let client = match reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(30))
        .build()
    {
        Ok(c) => c,
        Err(e) => {
            return serde_json::json!({"success": false, "message": format!("创建 HTTP 客户端失败: {e}")});
        }
    };

    let mut req = client.post(&token_url);
    for (k, v) in aws_oidc_headers() {
        req = req.header(k.as_str(), v.as_str());
    }
    req = req.body(body.to_string());

    match req.send() {
        Ok(resp) => {
            let status = resp.status();
            let text = resp.text().unwrap_or_default();
            if !status.is_success() {
                return serde_json::json!({
                    "success": false,
                    "message": format!("Token 刷新失败: HTTP {status}: {}", &text[..text.len().min(100)]),
                });
            }
            match serde_json::from_str::<Value>(&text) {
                Ok(json) => {
                    if let Some(access_token) = json.get("accessToken").and_then(|v| v.as_str()) {
                        let new_refresh = json
                            .get("refreshToken")
                            .and_then(|v| v.as_str())
                            .unwrap_or(&rt)
                            .to_string();
                        let expires_in = json
                            .get("expiresIn")
                            .and_then(|v| v.as_u64())
                            .unwrap_or(3600);

                        // 刷新成功后更新本地缓存
                        let _ = switch_with_token(
                            read_cached_account()
                                .and_then(|c| {
                                    c.get("email")
                                        .and_then(|v| v.as_str())
                                        .map(String::from)
                                })
                                .unwrap_or_default(),
                            access_token.to_string(),
                            Some(region),
                            None,
                        );

                        serde_json::json!({
                            "success": true,
                            "accessToken": access_token,
                            "refreshToken": new_refresh,
                            "expiresIn": expires_in,
                        })
                    } else {
                        serde_json::json!({"success": false, "message": "响应中没有 accessToken"})
                    }
                }
                Err(e) => serde_json::json!({"success": false, "message": format!("解析响应失败: {e}")}),
            }
        }
        Err(e) => serde_json::json!({"success": false, "message": format!("Token 刷新请求失败: {e}")}),
    }
}

/// 获取用量（移植自原版 `AWSSSoCacheManager.fetchUsageLimits()`）。
/// 调用 AWS API: `GET https://q.{region}.amazonaws.com/getUsageLimits`。
pub fn get_usage(
    access_token: Option<String>,
    _refresh_token_val: Option<String>,
    _client_id: Option<String>,
    _client_secret: Option<String>,
    region: Option<String>,
) -> NirvanaUsage {
    let token = access_token.or_else(|| {
        read_cached_account()
            .and_then(|c| c.get("ssoToken").and_then(|v| v.as_str()).map(String::from))
    });

    let token = match token {
        Some(t) if !t.is_empty() => t,
        _ => {
            return NirvanaUsage {
                success: false,
                usage_type: None,
                requests_used: None,
                requests_limit: None,
                reset_date: None,
                message: Some("未找到本地账号或缺少 accessToken".into()),
            };
        }
    };

    let region = region.unwrap_or_else(|| "us-east-1".into());
    let profile_arn = PROFILE_ARN_BUILDER_ID;
    let query = format!(
        "isEmailRequired=true&origin=AI_EDITOR&profileArn={profile_arn}&resourceType=AGENTIC_REQUEST"
    );
    let url = format!("https://q.{region}.amazonaws.com/getUsageLimits?{query}");

    let client = match reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(15))
        .build()
    {
        Ok(c) => c,
        Err(e) => {
            return NirvanaUsage {
                success: false,
                usage_type: None,
                requests_used: None,
                requests_limit: None,
                reset_date: None,
                message: Some(format!("创建 HTTP 客户端失败: {e}")),
            };
        }
    };

    let fingerprint = get_device_fingerprint();
    let machine_id = format!("KiroIDE-unknown-{}", fingerprint.fingerprint.unwrap_or_default());
    let req_result = client
        .get(&url)
        .header("Authorization", format!("Bearer {token}"))
        .header(
            "X-Amz-User-Agent",
            format!("aws-sdk-js/1.0.0 {machine_id}"),
        )
        .header(
            "User-Agent",
            format!(
                "aws-sdk-js/1.0.0 ua/2.1 os/win32 lang/js md/nodejs#22.21.1 api/codewhispererruntime#1.0.0 m/E KiroIDE {machine_id}"
            ),
        )
        .header("Amz-Sdk-Invocation-Id", uuid::Uuid::new_v4().to_string())
        .header("Amz-Sdk-Request", "attempt=1; max=1")
        .send();

    match req_result {
        Ok(resp) => {
            if !resp.status().is_success() {
                return NirvanaUsage {
                    success: false,
                    usage_type: None,
                    requests_used: None,
                    requests_limit: None,
                    reset_date: None,
                    message: Some(format!("额度查询失败: HTTP {}", resp.status())),
                };
            }
            match resp.text() {
                Ok(text) => match serde_json::from_str::<Value>(&text) {
                    Ok(json) => {
                        let breakdown = json
                            .get("usageBreakdownList")
                            .and_then(|v| v.as_array())
                            .and_then(|a| a.first());
                        let subscription = json.get("subscriptionInfo");

                        let usage_count = breakdown
                            .and_then(|b| {
                                b.get("currentUsageWithPrecision")
                                    .or(b.get("currentUsage"))
                            })
                            .and_then(|v| v.as_f64())
                            .map(|v| v as u64);
                        let usage_limit = breakdown
                            .and_then(|b| b.get("usageLimit"))
                            .and_then(|v| v.as_u64());
                        let plan = subscription
                            .and_then(|s| s.get("subscriptionTitle"))
                            .and_then(|v| v.as_str())
                            .map(String::from);
                        let free_trial = breakdown.and_then(|b| b.get("freeTrialInfo"));
                        let free_trial_expiry = free_trial
                            .and_then(|f| f.get("freeTrialExpiry"))
                            .and_then(|v| v.as_u64())
                            .map(|ts| {
                                chrono::DateTime::from_timestamp(ts as i64, 0)
                                    .map(|dt| dt.format("%Y-%m-%d").to_string())
                                    .unwrap_or_default()
                            });

                        NirvanaUsage {
                            success: true,
                            usage_type: plan,
                            requests_used: usage_count,
                            requests_limit: usage_limit,
                            reset_date: free_trial_expiry,
                            message: None,
                        }
                    }
                    Err(e) => NirvanaUsage {
                        success: false,
                        usage_type: None,
                        requests_used: None,
                        requests_limit: None,
                        reset_date: None,
                        message: Some(format!("解析响应失败: {e}")),
                    },
                },
                Err(e) => NirvanaUsage {
                    success: false,
                    usage_type: None,
                    requests_used: None,
                    requests_limit: None,
                    reset_date: None,
                    message: Some(format!("读取响应失败: {e}")),
                },
            }
        }
        Err(e) => NirvanaUsage {
            success: false,
            usage_type: None,
            requests_used: None,
            requests_limit: None,
            reset_date: None,
            message: Some(format!("额度查询请求失败: {e}")),
        },
    }
}

// ──────────────────────────── 注册流程（OIDC） ────────────────────────────

/// OIDC 客户端注册（移植自原版 `registerClient()`）。
fn oidc_register_client() -> Result<Value, String> {
    let body = serde_json::json!({
        "clientName": OIDC_CLIENT_NAME,
        "clientType": "public",
        "grantTypes": ["authorization_code", "refresh_token"],
        "issuerUrl": OIDC_ISSUER_URL,
        "redirectUris": ["http://127.0.0.1/oauth/callback"],
        "scopes": OIDC_SCOPES,
    });

    let client = reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(30))
        .build()
        .map_err(|e| format!("创建 HTTP 客户端失败: {e}"))?;

    let mut req = client.post(OIDC_REGISTER_ENDPOINT);
    for (k, v) in aws_oidc_headers() {
        req = req.header(k.as_str(), v.as_str());
    }
    req = req.body(body.to_string());

    let resp = req.send().map_err(|e| format!("OIDC 注册请求失败: {e}"))?;
    let status = resp.status();
    let text = resp.text().unwrap_or_default();

    if !status.is_success() {
        return Err(format!("注册失败: {status} - {}", &text[..text.len().min(200)]));
    }

    serde_json::from_str::<Value>(&text).map_err(|e| format!("解析注册响应失败: {e}"))
}

/// 启动本地回调服务器（移植自原版 `startCallbackServer()`）。
fn start_callback_server(
    registration: &mut KiroRegistration,
) -> Result<(), String> {
    let listener = TcpListener::bind("127.0.0.1:0")
        .map_err(|e| format!("绑定回调端口失败: {e}"))?;
    let port = listener.local_addr().unwrap().port();
    registration.callback_port = port;

    let shared_code = registration.shared_code.clone();

    std::thread::spawn(move || {
        // 只接受一个连接
        if let Ok((mut stream, _addr)) = listener.accept() {
            let mut buf = [0u8; 4096];
            let n = stream.read(&mut buf).unwrap_or(0);
            let request = String::from_utf8_lossy(&buf[..n]).to_string();

            // 解析 URL 中的 code 参数
            if let Some(code_start) = request.find("code=") {
                let code_str = &request[code_start + 5..];
                let code_end = code_str
                    .find(|c: char| c == '&' || c == ' ' || c == '\r' || c == '\n')
                    .unwrap_or(code_str.len());
                let code = &code_str[..code_end];

                *shared_code.lock().unwrap() = Some(code.to_string());

                let response_body = "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nConnection: close\r\n\r\n<html><body style=\"font-family:system-ui;text-align:center;padding:50px\"><h1 style=\"color:#22c55e\">✅ 授权成功！</h1><p>正在获取 Token，请回到无忧小助手查看结果...</p><p style=\"color:#666;font-size:12px\">可以关闭此标签页</p></body></html>";
                let _ = stream.write_all(response_body.as_bytes());
            } else if request.contains("error=") {
                let response_body = "HTTP/1.1 400 Bad Request\r\nContent-Type: text/html; charset=utf-8\r\nConnection: close\r\n\r\n<html><body style=\"font-family:system-ui;text-align:center;padding:50px\"><h1 style=\"color:#ef4444\">授权失败</h1><p>请关闭此页面重试</p></body></html>";
                let _ = stream.write_all(response_body.as_bytes());
            } else {
                let response_body = "HTTP/1.1 404 Not Found\r\n\r\nNot Found";
                let _ = stream.write_all(response_body.as_bytes());
            }
        }
    });

    Ok(())
}

/// 交换 Token（移植自原版 `exchangeToken()`）。
fn oidc_exchange_token(
    registration: &KiroRegistration,
    code: &str,
) -> Result<Value, String> {
    let redirect_uri = format!(
        "http://127.0.0.1:{}/oauth/callback",
        registration.callback_port
    );
    let body = serde_json::json!({
        "clientId": registration.client_id,
        "clientSecret": registration.client_secret,
        "code": code,
        "codeVerifier": registration.code_verifier,
        "grantType": "authorization_code",
        "redirectUri": redirect_uri,
    });

    let client = reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(30))
        .build()
        .map_err(|e| format!("创建 HTTP 客户端失败: {e}"))?;

    let mut req = client.post(OIDC_TOKEN_ENDPOINT);
    for (k, v) in aws_oidc_headers() {
        req = req.header(k.as_str(), v.as_str());
    }
    req = req.body(body.to_string());

    let resp = req.send().map_err(|e| format!("Token 交换请求失败: {e}"))?;
    let status = resp.status();
    let text = resp.text().unwrap_or_default();

    if !status.is_success() {
        return Err(format!(
            "Token 交换失败: {status} - {}",
            &text[..text.len().min(100)]
        ));
    }

    let json: Value =
        serde_json::from_str(&text).map_err(|e| format!("解析 Token 响应失败: {e}"))?;

    let access_token = json
        .get("accessToken")
        .and_then(|v| v.as_str())
        .ok_or("响应中没有 accessToken")?
        .to_string();
    let refresh_token_val = json
        .get("refreshToken")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let expires_in = json.get("expiresIn").and_then(|v| v.as_u64()).unwrap_or(3600);
    let expires_at =
        chrono::Utc::now() + chrono::Duration::seconds(expires_in as i64);

    Ok(serde_json::json!({
        "success": true,
        "email": registration.email,
        "accessToken": access_token,
        "refreshToken": refresh_token_val,
        "clientId": registration.client_id,
        "clientSecret": registration.client_secret,
        "clientIdIssuedAt": registration.client_id_issued_at,
        "clientSecretExpiresAt": registration.client_secret_expires_at,
        "expiresAt": expires_at.to_rfc3339(),
    }))
}

/// 打开隔离浏览器进行注册（移植自原版 `openBrowser()`）。
fn open_registration_browser(url: &str) -> Option<u32> {
    if cfg!(target_os = "windows") {
        // 尝试找 Edge/Chrome/Firefox 用隔离会话打开
        let program_files = std::env::var("ProgramFiles").unwrap_or_else(|_| "C:\\Program Files".into());
        let program_files_x86 =
            std::env::var("ProgramFiles(x86)").unwrap_or_else(|_| "C:\\Program Files (x86)".into());
        let local_app_data =
            std::env::var("LocalAppData").unwrap_or_else(|_| {
                dirs::home_dir()
                    .unwrap_or_default()
                    .join("AppData/Local")
                    .to_string_lossy()
                    .to_string()
            });

        let browsers = vec![
            ("Edge", vec![
                format!("{program_files_x86}\\Microsoft\\Edge\\Application\\msedge.exe"),
                format!("{program_files}\\Microsoft\\Edge\\Application\\msedge.exe"),
            ], vec!["--inprivate", "--new-window"]),
            ("Chrome", vec![
                format!("{program_files}\\Google\\Chrome\\Application\\chrome.exe"),
                format!("{program_files_x86}\\Google\\Chrome\\Application\\chrome.exe"),
                format!("{local_app_data}\\Google\\Chrome\\Application\\chrome.exe"),
            ], vec!["--incognito", "--new-window"]),
        ];

        let tmp_dir = std::env::temp_dir().join(format!("kiro-reg-{}", now_timestamp()));
        let _ = fs::create_dir_all(&tmp_dir);

        for (_name, paths, extra_args) in &browsers {
            for exe_path in paths {
                if Path::new(exe_path).exists() {
                    let mut args: Vec<&str> = extra_args.iter().copied().collect();
                    let data_dir = format!("--user-data-dir={}", tmp_dir.to_string_lossy());
                    args.push(&data_dir);
                    args.push("--no-first-run");
                    args.push("--no-default-browser-check");
                    args.push(url);

                    match std::process::Command::new(exe_path)
                        .args(&args)
                        .stdout(std::process::Stdio::null())
                        .stderr(std::process::Stdio::null())
                        .spawn()
                    {
                        Ok(child) => return Some(child.id()),
                        Err(_) => continue,
                    }
                }
            }
        }
    }

    // 回退到系统默认浏览器
    #[cfg(target_os = "windows")]
    {
        let _ = std::process::Command::new("cmd")
            .args(["/c", "start", url])
            .spawn();
    }
    #[cfg(target_os = "macos")]
    {
        let _ = std::process::Command::new("open").arg(url).spawn();
    }
    #[cfg(target_os = "linux")]
    {
        let _ = std::process::Command::new("xdg-open").arg(url).spawn();
    }
    None
}

/// 开始 Kiro OIDC 注册流程（移植自原版 `KiroRegistrationAssist.prepare()` + `openBrowser()`）。
pub fn registration_start(email: String) -> Value {
    if email.trim().is_empty() {
        return serde_json::json!({"success": false, "error": "邮箱不能为空"});
    }

    // 取消已有的注册流程
    if let Ok(mut guard) = KIRO_REGISTRATION.lock() {
        if let Some(mut reg) = guard.take() {
            reg.should_stop = true;
            if let Some(pid) = reg.browser_pid {
                #[cfg(target_os = "windows")]
                {
                    let _ = std::process::Command::new("taskkill")
                        .args(["/pid", &pid.to_string(), "/t", "/f"])
                        .stdout(std::process::Stdio::null())
                        .spawn();
                }
                #[cfg(not(target_os = "windows"))]
                {
                    unsafe {
                        libc::kill(pid as i32, libc::SIGTERM);
                    }
                }
            }
        }
    }

    // 1. OIDC 客户端注册
    let client_reg = match oidc_register_client() {
        Ok(reg) => reg,
        Err(e) => {
            return serde_json::json!({"success": false, "error": format!("OIDC 客户端注册失败: {e}")});
        }
    };

    let client_id = client_reg
        .get("clientId")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let client_secret = client_reg
        .get("clientSecret")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();

    // 2. 生成 PKCE
    let (code_verifier, code_challenge) = generate_pkce();

    // 3. 创建注册状态
    let shared_code = Arc::new(Mutex::new(None::<String>));
    let mut registration = KiroRegistration {
        status: "preparing".into(),
        email: email.clone(),
        callback_port: 0,
        client_id,
        client_secret,
        client_id_issued_at: client_reg
            .get("clientIdIssuedAt")
            .and_then(|v| v.as_u64()),
        client_secret_expires_at: client_reg
            .get("clientSecretExpiresAt")
            .and_then(|v| v.as_u64()),
        code_verifier,
        code_challenge,
        authorization_code: None,
        should_stop: false,
        browser_pid: None,
        shared_code: shared_code.clone(),
    };

    // 4. 启动回调服务器
    if let Err(e) = start_callback_server(&mut registration) {
        return serde_json::json!({"success": false, "error": format!("启动回调服务器失败: {e}")});
    }

    // 5. 构建授权 URL
    let redirect_uri = format!(
        "http://127.0.0.1:{}/oauth/callback",
        registration.callback_port
    );
    let state: String = (0..16)
        .map(|_| format!("{:02x}", rand::random::<u8>()))
        .collect();
    let scopes = OIDC_SCOPES.join(",");
    let authorize_url = format!(
        "{OIDC_AUTHORIZE_ENDPOINT}?response_type=code&client_id={}&redirect_uri={}&scopes={}&state={state}&code_challenge={}&code_challenge_method=S256",
        registration.client_id,
        urlencoding::encode(&redirect_uri),
        urlencoding::encode(&scopes),
        urlencoding::encode(&registration.code_challenge),
    );

    // 6. 打开浏览器
    registration.browser_pid = open_registration_browser(&authorize_url);
    registration.status = "waiting_registration".into();

    let result = serde_json::json!({
        "success": true,
        "authorizeUrl": authorize_url,
        "callbackPort": registration.callback_port,
        "clientId": registration.client_id,
        "clientSecret": registration.client_secret,
    });

    // 存入全局状态
    if let Ok(mut guard) = KIRO_REGISTRATION.lock() {
        *guard = Some(registration);
    }

    result
}

/// 等待注册回调并交换 Token（移植自原版 `waitAndExchange()`）。
pub fn registration_wait_callback() -> Value {
    let mut guard = match KIRO_REGISTRATION.lock() {
        Ok(g) => g,
        Err(_) => {
            return serde_json::json!({"success": false, "error": "锁获取失败"});
        }
    };

    let registration = match guard.take() {
        Some(r) => r,
        None => {
            return serde_json::json!({"success": false, "error": "无活跃的注册流程"});
        }
    };

    let shared_code = registration.shared_code.clone();
    let timeout = Duration::from_secs(600);
    let start = std::time::Instant::now();

    // 轮询等待授权码（最多 10 分钟）
    loop {
        if let Ok(code_guard) = shared_code.lock() {
            if let Some(ref code) = *code_guard {
                // 收到授权码，交换 Token
                match oidc_exchange_token(&registration, code) {
                    Ok(result) => return result,
                    Err(e) => return serde_json::json!({"success": false, "error": format!("Token 交换失败: {e}")}),
                }
            }
        }
        if registration.should_stop {
            return serde_json::json!({"success": false, "error": "用户取消"});
        }
        if start.elapsed() > timeout {
            return serde_json::json!({"success": false, "error": "等待授权超时"});
        }
        std::thread::sleep(Duration::from_secs(1));
    }
}

/// 取消注册流程。
pub fn registration_cancel() -> Value {
    if let Ok(mut guard) = KIRO_REGISTRATION.lock() {
        if let Some(mut reg) = guard.take() {
            reg.should_stop = true;
            if let Some(pid) = reg.browser_pid {
                #[cfg(target_os = "windows")]
                {
                    let _ = std::process::Command::new("taskkill")
                        .args(["/pid", &pid.to_string(), "/t", "/f"])
                        .stdout(std::process::Stdio::null())
                        .spawn();
                }
            }
        }
    }
    serde_json::json!({"success": true})
}

/// 注册流程状态。
pub fn registration_status() -> Value {
    if let Ok(guard) = KIRO_REGISTRATION.lock() {
        if let Some(reg) = guard.as_ref() {
            return serde_json::json!({
                "active": true,
                "status": reg.status,
                "email": reg.email,
                "callbackPort": reg.callback_port,
            });
        }
    }
    serde_json::json!({"active": false, "status": "idle"})
}

// ──────────────────────────── 账号管理 ────────────────────────────

/// 列出账号（`kiro:accounts-list`）。
pub fn accounts_list() -> Vec<Value> {
    crate::modules::kiro_account::list_accounts()
        .into_iter()
        .map(|a| serde_json::to_value(a).unwrap_or_default())
        .collect()
}

/// 删除账号（`kiro:accounts-delete`）。
pub fn accounts_delete(email: String) -> Value {
    let accounts = crate::modules::kiro_account::list_accounts();
    if let Some(acc) = accounts.iter().find(|a| a.email == email) {
        match crate::modules::kiro_account::remove_account(&acc.id) {
            Ok(_) => serde_json::json!({"success": true, "message": "已删除"}),
            Err(e) => serde_json::json!({"success": false, "message": format!("删除失败: {e}")}),
        }
    } else {
        serde_json::json!({"success": false, "message": "未找到该账号"})
    }
}

// ──────────────────────────── 环境清理 ────────────────────────────

/// 执行 Kiro 环境清理。
pub fn cleaner_run() -> NirvanaCleanResult {
    eprintln!("[nirvana:kiro:cleaner] 开始环境清理");
    if let Err(e) = close_ide(NirvanaIde::Kiro) {
        return NirvanaCleanResult {
            success: false,
            message: format!("关闭 Kiro 失败: {e}"),
        };
    }
    std::thread::sleep(Duration::from_secs(2));
    let config_path = kiro_config_path();
    let targets = ["Cache", "CachedData", "Code Cache", "GPUCache", "logs"];
    let mut cleaned = Vec::new();
    for name in &targets {
        let path = config_path.join(name);
        if path.exists() {
            if path.is_dir() {
                if fs::remove_dir_all(&path).is_ok() {
                    cleaned.push(name.to_string());
                }
            } else if fs::remove_file(&path).is_ok() {
                cleaned.push(name.to_string());
            }
        }
    }
    if let Err(e) = start_ide(NirvanaIde::Kiro) {
        eprintln!("[nirvana:kiro:cleaner] 重启失败: {e}");
    }
    NirvanaCleanResult {
        success: true,
        message: format!("已清理 {} 项", cleaned.len()),
    }
}

// ──────────────────────────── 机器码 ────────────────────────────

/// 还原 Kiro 原始机器 ID。
pub fn restore_original_machineid() -> NirvanaRestoreResult {
    super::nirvana_common::restore_original_machine_guid()
}

// ──────────────────────────── 拉号 ────────────────────────────

/// 从号池拉取 Kiro 账号（移植自原版 `kiro:pull-account`）。
/// 调用 `POST https://api.jzzcg.com/api/kiro-pool/pull`。
pub fn pull_account(account_type: Option<String>) -> Value {
    let account_type = account_type.unwrap_or_else(|| "FREE".into());
    let api_base =
        std::env::var("VITE_API_BASE_URL").unwrap_or_else(|_| "https://api.jzzcg.com".into());
    let url = format!("{api_base}/api/kiro-pool/pull");

    let client = match reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(30))
        .build()
    {
        Ok(c) => c,
        Err(e) => {
            return serde_json::json!({"success": false, "message": format!("创建 HTTP 客户端失败: {e}")});
        }
    };

    // 尝试获取 auth token（从 Cockpit 的 localStorage 或配置）
    let mut req = client
        .post(&url)
        .header("Content-Type", "application/json");

    // 如果有存储的 auth token，附加到请求
    if let Some(token) = get_stored_auth_token() {
        req = req.header("Authorization", format!("Bearer {token}"));
    }

    let body = serde_json::json!({"account_type": account_type});
    req = req.body(body.to_string());

    match req.send() {
        Ok(resp) => {
            let text = resp.text().unwrap_or_default();
            match serde_json::from_str::<Value>(&text) {
                Ok(json) => {
                    let success = json.get("success").and_then(|v| v.as_bool()).unwrap_or(false);
                    if success {
                        serde_json::json!({"success": true, "data": json.get("data")})
                    } else if let Some(wait_seconds) =
                        json.get("wait_seconds").and_then(|v| v.as_u64())
                    {
                        if wait_seconds > 0 {
                            serde_json::json!({
                                "success": false,
                                "message": format!("请等待 {} 分钟后再试", (wait_seconds as f64 / 60.0).ceil()),
                            })
                        } else {
                            serde_json::json!({
                                "success": false,
                                "message": json.get("message").and_then(|v| v.as_str()).unwrap_or("拉取账号失败"),
                            })
                        }
                    } else {
                        serde_json::json!({
                            "success": false,
                            "message": json.get("message").and_then(|v| v.as_str()).unwrap_or("拉取账号失败"),
                        })
                    }
                }
                Err(e) => serde_json::json!({"success": false, "message": format!("解析响应失败: {e}")}),
            }
        }
        Err(e) => serde_json::json!({"success": false, "message": format!("拉取 Kiro 账号失败：{e}")}),
    }
}

/// 获取存储的 auth token（从 Cockpit 偏好设置或环境变量）。
fn get_stored_auth_token() -> Option<String> {
    // 优先从环境变量获取
    if let Ok(token) = std::env::var("JZZCG_AUTH_TOKEN") {
        if !token.is_empty() {
            return Some(token);
        }
    }
    // 直接从偏好 JSON 文件读取（绕过 struct 反序列化，支持任意字段）
    let prefs_path = super::nirvana_common::preferences_path();
    if prefs_path.exists() {
        if let Ok(content) = fs::read_to_string(&prefs_path) {
            if let Ok(json) = serde_json::from_str::<Value>(&content) {
                if let Some(token) = json.get("jzzcg_auth_token").and_then(|v| v.as_str()) {
                    if !token.is_empty() {
                        return Some(token.to_string());
                    }
                }
            }
        }
    }
    None
}

// ──────────────────────────── 调试 ────────────────────────────

/// 调试配置文件。
pub fn debug_config_files() -> Value {
    let config_path = kiro_config_path();
    let mut files = Vec::new();
    if config_path.exists() {
        if let Ok(entries) = fs::read_dir(&config_path) {
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_file() {
                    files.push(serde_json::json!({
                        "name": path.file_name().unwrap_or_default().to_string_lossy(),
                        "size": path.metadata().map(|m| m.len()).unwrap_or(0),
                    }));
                }
            }
        }
    }
    serde_json::json!({
        "success": true,
        "configPath": config_path.to_string_lossy(),
        "files": files,
    })
}

/// 测试手动切换。
pub fn test_switch_manual(
    email: Option<String>,
    token: Option<String>,
    account_type: Option<String>,
) -> Value {
    let email = email.unwrap_or_default().trim().to_string();
    let token = token.unwrap_or_default().trim().to_string();
    if email.is_empty() || token.is_empty() {
        return serde_json::json!({"success": false, "message": "Kiro 邮箱或 Token 不能为空"});
    }
    switch_with_token(email, token, None, account_type)
}
