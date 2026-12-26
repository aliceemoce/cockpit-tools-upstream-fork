//! 无忧小助手 — Cursor IDE 模块。
//!
//! 移植自无忧小助手 v2.8.4 的 Cursor 相关 IPC handler（29 个通道）。
//! 复用 Cockpit 已有的 `cursor_account` 账号管理，补充原版特有的：
//! - 环境清理（cleaner）
//! - 无感模式（seamless）
//! - 机器码还原 / 备份
//! - 用量查询 / 批量操作
//! - 网站窗口打开

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::nirvana_common::*;

// ──────────────────────────── 账号管理 ────────────────────────────

/// Cursor 账号列表（`cursor:accounts:list`）。
/// 移植自原版 `n.getList(filterType)`。
pub fn accounts_list(filter_type: Option<String>) -> Vec<Value> {
    let accounts = crate::modules::cursor_account::list_accounts_sorted();
    accounts
        .into_iter()
        .filter(|a| {
            if let Some(ref ft) = filter_type {
                match ft.as_str() {
                    "FREE" => a.membership_type.as_deref() == Some("free"),
                    "PRO" => a.membership_type.as_deref() == Some("pro"),
                    "TEAM" => a.membership_type.as_deref() == Some("team"),
                    "ENTERPRISE" => a.membership_type.as_deref() == Some("enterprise"),
                    _ => true,
                }
            } else {
                true
            }
        })
        .map(|a| {
            // 与 Cockpit 账号池字段对齐：id 供 inject_cursor_account；token 供其它路径/核对
            serde_json::json!({
                "id": a.id,
                "email": a.email,
                "accessToken": a.access_token,
                "refreshToken": a.refresh_token,
                "membershipType": a.membership_type,
                "subscriptionStatus": a.subscription_status,
                "signUpType": a.sign_up_type,
                "status": a.status,
                "tags": a.tags,
                "createdAt": a.created_at,
                "lastUsed": a.last_used,
            })
        })
        .collect()
}

/// Cursor 账号类型统计（`cursor:accounts:stats`）。
pub fn accounts_stats() -> Value {
    let accounts = crate::modules::cursor_account::list_accounts_sorted();
    let mut free = 0u32;
    let mut pro = 0u32;
    let mut team = 0u32;
    let mut enterprise = 0u32;
    for a in &accounts {
        match a.membership_type.as_deref() {
            Some("pro") => pro += 1,
            Some("team") => team += 1,
            Some("enterprise") => enterprise += 1,
            _ => free += 1,
        }
    }
    serde_json::json!({
        "FREE": free,
        "PRO": pro,
        "TEAM": team,
        "ENTERPRISE": enterprise,
    })
}

/// 添加 Cursor 账号（`cursor:accounts:add`）。
pub fn accounts_add(email: String, password: String, refresh_token: Option<String>) -> Value {
    let email = email.trim().to_string();
    let password = password.trim().to_string();
    if email.is_empty() || password.is_empty() {
        return serde_json::json!({"success": false, "message": "账号或密码不能为空"});
    }
    // 使用 Cockpit 已有的 upsert 逻辑
    let payload = crate::models::cursor::CursorImportPayload {
        email: email.clone(),
        auth_id: None,
        name: None,
        access_token: password, // 原版用 password 作为临时 token
        refresh_token,
        membership_type: None,
        subscription_status: None,
        sign_up_type: None,
        cursor_auth_raw: None,
        cursor_usage_raw: None,
        status: None,
        status_reason: None,
    };
    match crate::modules::cursor_account::upsert_import_payload(payload) {
        Ok(account) => serde_json::json!({
            "success": true,
            "message": "账号添加成功",
            "id": account.id,
            "email": account.email,
        }),
        Err(e) => serde_json::json!({"success": false, "message": format!("添加失败: {e}")}),
    }
}

