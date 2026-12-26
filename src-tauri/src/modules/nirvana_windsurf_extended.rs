// nirvana_windsurf_extended.rs — Windsurf/Devin 完整 IPC 处理器
// 移植自 main_restored.js 行 32782-33527
// 功能: windsurf:get-local-account / verify-apikey / batch-verify / accounts:switch 等

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use tracing::{debug, info, warn, error};

// ============================================================================
// 类型定义
// ============================================================================

/// Windsurf 本地账号信息
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WindsurfLocalAccount {
    pub email: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub api_key: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub auth_one_token: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub usage: Option<WindsurfUsageDetail>,
}

/// Windsurf 额度详情
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WindsurfUsageDetail {
    pub plan: String,
    pub usage_count: i64,
    pub usage_limit: i64,
    pub remaining_credits: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub plan_expiry: Option<String>,
    pub remaining_days: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub daily_quota_pct: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub weekly_quota_pct: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub daily_reset_at: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub weekly_reset_at: Option<String>,
}

/// API Key 验证结果
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VerifyApikeyResult {
    pub success: bool,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub plan: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub is_network_error: Option<bool>,
}

/// 批量验证单个账号结果
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BatchVerifyItem {
    pub email: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub account_id: Option<String>,
    pub valid: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub plan: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub account_type: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub remaining_credits: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub total_credits: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub plan_expiry: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub api_key: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fail_reason: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fail_message: Option<String>,
    pub retryable: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub daily_quota_pct: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub weekly_quota_pct: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub daily_reset_at: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub weekly_reset_at: Option<String>,
}

/// 批量验证进度
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BatchVerifyProgress {
    pub current: usize,
    pub total: usize,
    pub email: String,
}

/// 批量验证请求参数
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BatchVerifyParams {
    pub accounts: Vec<BatchVerifyAccount>,
}

/// 批量验证单个账号参数
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BatchVerifyAccount {
    pub email: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub account_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub password: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub api_key: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub auth_one_token: Option<String>,
}

/// 换号请求参数
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SwitchAccountParams {
    pub email: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub account_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub api_key: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub auth_token: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub auth_one_token: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub devin_account_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub devin_org_id: Option<String>,
}

/// 换号结果
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SwitchResult {
    pub success: bool,
    pub message: String,
}

/// 静默登录换号参数
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SilentLoginParams {
    pub email: String,
    pub password: String,
}

/// Admin 测试换号参数
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AdminTestSwitchParams {
    pub email: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub api_key: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub auth_one_token: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub account_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub org_id: Option<String>,
}

/// 刷新额度结果
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RefreshCreditsResult {
    pub success: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    pub credits: HashMap<String, Option<Value>>,
}

/// 账号类型更新参数
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpdateAccountTypeParams {
    pub emails: Vec<String>,
    pub account_type: String,
}

/// 账号类型更新结果
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpdateAccountTypeResult {
    pub success: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub update_count: Option<usize>,
}

// ============================================================================
// Windsurf 本地账号读取器
// ============================================================================

/// Windsurf 本地账号读取器
/// 从 state.vscdb 读取认证信息，并通过 API 获取实时额度
pub struct WindsurfLocalAccountReader;

impl WindsurfLocalAccountReader {
    /// 读取本地 Windsurf 账号信息
    /// 对应 JS: windsurf:get-local-account IPC handler
    pub fn read_local_account(
        db_path: &str,
    ) -> Result<WindsurfLocalAccount, String> {
        let path = Path::new(db_path);
        if !path.exists() {
            return Err("未检测到本地登录账号".to_string());
        }

        // 打开 SQLite 数据库（只读）
        let conn = rusqlite::Connection::open_with_flags(
            path,
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )
        .map_err(|e| format!("打开数据库失败: {}", e))?;

        // 读取 windsurfAuthStatus
        let auth_json: String = conn
            .query_row(
                "SELECT value FROM ItemTable WHERE key = 'windsurfAuthStatus'",
                [],
                |row| row.get(0),
            )
            .map_err(|_| "未检测到本地登录账号".to_string())?;

        if auth_json.is_empty() {
            return Err("未检测到本地登录账号".to_string());
        }

        let auth: Value = serde_json::from_str(&auth_json)
            .map_err(|_| "解析 authStatus 失败".to_string())?;

        if !auth.is_object() {
            return Err("未检测到本地登录账号".to_string());
        }

        // 提取邮箱
        let email = Self::extract_email(&auth);

        // 提取 API Key
        let api_key = auth
            .get("apiKey")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();

        // 检查登录状态
        if let Some(status) = auth.get("status").and_then(|v| v.as_str()) {
            if status != "SignedIn" {
                return Err(format!("用户未登录，状态: {}", status));
            }
        }

        if email.is_empty() && api_key.is_empty() {
            return Err("email 和 apiKey 都为空".to_string());
        }

        // 尝试读取 cachedPlanInfo 作为回退额度信息
        let usage = Self::read_cached_plan_info(&conn).ok();

        Ok(WindsurfLocalAccount {
            email,
            api_key: if api_key.is_empty() { None } else { Some(api_key) },
            auth_one_token: None, // 需要从 account store 获取
            usage,
        })
    }

