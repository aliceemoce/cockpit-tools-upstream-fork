// nirvana_account_validator.rs — 账号验证/额度查询/批量操作/账号健康检查
//
// 移植自原版 Nirvana v2.8.4 (main_restored.js) 的账号管理与验证逻辑

use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

// ─── 账号验证状态 ───

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub enum AccountHealthStatus {
    /// 账号正常可用
    Healthy,
    /// 账号已过期（token 失效）
    Expired,
    /// 账号被封禁
    Banned,
    /// 额度已用完
    QuotaExhausted,
    /// 需要重新验证（邮箱/手机）
    NeedsVerification,
    /// 密码已变更
    PasswordChanged,
    /// 网络错误（无法确认状态）
    NetworkError,
    /// 未知状态
    Unknown,
}

impl std::fmt::Display for AccountHealthStatus {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Healthy => write!(f, "正常"),
            Self::Expired => write!(f, "已过期"),
            Self::Banned => write!(f, "已封禁"),
            Self::QuotaExhausted => write!(f, "额度用完"),
            Self::NeedsVerification => write!(f, "需验证"),
            Self::PasswordChanged => write!(f, "密码变更"),
            Self::NetworkError => write!(f, "网络错误"),
            Self::Unknown => write!(f, "未知"),
        }
    }
}