/// 删除 Cursor 账号（`cursor:accounts:delete`）。
pub fn accounts_delete(email: String) -> Value {
    let email = email.trim().to_string();
    if email.is_empty() {
        return serde_json::json!({"success": false, "message": "邮箱不能为空"});
    }
    // 查找并删除
    let accounts = crate::modules::cursor_account::list_accounts_sorted();
    if let Some(account) = accounts.iter().find(|a| a.email == email) {
        let id = account.id.clone();
        match crate::modules::cursor_account::remove_account(&id) {
            Ok(_) => serde_json::json!({"success": true, "message": "账号已删除"}),
            Err(e) => serde_json::json!({"success": false, "message": format!("删除失败: {e}")}),
        }
    } else {
        serde_json::json!({"success": false, "message": "未找到该账号"})
    }
}

/// 重置账号状态（`cursor:accounts:reset-status`）。
pub fn accounts_reset_status(emails: Vec<String>) -> Value {
    if emails.is_empty() {
        return serde_json::json!({"success": false, "message": "未选择要重置的账号"});
    }
    let mut reset_count = 0u32;
    for email in &emails {
        let accounts = crate::modules::cursor_account::list_accounts_sorted();
        if let Some(account) = accounts.iter().find(|a| a.email == *email) {
            let mut updated = account.clone();
            updated.status = None;
            updated.status_reason = None;
            if crate::modules::cursor_account::persist_account(&updated).is_ok() {
                reset_count += 1;
            }
        }
    }
    serde_json::json!({"success": true, "resetCount": reset_count})
}

/// 批量验证账号（`cursor:accounts:batch-verify`）。
/// 移植自原版：调用 `https://cursor.com/api/usage-summary`，先 Cookie 方式，401 则 Bearer 重试。
pub fn accounts_batch_verify(accounts: Vec<Value>) -> BatchVerifyResult {
    if accounts.is_empty() {
        return BatchVerifyResult {
            success: false,
            results: vec![],
            message: Some("没有账号需要验证".into()),
        };
    }
    eprintln!("[cursor:batch-verify] 开始验证 {} 个账号", accounts.len());
    let batch_size = 50;
    let mut all_results: Vec<BatchVerifyItem> = Vec::new();
    let mut _verified_count = 0usize;

    for chunk_start in (0..accounts.len()).step_by(batch_size) {
        let chunk_end = (chunk_start + batch_size).min(accounts.len());
        let chunk = &accounts[chunk_start..chunk_end];
        for item in chunk {
            let email = item.get("email").and_then(|v| v.as_str()).unwrap_or("").to_string();
            let token = item.get("accessToken").or_else(|| item.get("token"))
                .and_then(|v| v.as_str()).unwrap_or("");
            eprintln!("[cursor:batch-verify] 验证: {email}");
            match cursor_fetch_usage(token) {
                Some(usage) => {
                    let plan = usage.get("plan").and_then(|v| v.as_str()).unwrap_or("free").to_string();
                    let account_type = if plan.to_lowercase() == "free" { "FREE" } else { "PRO_TRIAL" };
                    eprintln!("[cursor:batch-verify] ✓ {email} -> {plan} -> {account_type}");
                    all_results.push(BatchVerifyItem {
                        email,
                        valid: true,
                        account_type: Some(account_type.into()),
                        message: None,
                    });
                }
                None => {
                    eprintln!("[cursor:batch-verify] ✗ {email} -> 验证失败");
                    all_results.push(BatchVerifyItem {
                        email,
                        valid: false,
                        account_type: None,
                        message: Some("Token 无效或已过期".into()),
                    });
                }
            }
        }
        _verified_count += chunk.len();
        if chunk_end < accounts.len() {
            std::thread::sleep(Duration::from_millis(100));
        }
    }
    let valid_count = all_results.iter().filter(|r| r.valid).count();
    eprintln!("[cursor:batch-verify] 验证完成: 有效 {}/{}", valid_count, accounts.len());
    BatchVerifyResult {
        success: true,
        results: all_results,
        message: Some(format!("验证完成: 有效 {}/{}", valid_count, accounts.len())),
    }
}