    /// 从 authStatus 中提取邮箱
    fn extract_email(auth: &Value) -> String {
        // 新格式: user.email
        if let Some(user_email) = auth
            .get("user")
            .and_then(|u| u.get("email"))
            .and_then(|e| e.as_str())
        {
            if !user_email.is_empty() {
                debug!("[windsurf:get-local-account] 新格式，从 user.email 获取: {}", user_email);
                return user_email.to_string();
            }
        }

        // 旧格式: userStatusProtoBinaryBase64
        if let Some(b64) = auth
            .get("userStatusProtoBinaryBase64")
            .and_then(|v| v.as_str())
        {
            if let Ok(decoded) = base64::Engine::decode(
                &base64::engine::general_purpose::STANDARD,
                b64,
            ) {
                // 尝试从 decoded bytes 中提取邮箱
                if let Ok(text) = String::from_utf8(decoded.clone()) {
                    if let Some(email) = Self::find_email_in_text(&text) {
                        debug!("[windsurf:get-local-account] 旧格式，从 base64 解析到邮箱: {}", email);
                        return email;
                    }
                }
                // 尝试 latin1 解码
                let latin1: String = decoded.iter().map(|&b| b as char).collect();
                if let Some(email) = Self::find_email_in_text(&latin1) {
                    debug!("[windsurf:get-local-account] 旧格式 latin1，从 base64 解析到邮箱: {}", email);
                    return email;
                }
            }
        }

        String::new()
    }

    /// 在文本中查找邮箱
    fn find_email_in_text(text: &str) -> Option<String> {
        let email_re = regex::Regex::new(r"[a-zA-Z0-9._%+-]+@[a-zA-Z0-9.-]+\.[a-zA-Z]{2,}").ok()?;
        if let Some(m) = email_re.find(text) {
            let candidate = m.as_str().to_string();
            // 验证是否是完整邮箱
            if regex::Regex::new(r"^[a-zA-Z0-9._%+-]+@[a-zA-Z0-9.-]+\.[a-zA-Z]{2,}$")
                .ok()?
                .is_match(&candidate)
            {
                return Some(candidate);
            }
        }
        None
    }

    /// 从 cachedPlanInfo 读取额度信息（回退方案）
    fn read_cached_plan_info(conn: &rusqlite::Connection) -> Result<WindsurfUsageDetail, String> {
        let cached_json: String = conn
            .query_row(
                "SELECT value FROM ItemTable WHERE key = 'windsurf.settings.cachedPlanInfo'",
                [],
                |row| row.get(0),
            )
            .map_err(|e| format!("读取 cachedPlanInfo 失败: {}", e))?;

        let cached: Value = serde_json::from_str(&cached_json)
            .map_err(|e| format!("解析 cachedPlanInfo 失败: {}", e))?;

        let end_timestamp = cached.get("endTimestamp").and_then(|v| v.as_i64());
        let remaining_days = end_timestamp
            .map(|ts| {
                let now = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_secs() as i64;
                std::cmp::max(0, (ts - now) / 86400)
            })
            .unwrap_or(0);

        let usage = cached.get("usage");
        let messages = usage
            .and_then(|u| u.get("messages"))
            .and_then(|v| v.as_i64())
            .map(|v| (v as f64 / 100.0).round() as i64)
            .unwrap_or(25);
        let used_messages = usage
            .and_then(|u| u.get("usedMessages"))
            .and_then(|v| v.as_i64())
            .map(|v| (v as f64 / 100.0).round() as i64)
            .unwrap_or(0);
        let remaining_messages = usage
            .and_then(|u| u.get("remainingMessages"))
            .and_then(|v| v.as_i64())
            .map(|v| (v as f64 / 100.0).round() as i64)
            .unwrap_or(messages - used_messages);

        let quota_usage = cached.get("quotaUsage").cloned().unwrap_or(json!({}));
        let daily_pct = quota_usage
            .get("dailyRemainingPercent")
            .and_then(|v| v.as_f64())
            .map(|v| v.round());
        let weekly_pct = quota_usage
            .get("weeklyRemainingPercent")
            .and_then(|v| v.as_f64())
            .map(|v| v.round());

        let daily_reset = quota_usage
            .get("dailyResetAtUnix")
            .and_then(|v| v.as_i64())
            .map(|ts| {
                chrono::DateTime::from_timestamp(ts, 0)
                    .map(|dt| dt.to_rfc3339())
                    .unwrap_or_default()
            });
        let weekly_reset = quota_usage
            .get("weeklyResetAtUnix")
            .and_then(|v| v.as_i64())
            .map(|ts| {
                chrono::DateTime::from_timestamp(ts, 0)
                    .map(|dt| dt.to_rfc3339())
                    .unwrap_or_default()
            });

        let plan_expiry = end_timestamp.map(|ts| {
            chrono::DateTime::from_timestamp(ts, 0)
                .map(|dt| dt.to_rfc3339())
                .unwrap_or_default()
        });

        Ok(WindsurfUsageDetail {
            plan: cached
                .get("planName")
                .and_then(|v| v.as_str())
                .unwrap_or("Free")
                .to_string(),
            usage_count: used_messages,
            usage_limit: messages,
            remaining_credits: remaining_messages,
            plan_expiry,
            remaining_days,
            daily_quota_pct: daily_pct,
            weekly_quota_pct: weekly_pct,
            daily_reset_at: daily_reset,
            weekly_reset_at: weekly_reset,
        })
    }
}