// ─── 验证结果 ───

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AccountHealthCheck {
    pub email: String,
    pub provider: String,
    pub status: AccountHealthStatus,
    pub api_key_valid: bool,
    pub quota_remaining: Option<f64>,
    pub quota_total: Option<f64>,
    pub expiry_date: Option<String>,
    pub plan_type: Option<String>,
    pub last_used: Option<String>,
    pub checked_at: String,
    pub error_message: Option<String>,
    pub response_time_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BatchHealthReport {
    pub total_accounts: usize,
    pub healthy_count: usize,
    pub expired_count: usize,
    pub banned_count: usize,
    pub quota_exhausted_count: usize,
    pub error_count: usize,
    pub checks: Vec<AccountHealthCheck>,
    pub scan_duration_ms: u64,
    pub scanned_at: String,
}

// ─── 额度信息 ───

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QuotaInfo {
    pub provider: String,
    pub email: String,
    pub plan: String,
    pub used_requests: Option<u64>,
    pub total_requests: Option<u64>,
    pub remaining_requests: Option<u64>,
    pub used_tokens: Option<u64>,
    pub total_tokens: Option<u64>,
    pub remaining_tokens: Option<u64>,
    pub reset_date: Option<String>,
    pub is_unlimited: bool,
    pub raw_response: Option<serde_json::Value>,
}

// ─── 账号分组 ───

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AccountGroup {
    pub name: String,
    pub provider: String,
    pub accounts: Vec<serde_json::Value>,
    pub created_at: String,
    pub updated_at: String,
    pub description: Option<String>,
    pub auto_rotate: bool,
    pub rotate_interval_hours: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AccountGroupManager {
    pub groups: Vec<AccountGroup>,
    pub storage_path: PathBuf,
}

// ─── 账号统计 ───

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AccountStatistics {
    pub total_accounts: usize,
    pub by_provider: HashMap<String, usize>,
    pub healthy: usize,
    pub expired: usize,
    pub banned: usize,
    pub unknown: usize,
    pub with_quota_info: usize,
    pub without_quota_info: usize,
    pub average_quota_remaining: Option<f64>,
    pub last_check_time: Option<String>,
    pub duplicate_emails: Vec<String>,
    pub oldest_account: Option<String>,
    pub newest_account: Option<String>,
}

// ─── 批量操作 ───

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BatchOperationResult {
    pub operation: String,
    pub total: usize,
    pub success_count: usize,
    pub failure_count: usize,
    pub skipped_count: usize,
    pub results: Vec<SingleOperationResult>,
    pub duration_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SingleOperationResult {
    pub email: String,
    pub provider: String,
    pub success: bool,
    pub message: String,
    pub error: Option<String>,
}

// ─── 账号过滤 ───

#[derive(Debug, Clone, Default)]
pub struct AccountFilter {
    pub provider: Option<String>,
    pub status: Option<AccountHealthStatus>,
    pub has_quota: Option<bool>,
    pub plan_type: Option<String>,
    pub email_pattern: Option<String>,
    pub min_quota_remaining: Option<f64>,
    pub exclude_banned: bool,
    pub exclude_expired: bool,
}

// ─── 核心函数 ───

/// 检查单个账号的健康状态
pub async fn check_account_health(
    client: &reqwest::Client,
    account: &serde_json::Value,
) -> AccountHealthCheck {
    let start = Instant::now();
    let email = account
        .get("email")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let provider = account
        .get("provider")
        .and_then(|v| v.as_str())
        .unwrap_or("unknown")
        .to_string();
    let api_key = account
        .get("api_key")
        .or_else(|| account.get("token"))
        .and_then(|v| v.as_str())
        .unwrap_or("");

    let now = chrono::Local::now().format("%Y-%m-%d %H:%M:%S").to_string();

    if api_key.is_empty() {
        return AccountHealthCheck {
            email,
            provider,
            status: AccountHealthStatus::Unknown,
            api_key_valid: false,
            quota_remaining: None,
            quota_total: None,
            expiry_date: None,
            plan_type: None,
            last_used: None,
            checked_at: now,
            error_message: Some("缺少 API Key 或 Token".to_string()),
            response_time_ms: start.elapsed().as_millis() as u64,
        };
    }

    // 根据 provider 调用不同的验证接口
    let check_result = match provider.as_str() {
        "cursor" => check_cursor_health(client, api_key).await,
        "windsurf" => check_windsurf_health(client, api_key).await,
        "trae" => check_trae_health(client, api_key).await,
        "kiro" => check_kiro_health(client, api_key).await,
        _ => check_generic_health(client, api_key, &provider).await,
    };

    let elapsed = start.elapsed().as_millis() as u64;

    match check_result {
        Ok(health) => AccountHealthCheck {
            email,
            provider,
            checked_at: now,
            response_time_ms: elapsed,
            ..health
        },
        Err(e) => AccountHealthCheck {
            email,
            provider,
            status: AccountHealthStatus::NetworkError,
            api_key_valid: false,
            quota_remaining: None,
            quota_total: None,
            expiry_date: None,
            plan_type: None,
            last_used: None,
            checked_at: now,
            error_message: Some(e),
            response_time_ms: elapsed,
        },
    }
}

/// Cursor 账号健康检查
async fn check_cursor_health(
    client: &reqwest::Client,
    api_key: &str,
) -> Result<AccountHealthCheck, String> {
    let resp = client
        .get("https://api2.cursor.sh/usage")
        .header("Authorization", format!("Bearer {}", api_key))
        .timeout(Duration::from_secs(10))
        .send()
        .await
        .map_err(|e| format!("请求失败: {}", e))?;

    let status_code = resp.status().as_u16();
    let body: serde_json::Value = resp
        .json()
        .await
        .unwrap_or(serde_json::Value::Null);

    let status = match status_code {
        200 => {
            let remaining = body
                .pointer("/requests_remaining")
                .and_then(|v| v.as_f64());
            if let Some(r) = remaining {
                if r <= 0.0 {
                    AccountHealthStatus::QuotaExhausted
                } else {
                    AccountHealthStatus::Healthy
                }
            } else {
                AccountHealthStatus::Healthy
            }
        }
        401 | 403 => AccountHealthStatus::Expired,
        429 => AccountHealthStatus::QuotaExhausted,
        402 => AccountHealthStatus::Banned,
        _ => AccountHealthStatus::Unknown,
    };

    let quota_remaining = body
        .pointer("/requests_remaining")
        .and_then(|v| v.as_f64());
    let quota_total = body
        .pointer("/requests_total")
        .and_then(|v| v.as_f64());
    let plan_type = body
        .pointer("/plan/name")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());
    let expiry_date = body
        .pointer("/plan/expires_at")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());

    Ok(AccountHealthCheck {
        email: String::new(),
        provider: "cursor".to_string(),
        status,
        api_key_valid: status_code == 200,
        quota_remaining,
        quota_total,
        expiry_date,
        plan_type,
        last_used: body
            .pointer("/last_activity")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string()),
        checked_at: String::new(),
        error_message: if status_code != 200 {
            Some(format!("HTTP {}", status_code))
        } else {
            None
        },
        response_time_ms: 0,
    })
}