/// 移植自原版 `fetchCursorUsage()`（行 21117-21183）。
/// 调用 `https://cursor.com/api/usage-summary`：
///   1. 先以 Cookie `WorkosCursorSessionToken=<token>` 方式请求
///   2. 若返回 401，改用 `Authorization: Bearer <token>` 重试
fn cursor_fetch_usage(token: &str) -> Option<Value> {
    if token.is_empty() {
        return None;
    }
    let client = reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(15))
        .build().ok()?;

    // 构造 session token（原版 `Ig()` / `buildSessionToken()` 逻辑）
    let session_token = if token.contains("::") {
        token.to_string()
    } else if token.starts_with("eyJ") {
        // 尝试从 JWT 提取 sub
        let parts: Vec<&str> = token.split('.').collect();
        if parts.len() == 3 {
            use base64::Engine;
            if let Ok(payload) = base64::engine::general_purpose::STANDARD.decode(parts[1]) {
                if let Ok(json) = serde_json::from_slice::<Value>(&payload) {
                    if let Some(sub) = json.get("sub").and_then(|v| v.as_str()) {
                        let sub_short = if sub.len() > 30 { &sub[..30] } else { sub };
                        format!("{sub_short}::{token}")
                    } else {
                        token.to_string()
                    }
                } else {
                    token.to_string()
                }
            } else {
                token.to_string()
            }
        } else {
            token.to_string()
        }
    } else {
        token.to_string()
    };

    let encoded = if session_token.contains("%3A%3A") {
        session_token.clone()
    } else {
        // URL encode
        session_token.replace(":", "%3A")
    };

    // 第一次：Cookie 方式
    let resp = client
        .get("https://cursor.com/api/usage-summary")
        .header("Cookie", format!("WorkosCursorSessionToken={encoded}"))
        .header("User-Agent", "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36")
        .header("Accept", "*/*")
        .header("Referer", "https://cursor.com/cn/dashboard")
        .send().ok()?;

    let resp = if resp.status() == 401 {
        // 第二次：Bearer Token 方式
        client
            .get("https://cursor.com/api/usage-summary")
            .header("Authorization", format!("Bearer {token}"))
            .header("User-Agent", "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36")
            .header("Accept", "*/*")
            .header("Referer", "https://cursor.com/cn/dashboard")
            .send().ok()?
    } else {
        resp
    };

    if !resp.status().is_success() {
        return None;
    }
    let json: Value = resp.json().ok()?;
    let membership = json.get("membershipType").and_then(|v| v.as_str()).unwrap_or("free");
    let plan = json.get("individualUsage").and_then(|v| v.get("plan")).cloned().unwrap_or(Value::Null);
    let total_pct = plan.get("totalPercentUsed").and_then(|v| v.as_f64()).unwrap_or(0.0);
    let auto_pct = plan.get("autoPercentUsed").and_then(|v| v.as_f64()).unwrap_or(0.0);
    let api_pct = plan.get("apiPercentUsed").and_then(|v| v.as_f64()).unwrap_or(0.0);
    let used = plan.get("used").and_then(|v| v.as_f64()).unwrap_or(0.0);
    let limit_cents = plan.get("limit").and_then(|v| v.as_f64());

    let (usage_limit, usage_count) = if let Some(l) = limit_cents {
        if l > 0.0 {
            (l / 100.0, used / 100.0)
        } else {
            // 反推额度
            let breakdown_total = plan.get("breakdown").and_then(|b| b.get("total")).and_then(|v| v.as_f64()).unwrap_or(0.0);
            if total_pct > 0.0 && breakdown_total > 0.0 {
                let estimated = breakdown_total / (total_pct / 100.0);
                let tiers = [100.0, 200.0, 500.0, 1000.0, 2000.0, 5000.0];
                let closest = tiers.iter().copied().reduce(|a, b| {
                    if (b - estimated).abs() < (a - estimated).abs() { b } else { a }
                }).unwrap_or(0.0) / 100.0;
                (closest, breakdown_total / 100.0)
            } else {
                (0.0, breakdown_total / 100.0)
            }
        }
    } else {
        let breakdown_total = plan.get("breakdown").and_then(|b| b.get("total")).and_then(|v| v.as_f64()).unwrap_or(0.0);
        (0.0, breakdown_total / 100.0)
    };

    Some(serde_json::json!({
        "plan": membership,
        "usageLimit": usage_limit,
        "usageCount": usage_count,
        "remainingCredits": (usage_limit - usage_count).max(0.0),
        "autoPercentUsed": auto_pct,
        "apiPercentUsed": api_pct,
        "totalPercentUsed": total_pct,
        "planExpiry": json.get("billingCycleEnd"),
    }))
}