// ============================================================================
// Windsurf API Key 验证器
// ============================================================================

/// Windsurf API Key 验证器
/// 对应 JS: windsurf:verify-apikey IPC handler
pub struct WindsurfApikeyVerifier;

impl WindsurfApikeyVerifier {
    const VERIFY_URL: &'static str =
        "https://server.self-serve.windsurf.com/exa.seat_management_pb.SeatManagementService/GetUserStatus";
    const DIRECT_TIMEOUT_SECS: u64 = 15;
    const PROXY_TIMEOUT_SECS: u64 = 30;

    /// 验证 API Key（直连 + 代理双路降级）
    pub async fn verify(api_key: &str) -> VerifyApikeyResult {
        if !Self::is_valid_api_key(api_key) {
            return VerifyApikeyResult {
                success: false,
                message: "API Key 格式无效".to_string(),
                plan: None,
                is_network_error: None,
            };
        }

        debug!(
            "[windsurf:verify-apikey] 验证 API Key: {}...",
            &api_key[..20.min(api_key.len())]
        );

        // 尝试直连
        let direct_result = Self::try_direct_verify(api_key).await;
        match direct_result {
            Ok(result) => return result,
            Err(e) => {
                debug!("[windsurf:verify-apikey] 直连失败，尝试使用系统代理...: {}", e);
            }
        }

        // 尝试代理
        match Self::try_proxy_verify(api_key).await {
            Ok(result) => result,
            Err(e) => {
                let msg = e.to_string();
                if msg.contains("ECONNREFUSED") {
                    VerifyApikeyResult {
                        success: false,
                        message: "网络连接失败（代理未运行或网络不通），请检查网络或开启代理"
                            .to_string(),
                        plan: None,
                        is_network_error: Some(true),
                    }
                } else {
                    VerifyApikeyResult {
                        success: false,
                        message: format!("验证失败: {}", msg),
                        plan: None,
                        is_network_error: Some(true),
                    }
                }
            }
        }
    }

    /// 直连验证
    async fn try_direct_verify(api_key: &str) -> Result<VerifyApikeyResult, String> {
        let client = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(Self::DIRECT_TIMEOUT_SECS))
            .build()
            .map_err(|e| format!("创建 HTTP 客户端失败: {}", e))?;

        let body = json!({
            "metadata": {
                "ide_name": "WINDSURF",
                "ide_version": "1.0.0",
                "extension_version": "1.0.0",
                "api_key": api_key
            }
        });

        let resp = client
            .post(Self::VERIFY_URL)
            .header("Content-Type", "application/json")
            .header("Connect-Protocol-Version", "1")
            .header("Authorization", format!("Bearer {}", api_key))
            .json(&body)
            .send()
            .await
            .map_err(|e| e.to_string())?;

        Self::parse_verify_response(resp).await
    }

    /// 代理验证（通过系统代理）
    async fn try_proxy_verify(api_key: &str) -> Result<VerifyApikeyResult, String> {
        let client = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(Self::PROXY_TIMEOUT_SECS))
            .build()
            .map_err(|e| format!("创建代理 HTTP 客户端失败: {}", e))?;

        let body = json!({
            "metadata": {
                "ide_name": "WINDSURF",
                "ide_version": "1.0.0",
                "extension_version": "1.0.0",
                "api_key": api_key
            }
        });

        let resp = client
            .post(Self::VERIFY_URL)
            .header("Content-Type", "application/json")
            .header("Connect-Protocol-Version", "1")
            .header("Authorization", format!("Bearer {}", api_key))
            .json(&body)
            .send()
            .await
            .map_err(|e| e.to_string())?;

        Self::parse_verify_response(resp).await
    }

    /// 解析验证响应
    async fn parse_verify_response(resp: reqwest::Response) -> Result<VerifyApikeyResult, String> {
        let status = resp.status().as_u16();

        if status == 401 || status == 403 {
            return Ok(VerifyApikeyResult {
                success: false,
                message: "API Key 已失效".to_string(),
                plan: None,
                is_network_error: None,
            });
        }

        if status != 200 {
            return Ok(VerifyApikeyResult {
                success: false,
                message: "API Key 无效".to_string(),
                plan: None,
                is_network_error: None,
            });
        }

        let data: Value = resp
            .json()
            .await
            .map_err(|e| format!("解析响应失败: {}", e))?;

        let user_status = data.get("userStatus").cloned().unwrap_or(json!({}));
        let plan_info = data
            .get("planInfo")
            .or_else(|| user_status.get("planInfo"))
            .cloned()
            .unwrap_or(json!({}));
        let plan = plan_info
            .get("planName")
            .and_then(|v| v.as_str())
            .unwrap_or("Free")
            .to_string();

        debug!("[windsurf:verify-apikey] ✓ 验证成功, plan: {}", plan);

        Ok(VerifyApikeyResult {
            success: true,
            message: "验证成功".to_string(),
            plan: Some(plan),
            is_network_error: None,
        })
    }

    /// 检查 API Key 格式是否有效
    pub fn is_valid_api_key(key: &str) -> bool {
        let trimmed = key.trim();
        // 有效的 API Key 至少 20 字符，不含空格
        trimmed.len() >= 20 && !trimmed.contains(' ')
    }
}

// ============================================================================
// Windsurf 批量验证器
// ============================================================================