/// Windsurf 账号健康检查
async fn check_windsurf_health(
    client: &reqwest::Client,
    api_key: &str,
) -> Result<AccountHealthCheck, String> {
    let resp = client
        .get("https://api.windsurf.com/api/v1/usage")
        .header("Authorization", format!("Bearer {}", api_key))
        .timeout(Duration::from_secs(10))
        .send()
        .await
        .map_err(|e| format!("请求失败: {}", e))?;

    let status_code = resp.status().as_u16();
    let body: serde_json::Value = resp
        .json()
        .await
        .unwrap_or(serde_json::Value::Null);

    let status = match status_code {
        200 => AccountHealthStatus::Healthy,
        401 | 403 => AccountHealthStatus::Expired,
        429 => AccountHealthStatus::QuotaExhausted,
        _ => AccountHealthStatus::Unknown,
    };

    let quota_remaining = body
        .pointer("/usage/remaining")
        .and_then(|v| v.as_f64());
    let quota_total = body
        .pointer("/usage/total")
        .and_then(|v| v.as_f64());

    Ok(AccountHealthCheck {
        email: String::new(),
        provider: "windsurf".to_string(),
        status,
        api_key_valid: status_code == 200,
        quota_remaining,
        quota_total,
        expiry_date: None,
        plan_type: body
            .pointer("/subscription/plan")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string()),
        last_used: None,
        checked_at: String::new(),
        error_message: None,
        response_time_ms: 0,
    })
}

/// Trae 账号健康检查
async fn check_trae_health(
    client: &reqwest::Client,
    api_key: &str,
) -> Result<AccountHealthCheck, String> {
    let resp = client
        .get("https://api.trae.ai/v1/account/status")
        .header("Authorization", format!("Bearer {}", api_key))
        .timeout(Duration::from_secs(10))
        .send()
        .await
        .map_err(|e| format!("请求失败: {}", e))?;

    let status_code = resp.status().as_u16();
    let body: serde_json::Value = resp
        .json()
        .await
        .unwrap_or(serde_json::Value::Null);

    let status = match status_code {
        200 => AccountHealthStatus::Healthy,
        401 | 403 => AccountHealthStatus::Expired,
        429 => AccountHealthStatus::QuotaExhausted,
        _ => AccountHealthStatus::Unknown,
    };

    Ok(AccountHealthCheck {
        email: String::new(),
        provider: "trae".to_string(),
        status,
        api_key_valid: status_code == 200,
        quota_remaining: body.pointer("/quota/remaining").and_then(|v| v.as_f64()),
        quota_total: body.pointer("/quota/total").and_then(|v| v.as_f64()),
        expiry_date: None,
        plan_type: None,
        last_used: None,
        checked_at: String::new(),
        error_message: None,
        response_time_ms: 0,
    })
}

/// Kiro 账号健康检查
async fn check_kiro_health(
    client: &reqwest::Client,
    api_key: &str,
) -> Result<AccountHealthCheck, String> {
    let resp = client
        .get("https://api.kiro.dev/v1/account/health")
        .header("Authorization", format!("Bearer {}", api_key))
        .timeout(Duration::from_secs(10))
        .send()
        .await
        .map_err(|e| format!("请求失败: {}", e))?;

    let status_code = resp.status().as_u16();

    let status = match status_code {
        200 => AccountHealthStatus::Healthy,
        401 | 403 => AccountHealthStatus::Expired,
        429 => AccountHealthStatus::QuotaExhausted,
        _ => AccountHealthStatus::Unknown,
    };

    Ok(AccountHealthCheck {
        email: String::new(),
        provider: "kiro".to_string(),
        status,
        api_key_valid: status_code == 200,
        quota_remaining: None,
        quota_total: None,
        expiry_date: None,
        plan_type: None,
        last_used: None,
        checked_at: String::new(),
        error_message: None,
        response_time_ms: 0,
    })
}

/// 通用账号健康检查
async fn check_generic_health(
    _client: &reqwest::Client,
    _api_key: &str,
    _provider: &str,
) -> Result<AccountHealthCheck, String> {
    Ok(AccountHealthCheck {
        email: String::new(),
        provider: _provider.to_string(),
        status: AccountHealthStatus::Unknown,
        api_key_valid: false,
        quota_remaining: None,
        quota_total: None,
        expiry_date: None,
        plan_type: None,
        last_used: None,
        checked_at: String::new(),
        error_message: Some(format!("不支持的 provider: {}", _provider)),
        response_time_ms: 0,
    })
}