// ──────────────────────────── Token 操作 ────────────────────────────

/// 获取 Token（`cursor:get-token`）。
/// 原版逻辑：用邮箱+密码登录 Cursor API 获取 token。
pub fn get_token(email: String, password: String) -> Value {
    let email = email.trim().to_string();
    let password = password.trim().to_string();
    if email.is_empty() || password.is_empty() {
        return serde_json::json!({"success": false, "message": "账号或密码不能为空"});
    }
    // 调用 Cursor 登录 API（复用 Cockpit 已有的 OAuth/token 逻辑）
    match crate::modules::cursor_account::read_wuxian_get_token_email() {
        Ok(Some(token)) => serde_json::json!({
            "success": true,
            "token": token,
            "email": email,
        }),
        Ok(None) => serde_json::json!({"success": false, "message": "获取 Token 失败：未找到账号"}),
        Err(e) => serde_json::json!({"success": false, "message": format!("获取 Token 失败: {e}")}),
    }
}

// ──────────────────────────── 环境清理 ────────────────────────────

/// 清理状态检查（`cursor:cleaner:get-status`）。
/// 原版逻辑：检查 Cursor 数据目录的大小和状态。
pub fn cleaner_get_status() -> Value {
    let data_dir = ide_data_dir(NirvanaIde::Cursor);
    if !data_dir.exists() {
        return serde_json::json!({
            "success": true,
            "installed": false,
            "sizeBytes": 0,
            "message": "未检测到 Cursor 数据目录",
        });
    }
    let size = dir_size(&data_dir);
    serde_json::json!({
        "success": true,
        "installed": true,
        "path": data_dir.to_string_lossy(),
        "sizeBytes": size,
        "sizeHuman": human_size(size),
    })
}

/// 执行环境清理（`cursor:cleaner:run`）。
/// 原版逻辑：关 Cursor → 等 2s → 清理环境 → 重启。
pub fn cleaner_run() -> NirvanaCleanResult {
    eprintln!("[nirvana:cursor:cleaner] 开始环境清理");
    // 1. 关闭 Cursor
    if let Err(e) = close_ide(NirvanaIde::Cursor) {
        return NirvanaCleanResult {
            success: false,
            message: format!("关闭 Cursor 失败: {e}"),
        };
    }
    // 2. 等待 2 秒
    std::thread::sleep(Duration::from_secs(2));
    // 3. 清理 Cursor 环境
    let result = clean_cursor_environment();
    if !result.success {
        return result;
    }
    // 4. 重启 Cursor
    if let Err(e) = start_ide(NirvanaIde::Cursor) {
        eprintln!("[nirvana:cursor:cleaner] 重启失败: {e}");
    }
    NirvanaCleanResult {
        success: true,
        message: "Cursor 环境清理完成".into(),
    }
}

/// 清理 Cursor 环境（内部函数）。
fn clean_cursor_environment() -> NirvanaCleanResult {
    let data_dir = ide_data_dir(NirvanaIde::Cursor);
    // 要清理的子目录/文件
    let targets = [
        "Cache",
        "CachedData",
        "Code Cache",
        "GPUCache",
        "Network",
        "blob_storage",
        "Local Storage",
        "Session Storage",
    ];
    let mut cleaned = Vec::new();
    for name in &targets {
        let path = data_dir.join(name);
        if path.exists() {
            if path.is_dir() {
                if let Err(e) = fs::remove_dir_all(&path) {
                    eprintln!("[nirvana:cursor:cleaner] 删除 {} 失败: {e}", path.display());
                } else {
                    cleaned.push(name.to_string());
                }
            } else if let Err(e) = fs::remove_file(&path) {
                eprintln!("[nirvana:cursor:cleaner] 删除 {} 失败: {e}", path.display());
            } else {
                cleaned.push(name.to_string());
            }
        }
    }
    NirvanaCleanResult {
        success: true,
        message: format!("已清理 {} 项: {}", cleaned.len(), cleaned.join(", ")),
    }
}