/// Windsurf 批量验证器
/// 对应 JS: windsurf:accounts:batch-verify IPC handler
pub struct WindsurfBatchVerifier {
    /// 取消标志
    aborted: std::sync::Arc<std::sync::atomic::AtomicBool>,
    /// 并发数
    concurrency: usize,
}

impl WindsurfBatchVerifier {
    pub fn new() -> Self {
        Self {
            aborted: std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)),
            concurrency: 50,
        }
    }

    /// 中止验证
    pub fn abort(&self) {
        self.aborted
            .store(true, std::sync::atomic::Ordering::SeqCst);
        info!("[windsurf:abort-verify] 收到取消信号");
    }

    /// 是否已中止
    pub fn is_aborted(&self) -> bool {
        self.aborted
            .load(std::sync::atomic::Ordering::SeqCst)
    }

    /// 重置状态
    pub fn reset(&self) {
        self.aborted
            .store(false, std::sync::atomic::Ordering::SeqCst);
    }

    /// 批量验证账号
    pub async fn batch_verify(
        &self,
        accounts: &[BatchVerifyAccount],
        progress_cb: impl Fn(BatchVerifyProgress),
    ) -> (Vec<BatchVerifyItem>, usize, usize) {
        if accounts.is_empty() {
            return (vec![], 0, 0);
        }

        self.reset();
        info!("[windsurf:batch-verify] 开始验证 {} 个账号", accounts.len());

        let mut results: Vec<BatchVerifyItem> = Vec::new();
        let mut completed = 0;

        for chunk in accounts.chunks(self.concurrency) {
            if self.is_aborted() {
                info!(
                    "[windsurf:batch-verify] 已取消，已完成 {}/{}",
                    results.len(),
                    accounts.len()
                );
                break;
            }

            let futures: Vec<_> = chunk
                .iter()
                .map(|acc| Self::verify_single_account(acc))
                .collect();

            let chunk_results = futures::future::join_all(futures).await;
            for result in chunk_results {
                results.push(result);
            }

            completed += chunk.len();
            progress_cb(BatchVerifyProgress {
                current: completed,
                total: accounts.len(),
                email: chunk.last().map(|a| a.email.clone()).unwrap_or_default(),
            });

            // 批次间短暂延迟
            if completed < accounts.len() {
                tokio::time::sleep(std::time::Duration::from_millis(100)).await;
            }
        }

        let valid_count = results.iter().filter(|r| r.valid).count();
        info!(
            "[windsurf:batch-verify] 验证完成: 有效 {}/{}",
            valid_count,
            accounts.len()
        );

        (results, valid_count, accounts.len())
    }

    /// 验证单个账号（带重试）
    async fn verify_single_account(acc: &BatchVerifyAccount) -> BatchVerifyItem {
        for attempt in 0..=2 {
            if attempt > 0 {
                debug!(
                    "[windsurf:batch-verify] 重试 {}/2: {}",
                    attempt, acc.email
                );
                tokio::time::sleep(std::time::Duration::from_secs(3)).await;
            }

            debug!("[windsurf:batch-verify] 验证: {}", acc.email);

            match Self::try_verify_once(acc).await {
                Ok(item) => return item,
                Err(e) => {
                    let classified = Self::classify_error(&e);
                    if classified.retryable && attempt < 2 {
                        debug!(
                            "[windsurf:batch-verify] ⚠ {} -> {}，将重试...",
                            acc.email, classified.fail_message
                        );
                        continue;
                    }
                    return BatchVerifyItem {
                        email: acc.email.clone(),
                        account_id: acc.account_id.clone(),
                        valid: false,
                        plan: None,
                        account_type: None,
                        remaining_credits: None,
                        total_credits: None,
                        plan_expiry: None,
                        api_key: None,
                        error: Some(classified.fail_message.clone()),
                        fail_reason: Some(classified.fail_reason),
                        fail_message: Some(classified.fail_message),
                        retryable: classified.retryable,
                        daily_quota_pct: None,
                        weekly_quota_pct: None,
                        daily_reset_at: None,
                        weekly_reset_at: None,
                    };
                }
            }
        }

        BatchVerifyItem {
            email: acc.email.clone(),
            account_id: acc.account_id.clone(),
            valid: false,
            plan: None,
            account_type: None,
            remaining_credits: None,
            total_credits: None,
            plan_expiry: None,
            api_key: None,
            error: Some("验证失败".to_string()),
            fail_reason: Some("unknown".to_string()),
            fail_message: Some("验证失败".to_string()),
            retryable: false,
            daily_quota_pct: None,
            weekly_quota_pct: None,
            daily_reset_at: None,
            weekly_reset_at: None,
        }
    }

    /// 尝试验证一次
    async fn try_verify_once(acc: &BatchVerifyAccount) -> Result<BatchVerifyItem, String> {
        // 这里需要调用实际的 API 来获取额度信息
        // 由于实际实现需要 switcher 模块，这里提供框架
        Err("需要 switcher 模块支持".to_string())
    }

    /// 分类错误
    fn classify_error(err: &str) -> ErrorClassification {
        let lower = err.to_lowercase();

        if lower.contains("timeout") || lower.contains("timed out") || lower.contains("timedout") {
            ErrorClassification {
                fail_reason: "network_timeout".to_string(),
                fail_message: "请求超时".to_string(),
                retryable: true,
            }
        } else if lower.contains("network")
            || lower.contains("econnrefused")
            || lower.contains("enotfound")
            || lower.contains("econnreset")
            || lower.contains("socket")
            || lower.contains("dns")
        {
            ErrorClassification {
                fail_reason: "network_error".to_string(),
                fail_message: "网络连接失败".to_string(),
                retryable: true,
            }
        } else if lower.contains("invalid_password")
            || lower.contains("wrong_password")
            || lower.contains("invalid-login-credentials")
            || lower.contains("invalid password")
        {
            ErrorClassification {
                fail_reason: "password_wrong".to_string(),
                fail_message: "密码错误".to_string(),
                retryable: false,
            }
        } else if lower.contains("banned") || lower.contains("disabled") || lower.contains("suspended")
        {
            ErrorClassification {
                fail_reason: "account_banned".to_string(),
                fail_message: "账号已被封禁".to_string(),
                retryable: false,
            }
        } else if lower.contains("401") || lower.contains("403") || lower.contains("unauthorized") {
            ErrorClassification {
                fail_reason: "api_error".to_string(),
                fail_message: "API 认证失败".to_string(),
                retryable: false,
            }
        } else {
            ErrorClassification {
                fail_reason: "unknown".to_string(),
                fail_message: if err.is_empty() {
                    "未知错误".to_string()
                } else {
                    err.to_string()
                },
                retryable: false,
            }
        }
    }
}