/// 批量检查所有账号健康状态
pub async fn batch_check_health(
    client: &reqwest::Client,
    accounts: &[serde_json::Value],
    concurrency: usize,
) -> BatchHealthReport {
    let start = Instant::now();
    let mut checks = Vec::with_capacity(accounts.len());
    let sem = std::sync::Arc::new(tokio::sync::Semaphore::new(concurrency.max(1)));

    let mut tasks = Vec::new();
    for account in accounts {
        let sem = sem.clone();
        let client = client.clone();
        let account = account.clone();
        tasks.push(tokio::spawn(async move {
            let _permit = sem.acquire().await.unwrap();
            check_account_health(&client, &account).await
        }));
    }

    for task in tasks {
        match task.await {
            Ok(check) => checks.push(check),
            Err(e) => checks.push(AccountHealthCheck {
                email: String::new(),
                provider: String::new(),
                status: AccountHealthStatus::NetworkError,
                api_key_valid: false,
                quota_remaining: None,
                quota_total: None,
                expiry_date: None,
                plan_type: None,
                last_used: None,
                checked_at: chrono::Local::now().format("%Y-%m-%d %H:%M:%S").to_string(),
                error_message: Some(format!("任务失败: {}", e)),
                response_time_ms: 0,
            }),
        }
    }

    let healthy_count = checks
        .iter()
        .filter(|c| c.status == AccountHealthStatus::Healthy)
        .count();
    let expired_count = checks
        .iter()
        .filter(|c| c.status == AccountHealthStatus::Expired)
        .count();
    let banned_count = checks
        .iter()
        .filter(|c| c.status == AccountHealthStatus::Banned)
        .count();
    let quota_exhausted_count = checks
        .iter()
        .filter(|c| c.status == AccountHealthStatus::QuotaExhausted)
        .count();
    let error_count = checks
        .iter()
        .filter(|c| {
            c.status == AccountHealthStatus::NetworkError
                || c.status == AccountHealthStatus::Unknown
        })
        .count();

    BatchHealthReport {
        total_accounts: accounts.len(),
        healthy_count,
        expired_count,
        banned_count,
        quota_exhausted_count,
        error_count,
        checks,
        scan_duration_ms: start.elapsed().as_millis() as u64,
        scanned_at: chrono::Local::now().format("%Y-%m-%d %H:%M:%S").to_string(),
    }
}

/// 获取账号额度信息
pub async fn get_quota_info(
    client: &reqwest::Client,
    account: &serde_json::Value,
) -> Result<QuotaInfo, String> {
    let provider = account
        .get("provider")
        .and_then(|v| v.as_str())
        .unwrap_or("unknown")
        .to_string();
    let email = account
        .get("email")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let api_key = account
        .get("api_key")
        .or_else(|| account.get("token"))
        .and_then(|v| v.as_str())
        .ok_or("缺少 API Key")?;

    let health = check_account_health(client, account).await;

    Ok(QuotaInfo {
        provider,
        email,
        plan: health.plan_type.unwrap_or_else(|| "unknown".to_string()),
        used_requests: health.quota_total.and_then(|t| {
            health
                .quota_remaining
                .map(|r| (t - r).max(0.0) as u64)
        }),
        total_requests: health.quota_total.map(|t| t as u64),
        remaining_requests: health.quota_remaining.map(|r| r as u64),
        used_tokens: None,
        total_tokens: None,
        remaining_tokens: None,
        reset_date: health.expiry_date,
        is_unlimited: false,
        raw_response: None,
    })
}

/// 按条件过滤账号
pub fn filter_accounts(
    accounts: &[serde_json::Value],
    filter: &AccountFilter,
) -> Vec<serde_json::Value> {
    accounts
        .iter()
        .filter(|a| {
            // provider 过滤
            if let Some(ref p) = filter.provider {
                let acct_provider = a
                    .get("provider")
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                if acct_provider != p.as_str() {
                    return false;
                }
            }

            // 邮箱模式过滤
            if let Some(ref pattern) = filter.email_pattern {
                let email = a.get("email").and_then(|v| v.as_str()).unwrap_or("");
                if !email.contains(pattern.as_str()) {
                    return false;
                }
            }

            // 排除封禁
            if filter.exclude_banned {
                let status = a
                    .get("health_status")
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                if status == "banned" {
                    return false;
                }
            }

            // 排除过期
            if filter.exclude_expired {
                let status = a
                    .get("health_status")
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                if status == "expired" {
                    return false;
                }
            }

            // 额度过滤
            if let Some(has_quota) = filter.has_quota {
                let has = a.get("quota_remaining").is_some();
                if has != has_quota {
                    return false;
                }
            }

            if let Some(min_quota) = filter.min_quota_remaining {
                let remaining = a
                    .get("quota_remaining")
                    .and_then(|v| v.as_f64())
                    .unwrap_or(0.0);
                if remaining < min_quota {
                    return false;
                }
            }

            true
        })
        .cloned()
        .collect()
}