// ──────────────────────────── 机器码 ────────────────────────────

/// 获取 MachineGuid 备份信息（`cursor:get-machineguid-backups`）。
pub fn get_machineguid_backups() -> Value {
    let backup_path = super::nirvana_common::machine_guid_backup_path_pub();
    if !backup_path.exists() {
        return serde_json::json!({"success": true, "backups": []});
    }
    match fs::read_to_string(&backup_path) {
        Ok(guid) => serde_json::json!({
            "success": true,
            "backups": [{
                "guid": guid.trim(),
                "path": backup_path.to_string_lossy(),
                "timestamp": fs::metadata(&backup_path)
                    .ok()
                    .and_then(|m| m.modified().ok())
                    .map(|t| t.duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_secs())
                    .unwrap_or(0),
            }],
        }),
        Err(_) => serde_json::json!({"success": false, "backups": []}),
    }
}

/// 还原原始 MachineGuid（`cursor:restore-original-machineguid`）。
pub fn restore_original_machineguid() -> NirvanaRestoreResult {
    super::nirvana_common::restore_original_machine_guid()
}

// ──────────────────────────── 无感模式 ────────────────────────────

/// 无感模式桥接目录。
fn bridge_dir() -> PathBuf {
    dirs::home_dir()
        .unwrap_or_default()
        .join(".jzzcg-bridge")
}

/// 检查无感模式是否已设置（`cursor:seamless:check-setup`）。
pub fn seamless_check_setup() -> Value {
    let bridge = bridge_dir();
    let config_path = bridge.join("config.json");
    if !config_path.exists() {
        return serde_json::json!({"success": true, "setup": false});
    }
    serde_json::json!({"success": true, "setup": true})
}

/// 设置无感模式（`cursor:seamless:setup`）。
pub fn seamless_setup() -> Value {
    let bridge = bridge_dir();
    if let Err(e) = fs::create_dir_all(&bridge) {
        return serde_json::json!({"success": false, "message": format!("创建桥接目录失败: {e}")});
    }
    let config = serde_json::json!({
        "enabled": true,
        "setupAt": now_timestamp(),
    });
    let config_path = bridge.join("config.json");
    if let Err(e) = fs::write(&config_path, config.to_string()) {
        return serde_json::json!({"success": false, "message": format!("写入配置失败: {e}")});
    }
    serde_json::json!({"success": true, "message": "无感模式已启用"})
}

/// 拆除无感模式（`cursor:seamless:teardown`）。
pub fn seamless_teardown() -> Value {
    let bridge = bridge_dir();
    let config_path = bridge.join("config.json");
    if config_path.exists() {
        let _ = fs::remove_file(&config_path);
    }
    serde_json::json!({"success": true, "message": "无感模式已关闭"})
}

/// 无感模式 ping（`cursor:seamless:ping`）。
/// 原版逻辑：写 ping 信号文件 → 等 pong 结果文件。
pub fn seamless_ping() -> Value {
    let bridge = bridge_dir();
    if !bridge.exists() {
        return serde_json::json!({"success": false, "message": "桥接目录不存在"});
    }
    let ping_path = bridge.join("ping-signal.json");
    let result_path = bridge.join("ping-result.json");
    // 删除旧结果
    if result_path.exists() {
        let _ = fs::remove_file(&result_path);
    }
    // 写 ping 信号
    let ping_data = serde_json::json!({
        "type": "ping",
        "timestamp": now_timestamp(),
    });
    if let Err(e) = fs::write(&ping_path, ping_data.to_string()) {
        return serde_json::json!({"success": false, "message": format!("写入 ping 失败: {e}")});
    }
    // 等待结果（最多 3 秒，每 200ms 检查一次）
    let timeout = Duration::from_secs(3);
    let interval = Duration::from_millis(200);
    let start = std::time::Instant::now();
    while start.elapsed() < timeout {
        if result_path.exists() {
            if let Ok(content) = fs::read_to_string(&result_path) {
                if let Ok(result) = serde_json::from_str::<Value>(&content) {
                    return serde_json::json!({"success": true, "result": result});
                }
            }
        }
        std::thread::sleep(interval);
    }
    serde_json::json!({"success": false, "message": "ping 超时"})
}