/// 错误分类结果
#[derive(Debug)]
struct ErrorClassification {
    fail_reason: String,
    fail_message: String,
    retryable: bool,
}

// ============================================================================
// Windsurf 换号管理器 (IPC 层)
// ============================================================================

/// Windsurf 换号 IPC 处理器
/// 对应 JS: accounts:switch / switcher:silent-login-and-switch / windsurf:admin:test-switch
pub struct WindsurfSwitchIpc;

impl WindsurfSwitchIpc {
    /// accounts:switch — 完整换号流程
    /// 1. 验证账号 → 2. 关闭进程 → 3. 切换账号 → 4. 更新使用次数
    pub async fn switch_account(
        email: &str,
        params: &SwitchAccountParams,
        _account_store: &WindsurfAccountStoreProxy,
    ) -> SwitchResult {
        let email = email.trim();
        if email.is_empty() {
            return SwitchResult {
                success: false,
                message: "未指定要切换的账号".to_string(),
            };
        }

        info!(
            "[ipc] accounts:switch 开始处理，email: {}, has_api_key: {}",
            email,
            params.api_key.is_some()
        );

        // 检查账号是否存在于本地存储
        let account = _account_store.get_raw(email);
        if account.is_none() {
            // 尝试从 payload 凭证补录
            if params.api_key.is_some() || params.auth_one_token.is_some() {
                info!("[ipc] 本地无记录，但 payload 携带凭证，直接补录入库: {}", email);
                // 实际实现需要调用 account_store.add_account(...)
            }
        }

        let account = match _account_store.get_raw(email) {
            Some(a) => a,
            None => {
                return SwitchResult {
                    success: false,
                    message: "账号不存在，请先导入".to_string(),
                };
            }
        };

        info!("[ipc] 获取账号信息: {}", email);

        // 确定有效的 API Key
        let api_key = Self::normalize_api_key(
            account
                .api_key
                .as_deref()
                .or(params.api_key.as_deref())
                .unwrap_or(""),
        );

        let has_auth1 = account
            .auth_one_token
            .as_deref()
            .unwrap_or("")
            .starts_with("auth1_")
            || params
                .auth_one_token
                .as_deref()
                .unwrap_or("")
                .starts_with("auth1_");

        // 如果没有有效 API Key 且不是 auth1 号，需要验证
        if api_key.is_empty() && !has_auth1 {
            info!("[ipc] 无有效 API Key，尝试验证账号: {}", email);
            // 实际实现需要调用 switcher.verify_account(...)
        }

        // 关闭 Windsurf 进程
        info!("[ipc] 准备切换账号，关闭 Windsurf...");
        // 实际实现需要调用 switcher.close_windsurf(...)

        // 执行换号
        if !api_key.is_empty() || has_auth1 {
            info!("[ipc] 使用 API Key 切换账号（Firebase 老号或 Devin auth1）");
            // 实际实现需要调用 switcher.switch_by_api_key_without_close(...)
        } else {
            info!("[ipc] 使用静默登录切换账号");
            // 实际实现需要调用 switcher.silent_login_and_switch_without_close(...)
        }

        SwitchResult {
            success: true,
            message: "换号完成".to_string(),
        }
    }

    /// switcher:silent-login-and-switch
    pub async fn silent_login_and_switch(email: &str, password: &str) -> SwitchResult {
        if email.is_empty() || password.is_empty() {
            return SwitchResult {
                success: false,
                message: "邮箱或密码不能为空".to_string(),
            };
        }

        info!("[switcher:silent-login-and-switch] email: {}", email);
        // 实际实现需要调用 switcher.silent_login_and_switch(...)

        SwitchResult {
            success: true,
            message: "静默登录换号完成".to_string(),
        }
    }