/// 查找重复邮箱
pub fn find_duplicate_emails(accounts: &[serde_json::Value]) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut duplicates = Vec::new();

    for account in accounts {
        if let Some(email) = account.get("email").and_then(|v| v.as_str()) {
            let email_lower = email.to_lowercase();
            if !seen.insert(email_lower.clone()) {
                if !duplicates.contains(&email_lower) {
                    duplicates.push(email_lower);
                }
            }
        }
    }

    duplicates
}

/// 去重（保留最新的）
pub fn deduplicate_accounts(accounts: &mut Vec<serde_json::Value>) -> usize {
    let before = accounts.len();
    let mut seen = HashSet::new();
    let mut unique = Vec::new();

    // 从后往前遍历，保留最后出现的
    for account in accounts.drain(..).rev() {
        let key = account
            .get("email")
            .and_then(|v| v.as_str())
            .map(|s| s.to_lowercase())
            .unwrap_or_default();

        let provider = account
            .get("provider")
            .and_then(|v| v.as_str())
            .unwrap_or("unknown");

        let dedup_key = format!("{}:{}", provider, key);

        if seen.insert(dedup_key) {
            unique.push(account);
        }
    }

    unique.reverse();
    *accounts = unique;
    before - accounts.len()
}

/// 计算账号统计信息
pub fn compute_account_statistics(accounts: &[serde_json::Value]) -> AccountStatistics {
    let mut by_provider: HashMap<String, usize> = HashMap::new();
    let mut healthy = 0;
    let mut expired = 0;
    let mut banned = 0;
    let mut with_quota = 0;
    let mut quota_sum = 0.0;
    let mut quota_count = 0;
    let mut oldest: Option<String> = None;
    let mut newest: Option<String> = None;

    for account in accounts {
        // 按 provider 统计
        let provider = account
            .get("provider")
            .and_then(|v| v.as_str())
            .unwrap_or("unknown")
            .to_string();
        *by_provider.entry(provider).or_insert(0) += 1;

        // 健康状态统计
        let status = account
            .get("health_status")
            .and_then(|v| v.as_str())
            .unwrap_or("unknown");
        match status {
            "healthy" => healthy += 1,
            "expired" => expired += 1,
            "banned" => banned += 1,
            _ => {}
        }

        // 额度统计
        if let Some(quota) = account.get("quota_remaining").and_then(|v| v.as_f64()) {
            with_quota += 1;
            quota_sum += quota;
            quota_count += 1;
        }

        // 创建时间
        if let Some(created) = account
            .get("created_at")
            .and_then(|v| v.as_str())
        {
            match &oldest {
                None => oldest = Some(created.to_string()),
                Some(ref old) => {
                    if created < old.as_str() {
                        oldest = Some(created.to_string());
                    }
                }
            }
            match &newest {
                None => newest = Some(created.to_string()),
                Some(ref new) => {
                    if created > new.as_str() {
                        newest = Some(created.to_string());
                    }
                }
            }
        }
    }

    let duplicate_emails = find_duplicate_emails(accounts);
    let average_quota = if quota_count > 0 {
        Some(quota_sum / quota_count as f64)
    } else {
        None
    };

    AccountStatistics {
        total_accounts: accounts.len(),
        by_provider,
        healthy,
        expired,
        banned,
        unknown: accounts.len() - healthy - expired - banned,
        with_quota_info: with_quota,
        without_quota_info: accounts.len() - with_quota,
        average_quota_remaining: average_quota,
        last_check_time: Some(
            chrono::Local::now().format("%Y-%m-%d %H:%M:%S").to_string(),
        ),
        duplicate_emails,
        oldest_account: oldest,
        newest_account: newest,
    }
}