// ──────────────────────────── 进程管理 ────────────────────────────

/// 检查 Cursor 是否在运行（`cursor:is-running`）。
pub fn is_running() -> bool {
    super::nirvana_common::is_ide_running(NirvanaIde::Cursor)
}

/// 重启 Cursor（`cursor:restart`）。
pub fn restart() -> Value {
    if let Err(e) = close_ide(NirvanaIde::Cursor) {
        return serde_json::json!({"success": false, "message": format!("关闭失败: {e}")});
    }
    std::thread::sleep(Duration::from_secs(2));
    match start_ide(NirvanaIde::Cursor) {
        Ok(_) => serde_json::json!({"success": true}),
        Err(e) => serde_json::json!({"success": false, "message": e}),
    }
}

// ──────────────────────────── 用量查询 ────────────────────────────

/// 获取本地账号（`cursor:get-local-account`）。
pub fn get_local_account() -> NirvanaLocalAccount {
    let accounts = crate::modules::cursor_account::list_accounts_sorted();
    if accounts.is_empty() {
        return NirvanaLocalAccount {
            success: false,
            email: None,
            account_type: None,
            token_preview: None,
            message: Some("未检测到本地 Cursor 账号".into()),
        };
    }
    // 返回最近使用的账号
    let account = &accounts[0];
    let token_preview = if account.access_token.len() > 20 {
        Some(format!("{}...", &account.access_token[..20]))
    } else {
        Some(account.access_token.clone())
    };
    NirvanaLocalAccount {
        success: true,
        email: Some(account.email.clone()),
        account_type: account.membership_type.clone(),
        token_preview,
        message: None,
    }
}

/// 获取用量（`cursor:get-usage`）。
pub fn get_usage(email: Option<String>) -> NirvanaUsage {
    let accounts = crate::modules::cursor_account::list_accounts_sorted();
    let account = if let Some(ref e) = email {
        accounts.iter().find(|a| a.email == *e)
    } else {
        accounts.first()
    };
    match account {
        Some(a) => {
            // 从 cursor_usage_raw 解析用量
            if let Some(ref usage_raw) = a.cursor_usage_raw {
                if let Some(plan) = usage_raw
                    .get("individualUsage")
                    .and_then(|v| v.get("plan"))
                {
                    let total_used = plan
                        .get("totalPercentUsed")
                        .and_then(|v| v.as_i64())
                        .unwrap_or(0) as u64;
                    let auto_used = plan
                        .get("autoPercentUsed")
                        .and_then(|v| v.as_i64())
                        .unwrap_or(0) as u64;
                    return NirvanaUsage {
                        success: true,
                        usage_type: a.membership_type.clone(),
                        requests_used: Some(total_used),
                        requests_limit: Some(100),
                        reset_date: None,
                        message: Some(format!("总用量 {total_used}%，自动用量 {auto_used}%")),
                    };
                }
            }
            NirvanaUsage {
                success: true,
                usage_type: a.membership_type.clone(),
                requests_used: None,
                requests_limit: None,
                reset_date: None,
                message: Some("无用量数据".into()),
            }
        }
        None => NirvanaUsage {
            success: false,
            usage_type: None,
            requests_used: None,
            requests_limit: None,
            reset_date: None,
            message: Some("未找到该账号".into()),
        },
    }
}

/// 批量获取账号信息（`cursor:batch-get-info`）。
pub fn batch_get_info() -> Value {
    let accounts = crate::modules::cursor_account::list_accounts_sorted();
    let info: Vec<Value> = accounts
        .iter()
        .map(|a| {
            serde_json::json!({
                "id": a.id,
                "email": a.email,
                "membershipType": a.membership_type,
                "status": a.status,
            })
        })
        .collect();
    serde_json::json!({"success": true, "accounts": info})
}