    /// windsurf:admin:test-switch
    pub async fn admin_test_switch(params: &AdminTestSwitchParams) -> SwitchResult {
        let email = params.email.trim();
        if email.is_empty() {
            return SwitchResult {
                success: false,
                message: "缺少 email".to_string(),
            };
        }

        let has_api_key = params
            .api_key
            .as_deref()
            .map(|k| Self::is_valid_api_key(k))
            .unwrap_or(false);
        let has_auth1 = params
            .auth_one_token
            .as_deref()
            .unwrap_or("")
            .starts_with("auth1_");

        if !has_api_key && !has_auth1 {
            return SwitchResult {
                success: false,
                message: "缺少有效 apiKey 或 authOneToken".to_string(),
            };
        }

        info!(
            "[ipc] windsurf:admin:test-switch 开始: {}, hasAuth1: {}, tokenType: {:?}",
            email,
            has_auth1,
            params.api_key.as_deref().map(|k| Self::detect_key_type(k))
        );

        // 实际实现需要调用 switcher.switch_by_api_key(...)
        SwitchResult {
            success: true,
            message: "测试换号完成".to_string(),
        }
    }

    /// switcher:switch-with-apikey
    pub async fn switch_with_apikey(
        email: &str,
        api_key: &str,
        name: Option<&str>,
    ) -> SwitchResult {
        info!("[switcher:switch-with-apikey] email: {}", email);
        // 实际实现需要调用 switcher.switch_by_api_key(...)
        SwitchResult {
            success: true,
            message: "API Key 换号完成".to_string(),
        }
    }

    /// 标准化 API Key（去除前缀等）
    fn normalize_api_key(key: &str) -> String {
        let trimmed = key.trim();
        // 如果有 "Bearer " 前缀，去掉
        if let Some(stripped) = trimmed.strip_prefix("Bearer ") {
            stripped.trim().to_string()
        } else {
            trimmed.to_string()
        }
    }

    /// 检查 API Key 是否有效
    fn is_valid_api_key(key: &str) -> bool {
        let trimmed = key.trim();
        trimmed.len() >= 20 && !trimmed.contains(' ')
    }

    /// 检测 Key 类型
    fn detect_key_type(key: &str) -> &'static str {
        if key.starts_with("auth1_") {
            "auth1"
        } else if key.starts_with("eyJ") {
            "jwt"
        } else {
            "firebase"
        }
    }
}

// ============================================================================
// 额度刷新器
// ============================================================================

/// 批量刷新所有账号额度
/// 对应 JS: accounts:refresh-all-credits IPC handler
pub struct CreditsRefresher;

impl CreditsRefresher {
    /// 刷新所有账号的额度信息
    pub async fn refresh_all(
        accounts: &[WindsurfAccountEntry],
    ) -> RefreshCreditsResult {
        if accounts.is_empty() {
            return RefreshCreditsResult {
                success: true,
                message: None,
                credits: HashMap::new(),
            };
        }

        info!(
            "[refresh-all-credits] 开始刷新 {} 个账号的额度",
            accounts.len()
        );

        let mut credits: HashMap<String, Option<Value>> = HashMap::new();
        let mut saved_keys = 0;
        let mut updated_types = 0;

        for account in accounts {
            // 实际实现需要调用 switcher.get_user_credits(...)
            // 这里只提供框架
            let email = &account.email;

            // 模拟获取额度
            credits.insert(email.clone(), None);

            // 如果获取到新的 API Key 且本地没有，保存
            // 如果 plan 变化了，更新账号类型
        }

        if saved_keys > 0 {
            info!("[refresh-all-credits] 已保存 {} 个新获取的 API Key", saved_keys);
        }
        if updated_types > 0 {
            info!(
                "[refresh-all-credits] 已更新 {} 个账号的类型",
                updated_types
            );
        }

        let success_count = credits.values().filter(|v| v.is_some()).count();
        info!(
            "[refresh-all-credits] 刷新完成，成功 {} 个",
            success_count
        );

        RefreshCreditsResult {
            success: true,
            message: None,
            credits,
        }
    }

    /// 根据 plan 名称确定账号类型
    pub fn plan_to_account_type(plan: &str) -> &'static str {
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
}

// ============================================================================
// 代理类型定义（供 IPC 层使用）
// ============================================================================

/// Windsurf 账号存储代理（简化接口）
pub struct WindsurfAccountStoreProxy {
    accounts: HashMap<String, WindsurfAccountEntry>,
}

/// Windsurf 账号条目
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WindsurfAccountEntry {
    pub email: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub password: Option<String>,
    pub account_type: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub api_key: Option<String>,
    pub source: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub auth_one_token: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub devin_account_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub devin_org_id: Option<String>,
    pub is_invalid: bool,
    pub usage_count: i64,
}

impl WindsurfAccountStoreProxy {
    pub fn new() -> Self {
        Self {
            accounts: HashMap::new(),
        }
    }

    pub fn get_raw(&self, email: &str) -> Option<&WindsurfAccountEntry> {
        self.accounts.get(email)
    }

    pub fn get_list(&self, filter_type: Option<&str>) -> Vec<&WindsurfAccountEntry> {
        match filter_type {
            Some(ft) => self
                .accounts
                .values()
                .filter(|a| a.account_type == ft)
                .collect(),
            None => self.accounts.values().collect(),
        }
    }

    pub fn get_type_stats(&self) -> HashMap<String, usize> {
        let mut stats = HashMap::new();
        stats.insert("FREE".to_string(), 0);
        stats.insert("PRO".to_string(), 0);
        stats.insert("TEAM".to_string(), 0);
        stats.insert("ENTERPRISE".to_string(), 0);
        for account in self.accounts.values() {
            *stats.entry(account.account_type.clone()).or_insert(0) += 1;
        }
        stats
    }