/// 批量刷新账号额度
pub async fn batch_refresh_quota(
    client: &reqwest::Client,
    accounts: &[serde_json::Value],
    concurrency: usize,
) -> BatchOperationResult {
    let start = Instant::now();
    let sem = std::sync::Arc::new(tokio::sync::Semaphore::new(concurrency.max(1)));
    let mut tasks = Vec::new();

    for account in accounts {
        let sem = sem.clone();
        let client = client.clone();
        let account = account.clone();
        tasks.push(tokio::spawn(async move {
            let _permit = sem.acquire().await.unwrap();
            let email = account
                .get("email")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let provider = account
                .get("provider")
                .and_then(|v| v.as_str())
                .unwrap_or("unknown")
                .to_string();

            match get_quota_info(&client, &account).await {
                Ok(info) => SingleOperationResult {
                    email,
                    provider,
                    success: true,
                    message: format!(
                        "剩余额度: {}",
                        info.remaining_requests
                            .map(|r| r.to_string())
                            .unwrap_or_else(|| "未知".to_string())
                    ),
                    error: None,
                },
                Err(e) => SingleOperationResult {
                    email,
                    provider,
                    success: false,
                    message: "额度刷新失败".to_string(),
                    error: Some(e),
                },
            }
        }));
    }

    let mut results = Vec::new();
    let mut success_count = 0;
    let mut failure_count = 0;

    for task in tasks {
        match task.await {
            Ok(result) => {
                if result.success {
                    success_count += 1;
                } else {
                    failure_count += 1;
                }
                results.push(result);
            }
            Err(e) => {
                failure_count += 1;
                results.push(SingleOperationResult {
                    email: String::new(),
                    provider: String::new(),
                    success: false,
                    message: "任务异常".to_string(),
                    error: Some(e.to_string()),
                });
            }
        }
    }

    BatchOperationResult {
        operation: "batch_refresh_quota".to_string(),
        total: accounts.len(),
        success_count,
        failure_count,
        skipped_count: 0,
        results,
        duration_ms: start.elapsed().as_millis() as u64,
    }
}

/// 账号分组管理器
impl AccountGroupManager {
    pub fn new(storage_path: &Path) -> Self {
        Self {
            groups: Vec::new(),
            storage_path: storage_path.to_path_buf(),
        }
    }

    pub fn load(&mut self) -> Result<(), String> {
        if self.storage_path.exists() {
            let data = std::fs::read_to_string(&self.storage_path)
                .map_err(|e| format!("读取分组文件失败: {}", e))?;
            let loaded: Vec<AccountGroup> = serde_json::from_str(&data)
                .map_err(|e| format!("解析分组数据失败: {}", e))?;
            self.groups = loaded;
        }
        Ok(())
    }

    pub fn save(&self) -> Result<(), String> {
        if let Some(parent) = self.storage_path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("创建目录失败: {}", e))?;
        }
        let data = serde_json::to_string_pretty(&self.groups)
            .map_err(|e| format!("序列化分组数据失败: {}", e))?;
        std::fs::write(&self.storage_path, data)
            .map_err(|e| format!("写入分组文件失败: {}", e))?;
        Ok(())
    }

    pub fn create_group(
        &mut self,
        name: &str,
        provider: &str,
        description: Option<&str>,
    ) -> Result<usize, String> {
        if self.groups.iter().any(|g| g.name == name) {
            return Err(format!("分组 '{}' 已存在", name));
        }
        let now = chrono::Local::now().format("%Y-%m-%d %H:%M:%S").to_string();
        let group = AccountGroup {
            name: name.to_string(),
            provider: provider.to_string(),
            accounts: Vec::new(),
            created_at: now.clone(),
            updated_at: now,
            description: description.map(|s| s.to_string()),
            auto_rotate: false,
            rotate_interval_hours: None,
        };
        self.groups.push(group);
        self.save()?;
        Ok(self.groups.len() - 1)
    }

    pub fn add_account_to_group(
        &mut self,
        group_name: &str,
        account: serde_json::Value,
    ) -> Result<(), String> {
        let group = self
            .groups
            .iter_mut()
            .find(|g| g.name == group_name)
            .ok_or_else(|| format!("分组 '{}' 不存在", group_name))?;
        group.accounts.push(account);
        group.updated_at = chrono::Local::now().format("%Y-%m-%d %H:%M:%S").to_string();
        self.save()
    }

    pub fn remove_account_from_group(
        &mut self,
        group_name: &str,
        email: &str,
    ) -> Result<bool, String> {
        let group = self
            .groups
            .iter_mut()
            .find(|g| g.name == group_name)
            .ok_or_else(|| format!("分组 '{}' 不存在", group_name))?;
        let before = group.accounts.len();
        group.accounts.retain(|a| {
            a.get("email")
                .and_then(|v| v.as_str())
                .map(|e| e != email)
                .unwrap_or(true)
        });
        let removed = group.accounts.len() < before;
        if removed {
            group.updated_at = chrono::Local::now().format("%Y-%m-%d %H:%M:%S").to_string();
            self.save()?;
        }
        Ok(removed)
    }

    pub fn delete_group(&mut self, name: &str) -> Result<bool, String> {
        let before = self.groups.len();
        self.groups.retain(|g| g.name != name);
        let deleted = self.groups.len() < before;
        if deleted {
            self.save()?;
        }
        Ok(deleted)
    }

    pub fn get_group(&self, name: &str) -> Option<&AccountGroup> {
        self.groups.iter().find(|g| g.name == name)
    }

    pub fn list_groups(&self) -> Vec<&AccountGroup> {
        self.groups.iter().collect()
    }

    pub fn enable_auto_rotate(
        &mut self,
        group_name: &str,
        interval_hours: u32,
    ) -> Result<(), String> {
        let group = self
            .groups
            .iter_mut()
            .find(|g| g.name == group_name)
            .ok_or_else(|| format!("分组 '{}' 不存在", group_name))?;
        group.auto_rotate = true;
        group.rotate_interval_hours = Some(interval_hours);
        group.updated_at = chrono::Local::now().format("%Y-%m-%d %H:%M:%S").to_string();
        self.save()
    }

    pub fn get_next_rotate_account(&mut self, group_name: &str) -> Option<serde_json::Value> {
        let group = self.groups.iter().find(|g| g.name == group_name)?;
        if !group.auto_rotate || group.accounts.is_empty() {
            return None;
        }
        // 找到上次使用时间最早的账号
        let mut oldest_idx = 0;
        let mut oldest_time = String::new();
        for (i, acct) in group.accounts.iter().enumerate() {
            let last_used = acct
                .get("last_rotated")
                .and_then(|v| v.as_str())
                .unwrap_or("1970-01-01 00:00:00");
            if oldest_time.is_empty() || last_used < oldest_time.as_str() {
                oldest_time = last_used.to_string();
                oldest_idx = i;
            }
        }
        group.accounts.get(oldest_idx).cloned()
    }
}