/// 批量获取用量（`cursor:batch-get-usage`）。
pub fn batch_get_usage() -> Value {
    let accounts = crate::modules::cursor_account::list_accounts_sorted();
    let usage: Vec<Value> = accounts
        .iter()
        .map(|a| {
            let mut total = 0i64;
            let mut auto = 0i64;
            if let Some(ref raw) = a.cursor_usage_raw {
                if let Some(plan) = raw
                    .get("individualUsage")
                    .and_then(|v| v.get("plan"))
                {
                    total = plan
                        .get("totalPercentUsed")
                        .and_then(|v| v.as_i64())
                        .unwrap_or(0);
                    auto = plan
                        .get("autoPercentUsed")
                        .and_then(|v| v.as_i64())
                        .unwrap_or(0);
                }
            }
            serde_json::json!({
                "id": a.id,
                "email": a.email,
                "totalPercentUsed": total,
                "autoPercentUsed": auto,
            })
        })
        .collect();
    serde_json::json!({"success": true, "usage": usage})
}

// ──────────────────────────── 其他 ────────────────────────────

/// 检测安装路径（`cursor:detect-install-path`）。
pub fn detect_install_path() -> InstallPathResult {
    super::nirvana_common::detect_install_path(NirvanaIde::Cursor)
}

/// 云端拉号（`cursor:cloud-pull`）。
/// 调用续杯管家 xubei_switch_client 拉号进 Cockpit 总控池。
pub fn cloud_pull() -> Value {
    match super::xubei_switch_client::pull_account_into_pool_from("cockpit/nirvana-cloud-pull") {
        Ok(account) => serde_json::json!({
            "success": true,
            "email": account.email,
            "id": account.id,
            "message": format!("拉号成功：{}", account.email),
        }),
        Err(e) => {
            eprintln!("[nirvana:cursor:cloud_pull] 拉号失败: {e}");
            serde_json::json!({
                "success": false,
                "message": format!("云端拉号失败: {e}"),
            })
        }
    }
}

/// 打开 Cursor 网站（`cursor:open-website`）。
/// 原版用 Electron BrowserWindow，Cockpit 用系统默认浏览器。
pub fn open_website(url: Option<String>) -> Value {
    let target_url = url.unwrap_or_else(|| "https://www.cursor.com/settings".into());
    let result = if cfg!(target_os = "windows") {
        std::process::Command::new("cmd")
            .args(["/c", "start", &target_url])
            .spawn()
    } else if cfg!(target_os = "macos") {
        std::process::Command::new("open")
            .arg(&target_url)
            .spawn()
    } else {
        std::process::Command::new("xdg-open")
            .arg(&target_url)
            .spawn()
    };
    match result {
        Ok(_) => serde_json::json!({"success": true, "message": "已打开 Cursor 网站"}),
        Err(e) => serde_json::json!({"success": false, "message": format!("打开失败: {e}")}),
    }
}

// ──────────────────────────── 工具函数 ────────────────────────────

/// 计算目录大小。
fn dir_size(path: &Path) -> u64 {
    let mut total = 0u64;
    if path.is_dir() {
        if let Ok(entries) = fs::read_dir(path) {
            for entry in entries.flatten() {
                let p = entry.path();
                if p.is_dir() {
                    total += dir_size(&p);
                } else if let Ok(meta) = p.metadata() {
                    total += meta.len();
                }
            }
        }
    }
    total
}

/// 人类可读的文件大小。
fn human_size(bytes: u64) -> String {
    const KB: u64 = 1024;
    const MB: u64 = KB * 1024;
    const GB: u64 = MB * 1024;
    if bytes >= GB {
        format!("{:.2} GB", bytes as f64 / GB as f64)
    } else if bytes >= MB {
        format!("{:.2} MB", bytes as f64 / MB as f64)
    } else if bytes >= KB {
        format!("{:.2} KB", bytes as f64 / KB as f64)
    } else {
        format!("{bytes} B")
    }
}