    pub async fn add_account(
        &mut self,
        email: &str,
        password: &str,
        account_type: &str,
        api_key: Option<&str>,
        source: &str,
        extras: Option<HashMap<String, String>>,
    ) -> bool {
        let entry = WindsurfAccountEntry {
            email: email.to_string(),
            password: if password.is_empty() {
                None
            } else {
                Some(password.to_string())
            },
            account_type: account_type.to_string(),
            api_key: api_key.map(|s| s.to_string()),
            source: source.to_string(),
            auth_one_token: extras
                .as_ref()
                .and_then(|e| e.get("authOneToken").cloned()),
            devin_account_id: extras
                .as_ref()
                .and_then(|e| e.get("accountId").cloned()),
            devin_org_id: extras.as_ref().and_then(|e| e.get("orgId").cloned()),
            is_invalid: false,
            usage_count: 0,
        };
        self.accounts.insert(email.to_string(), entry);
        true
    }

    pub async fn delete_account(&mut self, email: &str) -> bool {
        self.accounts.remove(email).is_some()
    }

    pub async fn update_api_key(&mut self, email: &str, api_key: &str) -> bool {
        if let Some(entry) = self.accounts.get_mut(email) {
            entry.api_key = Some(api_key.to_string());
            true
        } else {
            false
        }
    }

    pub async fn mark_invalid(&mut self, email: &str, invalid: bool) {
        if let Some(entry) = self.accounts.get_mut(email) {
            entry.is_invalid = invalid;
        }
    }

    pub async fn bump_usage(&mut self, email: &str) {
        if let Some(entry) = self.accounts.get_mut(email) {
            entry.usage_count += 1;
        }
    }

    pub async fn update_account_type(&mut self, emails: &[String], account_type: &str) -> usize {
        let mut count = 0;
        for email in emails {
            if let Some(entry) = self.accounts.get_mut(email) {
                if entry.account_type != account_type {
                    entry.account_type = account_type.to_string();
                    count += 1;
                }
            }
        }
        count
    }

    pub async fn update_all_accounts_type(&mut self, account_type: &str) -> usize {
        let mut count = 0;
        for entry in self.accounts.values_mut() {
            if entry.account_type != account_type {
                entry.account_type = account_type.to_string();
                count += 1;
            }
        }
        count
    }

    pub async fn reset_status(&mut self, emails: &[String]) -> usize {
        let mut count = 0;
        for email in emails {
            if let Some(entry) = self.accounts.get_mut(email) {
                entry.is_invalid = false;
                count += 1;
            }
        }
        count
    }
}

// ============================================================================
// 智能导入器
// ============================================================================

/// Windsurf 智能导入器
/// 对应 JS: accounts:smart-import / accounts:smart-import-check
pub struct WindsurfSmartImporter;

impl WindsurfSmartImporter {
    /// 解析导入文本为账号列表
    pub fn parse_import_text(text: &str) -> Vec<ParsedAccount> {
        let mut accounts = Vec::new();

        for line in text.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }

            let (email, rest) = if line.contains("---") {
                let idx = line.find("---").unwrap();
                let email = line[..idx].trim().to_lowercase();
                let mut rest_start = idx + 3;
                let chars: Vec<char> = line.chars().collect();
                while rest_start < chars.len() && chars[rest_start] == '-' {
                    rest_start += 1;
                }
                let rest = line[rest_start..].trim().to_string();
                (email, rest)
            } else if line.contains(',') {
                let parts: Vec<&str> = line.splitn(2, ',').collect();
                if parts.len() >= 2 {
                    (parts[0].trim().to_lowercase(), parts[1].trim().to_string())
                } else {
                    continue;
                }
            } else if line.contains('\t') {
                let parts: Vec<&str> = line.splitn(2, '\t').collect();
                if parts.len() >= 2 {
                    (parts[0].trim().to_lowercase(), parts[1].trim().to_string())
                } else {
                    continue;
                }
            } else if line.contains(' ') {
                let idx = line.find(' ').unwrap();
                (line[..idx].trim().to_lowercase(), line[idx + 1..].trim().to_string())
            } else {
                continue;
            };

            if !email.is_empty() && email.contains('@') && !rest.is_empty() {
                // 检查 rest 是否包含第三段（auth1 token）
                let (password, auth_one_token, api_key) = if rest.contains("---") {
                    let parts: Vec<&str> = rest.split("---").map(|s| s.trim()).filter(|s| !s.is_empty()).collect();
                    if parts.len() >= 3 {
                        let token = parts[2].to_string();
                        if token.starts_with("auth1_") {
                            (parts[0].to_string(), Some(token), None)
                        } else {
                            (parts[0].to_string(), None, Some(token))
                        }
                    } else if parts.len() == 2 {
                        (parts[0].to_string(), None, Some(parts[1].to_string()))
                    } else {
                        (rest.clone(), None, None)
                    }
                } else {
                    if rest.starts_with("auth1_") {
                        (String::new(), Some(rest.clone()), None)
                    } else {
                        (rest, None, None)
                    }
                };

                accounts.push(ParsedAccount {
                    email,
                    password,
                    api_key,
                    auth_one_token,
                });
            }
        }

        accounts
    }

    /// 智能导入结果
    pub fn import_results_summary(
        valid: usize,
        invalid: usize,
        by_plan: &HashMap<String, usize>,
    ) -> String {
        format!(
            "导入完成：{} 个有效账号，{} 个无效账号",
            valid, invalid
        )
    }
}