/// 验证 API Key 格式是否合法
pub fn validate_api_key_format(api_key: &str, provider: &str) -> (bool, String) {
    if api_key.is_empty() {
        return (false, "API Key 为空".to_string());
    }

    match provider {
        "cursor" => {
            // Cursor API Key 通常是 JWT 格式 (xxx.yyy.zzz)
            if api_key.matches('.').count() == 2 && api_key.len() > 50 {
                (true, "格式正确 (JWT)".to_string())
            } else if api_key.starts_with("cs-") && api_key.len() > 20 {
                (true, "格式正确 (cs- prefix)".to_string())
            } else {
                (false, "格式可能不正确".to_string())
            }
        }
        "windsurf" => {
            // Windsurf API Key 通常是 base64 编码
            if api_key.len() >= 32 && api_key.chars().all(|c| c.is_alphanumeric() || c == '-' || c == '_') {
                (true, "格式正确".to_string())
            } else {
                (false, "格式可能不正确".to_string())
            }
        }
        "trae" | "kiro" => {
            if api_key.len() >= 20 {
                (true, "格式正确".to_string())
            } else {
                (false, "格式可能不正确 (长度不足)".to_string())
            }
        }
        _ => {
            if api_key.len() >= 10 {
                (true, "格式基本正确".to_string())
            } else {
                (false, "API Key 过短".to_string())
            }
        }
    }
}

/// 验证邮箱格式
pub fn validate_email_format(email: &str) -> (bool, String) {
    if email.is_empty() {
        return (false, "邮箱为空".to_string());
    }

    let parts: Vec<&str> = email.split('@').collect();
    if parts.len() != 2 {
        return (false, "缺少 @ 符号".to_string());
    }

    let local = parts[0];
    let domain = parts[1];

    if local.is_empty() {
        return (false, "用户名部分为空".to_string());
    }

    if domain.is_empty() {
        return (false, "域名部分为空".to_string());
    }

    if !domain.contains('.') {
        return (false, "域名缺少顶级域".to_string());
    }

    if local.len() > 64 {
        return (false, "用户名部分过长 (>64)".to_string());
    }

    if email.len() > 254 {
        return (false, "邮箱总长度过长 (>254)".to_string());
    }

    (true, "格式正确".to_string())
}

/// 批量验证账号格式（不联网）
pub fn batch_validate_format(
    accounts: &[serde_json::Value],
) -> Vec<(String, bool, String)> {
    accounts
        .iter()
        .map(|a| {
            let email = a
                .get("email")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let provider = a
                .get("provider")
                .and_then(|v| v.as_str())
                .unwrap_or("unknown")
                .to_string();
            let api_key = a
                .get("api_key")
                .or_else(|| a.get("token"))
                .and_then(|v| v.as_str())
                .unwrap_or("");

            let (email_ok, email_msg) = validate_email_format(&email);
            if !email_ok {
                return (email, false, format!("邮箱无效: {}", email_msg));
            }

            let (key_ok, key_msg) = validate_api_key_format(api_key, &provider);
            if !key_ok {
                return (email, false, format!("API Key 无效: {}", key_msg));
            }

            (email, true, "格式验证通过".to_string())
        })
        .collect()
}

/// 合并账号列表（去重 + 保留最新）
pub fn merge_account_lists(
    existing: &mut Vec<serde_json::Value>,
    incoming: &[serde_json::Value],
) -> (usize, usize) {
    let mut added = 0;
    let mut updated = 0;

    for new_acct in incoming {
        let email = new_acct
            .get("email")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_lowercase();
        let provider = new_acct
            .get("provider")
            .and_then(|v| v.as_str())
            .unwrap_or("unknown");

        // 查找是否已存在
        let existing_idx = existing.iter().position(|e| {
            let e_email = e
                .get("email")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_lowercase();
            let e_provider = e
                .get("provider")
                .and_then(|v| v.as_str())
                .unwrap_or("unknown");
            e_email == email && e_provider == provider
        });

        match existing_idx {
            Some(idx) => {
                // 更新已有账号
                existing[idx] = new_acct.clone();
                updated += 1;
            }
            None => {
                // 添加新账号
                existing.push(new_acct.clone());
                added += 1;
            }
        }
    }

    (added, updated)
}

/// 导出账号健康报告为 Markdown
pub fn export_health_report_markdown(report: &BatchHealthReport) -> String {
    let mut md = String::new();
    md.push_str("# 账号健康报告\n\n");
    md.push_str(&format!("**扫描时间**: {}\n\n", report.scanned_at));
    md.push_str(&format!("**扫描耗时**: {}ms\n\n", report.scan_duration_ms));

    md.push_str("## 概览\n\n");
    md.push_str(&format!("| 指标 | 数量 |\n"));
    md.push_str(&format!("|------|------|\n"));
    md.push_str(&format!("| 总账号数 | {} |\n", report.total_accounts));
    md.push_str(&format!("| 正常 | {} |\n", report.healthy_count));
    md.push_str(&format!("| 已过期 | {} |\n", report.expired_count));
    md.push_str(&format!("| 已封禁 | {} |\n", report.banned_count));
    md.push_str(&format!("| 额度用完 | {} |\n", report.quota_exhausted_count));
    md.push_str(&format!("| 错误 | {} |\n", report.error_count));

    md.push_str("\n## 详细列表\n\n");
    md.push_str("| 邮箱 | Provider | 状态 | API Key | 剩余额度 | 响应时间 |\n");
    md.push_str("|------|----------|------|---------|----------|----------|\n");

    for check in &report.checks {
        let quota_str = check
            .quota_remaining
            .map(|q| format!("{:.0}", q))
            .unwrap_or_else(|| "-".to_string());
        md.push_str(&format!(
            "| {} | {} | {} | {} | {} | {}ms |\n",
            check.email,
            check.provider,
            check.status,
            if check.api_key_valid { "有效" } else { "无效" },
            quota_str,
            check.response_time_ms
        ));
    }

    md
}

/// 导出账号健康报告为 JSON
pub fn export_health_report_json(report: &BatchHealthReport) -> Result<String, String> {
    serde_json::to_string_pretty(report).map_err(|e| format!("序列化失败: {}", e))
}

/// 导出账号健康报告为 CSV
pub fn export_health_report_csv(report: &BatchHealthReport) -> String {
    let mut csv = String::new();
    csv.push_str("email,provider,status,api_key_valid,quota_remaining,quota_total,plan,response_ms,error\n");

    for check in &report.checks {
        let error = check
            .error_message
            .as_deref()
            .unwrap_or("")
            .replace('"', "\"\"");
        csv.push_str(&format!(
            "\"{}\",\"{}\",\"{}\",\"{}\",\"{}\",\"{}\",\"{}\",\"{}\",\"{}\"\n",
            check.email,
            check.provider,
            check.status,
            check.api_key_valid,
            check
                .quota_remaining
                .map(|q| q.to_string())
                .unwrap_or_default(),
            check
                .quota_total
                .map(|q| q.to_string())
                .unwrap_or_default(),
            check.plan_type.as_deref().unwrap_or(""),
            check.response_time_ms,
            error
        ));
    }

    csv
}