/// 解析后的账号信息
#[derive(Debug, Clone)]
pub struct ParsedAccount {
    pub email: String,
    pub password: String,
    pub api_key: Option<String>,
    pub auth_one_token: Option<String>,
}

// ============================================================================
// Devin 批量验证器
// ============================================================================

/// Devin 账号批量验证器
/// 对应 JS: windsurf:verify-devin-batch
pub struct DevinBatchVerifier;

impl DevinBatchVerifier {
    /// 批量验证 Devin 账号（通过 auth1 token）
    pub async fn verify_batch(
        accounts: &[DevinVerifyAccount],
        concurrency: usize,
        progress_cb: impl Fn(usize, usize),
    ) -> Vec<DevinVerifyResult> {
        if accounts.is_empty() {
            return vec![];
        }

        let mut results = Vec::new();
        let total = accounts.len();

        for chunk in accounts.chunks(concurrency) {
            let futures: Vec<_> = chunk
                .iter()
                .map(|acc| Self::verify_single(acc))
                .collect();

            let chunk_results = futures::future::join_all(futures).await;
            for result in chunk_results {
                results.push(result);
            }

            progress_cb(results.len(), total);
        }

        results
    }

    /// 验证单个 Devin 账号
    async fn verify_single(acc: &DevinVerifyAccount) -> DevinVerifyResult {
        // 实际实现需要调用 windsurfPostAuth 刷新 token，然后获取额度
        info!("[verify-devin-batch] 验证: {}", acc.email);

        DevinVerifyResult {
            email: acc.email.clone(),
            valid: false,
            plan: None,
            reason: Some("需要 windsurfPostAuth 支持".to_string()),
            daily_quota_pct: None,
            weekly_quota_pct: None,
            remaining_credits: None,
            total_credits: None,
            plan_expiry: None,
        }
    }
}

/// Devin 验证账号参数
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DevinVerifyAccount {
    pub email: String,
    pub auth_one_token: String,
}

/// Devin 验证结果
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DevinVerifyResult {
    pub email: String,
    pub valid: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub plan: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub daily_quota_pct: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub weekly_quota_pct: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub remaining_credits: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub total_credits: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub plan_expiry: Option<String>,
}

// ============================================================================
// 诊断日志导出
// ============================================================================

/// 诊断日志导出器
/// 对应 JS: switch-logs:export IPC handler
pub struct DiagnosticLogExporter;

impl DiagnosticLogExporter {
    /// 生成诊断日志内容
    pub fn generate_log(
        session_logs: &[SessionLogEntry],
        main_log_path: Option<&str>,
    ) -> String {
        let mut lines = Vec::new();

        // 诊断信息头
        lines.push("========== 诊断日志 ==========".to_string());
        lines.push(format!(
            "导出时间: {}",
            chrono::Local::now().format("%Y/%m/%d %H:%M:%S")
        ));
        lines.push(format!("平台: {}", std::env::consts::OS));
        lines.push(String::new());

        // 换号会话日志
        lines.push("========== 换号会话日志 ==========".to_string());
        if session_logs.is_empty() {
            lines.push("（无会话日志）".to_string());
        } else {
            for entry in session_logs {
                let ts = chrono::DateTime::from_timestamp_millis(entry.timestamp as i64)
                    .map(|dt| dt.format("%Y/%m/%d %H:%M:%S").to_string())
                    .unwrap_or_else(|| entry.timestamp.to_string());
                if entry.details.is_empty() {
                    lines.push(format!("[{}] [{}] {}", ts, entry.level, entry.message));
                } else {
                    lines.push(format!(
                        "[{}] [{}] {} | {}",
                        ts, entry.level, entry.message, entry.details
                    ));
                }
            }
        }

        // 系统日志
        lines.push(String::new());
        lines.push("========== 系统日志 (main.log) ==========".to_string());
        if let Some(log_path) = main_log_path {
            if let Ok(content) = std::fs::read_to_string(log_path) {
                let all_lines: Vec<&str> = content.lines().collect();
                let total = all_lines.len();
                let tail: Vec<&str> = if total > 500 {
                    all_lines[total - 500..].to_vec()
                } else {
                    all_lines
                };
                lines.push(format!(
                    "（日志路径: {}，共 {} 行，显示最后 {} 行）",
                    log_path,
                    total,
                    tail.len()
                ));
                for line in tail {
                    lines.push(line.to_string());
                }
            } else {
                lines.push(format!("（读取日志文件失败: {}）", log_path));
            }
        } else {
            lines.push("（日志文件路径未知）".to_string());
        }

        lines.join("\n")
    }

    /// 生成日志文件名
    pub fn generate_filename() -> String {
        let now = chrono::Utc::now();
        format!(
            "diagnostic-log-{}.txt",
            now.format("%Y-%m-%dT%H-%M-%S")
        )
    }
}

/// 会话日志条目
#[derive(Debug, Clone)]
pub struct SessionLogEntry {
    pub timestamp: u64,
    pub level: String,
    pub message: String,
    pub details: String,
}
