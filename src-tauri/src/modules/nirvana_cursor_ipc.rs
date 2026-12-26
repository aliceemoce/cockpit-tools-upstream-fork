//! Cursor IPC Handler 注册 — 移植自 main_restored.js 行 23359-24177。
//!
//! 注册所有 `cursor:*` IPC 通道，将前端请求路由到对应的 Rust 函数。
//! 每个 handler 对应原版 Electron ipcMain.handle() 注册。
//!
//! 本模块是 IPC 路由层，实际业务逻辑分散到：
//! - `nirvana_cursor_core` — Token/DB/静默登录
//! - `nirvana_cursor_core_ops` — 路径/ID生成/进程/环境清理
//! - `nirvana_cursor_patch` — main.js/workbench.js patch
//! - `nirvana_seamless_switch` — 无感换号环境
//! - `nirvana_cursor_account_store` — 账号存储

use serde_json::Value;

use super::nirvana_cursor_account_store::CursorAccountStore;

// ──────────────────────────── 全局状态 ────────────────────────────

/// 全局 CursorAccountStore 实例。
lazy_static::lazy_static! {
    static ref CURSOR_ACCOUNT_STORE: std::sync::Arc<std::sync::Mutex<CursorAccountStore>> =
        std::sync::Arc::new(std::sync::Mutex::new(CursorAccountStore::new()));
}

// ──────────────────────────── IPC Handler 函数 ────────────────────────────

/// `cursor:accounts:list` — 获取账号列表。
/// 移植自原版 `cursor:accounts:list` handler。
pub fn handle_accounts_list(filter_type: Option<String>) -> Value {
    let store = CursorAccountStore::new();
    let list = store.get_list(filter_type.as_deref());
    let type_stats = store.get_type_stats();

    serde_json::json!({
        "accounts": list,
        "typeStats": type_stats,
        "total": list.len()
    })
}

/// `cursor:accounts:stats` — 获取账号类型统计。
pub fn handle_accounts_stats() -> Value {
    let store = CursorAccountStore::new();
    let stats = store.get_type_stats();
    serde_json::to_value(&stats).unwrap_or_default()
}

/// `cursor:accounts:add` — 添加账号。
pub fn handle_accounts_add(
    email: String,
    password: String,
    options: Option<Value>,
) -> Value {
    let opts = options.unwrap_or_default();
    let refresh_token = opts.get("refreshToken").and_then(|v| v.as_str()).map(String::from);
    let access_token = opts.get("accessToken").and_then(|v| v.as_str()).map(String::from);
    let account_type = opts.get("accountType").and_then(|v| v.as_str()).map(String::from);
    let source = opts.get("source").and_then(|v| v.as_str()).map(String::from);

    let mut store = CURSOR_ACCOUNT_STORE.lock().unwrap();
    let result = store.add_account(
        &email,
        &password,
        refresh_token.as_deref(),
        access_token.as_deref(),
        account_type.as_deref(),
        source.as_deref(),
        None,
    );

    match result {
        Ok(success) => serde_json::json!({
            "success": success,
            "message": if success { "Cursor 账号已添加" } else { "添加失败" }
        }),
        Err(e) => serde_json::json!({
            "success": false,
            "message": format!("添加账号失败: {}", e)
        }),
    }
}

/// `cursor:accounts:delete` — 删除账号。
pub fn handle_accounts_delete(email: String) -> Value {
    let mut store = CURSOR_ACCOUNT_STORE.lock().unwrap();
    let result = store.delete_account(&email);

    match result {
        Ok(success) => serde_json::json!({
            "success": success,
            "message": if success { "已删除 Cursor 账号" } else { "账号不存在" }
        }),
        Err(e) => serde_json::json!({
            "success": false,
            "message": format!("删除失败: {}", e)
        }),
    }
}

/// `cursor:cloud-pull` — 云端拉号。
/// 调用续杯管家 xubei_switch_client 拉号进 Cockpit 总控池。
pub fn handle_cloud_pull() -> Value {
    match super::xubei_switch_client::pull_account_into_pool_from("cockpit/nirvana-ipc-cloud-pull") {
        Ok(account) => serde_json::json!({
            "success": true,
            "email": account.email,
            "id": account.id,
            "message": format!("拉号成功：{}", account.email),
        }),
        Err(e) => {
            eprintln!("[nirvana:cursor:ipc:cloud_pull] 拉号失败: {e}");
            serde_json::json!({
                "success": false,
                "message": format!("云端拉号失败: {e}"),
            })
        }
    }
}

/// `cursor:accounts:import-with-token` — 导入账号并获取 Token。
/// 移植自原版 `cursor:accounts:import-with-token` handler。
pub fn handle_import_with_token(
    email: String,
    password: String,
) -> Value {
    let email_trimmed = email.trim().to_string();
    let password_trimmed = password.trim().to_string();

    if email_trimmed.is_empty() || password_trimmed.is_empty() {
        return serde_json::json!({
            "success": false,
            "message": "账号或密码不能为空"
        });
    }

    // TODO: 调用 Python 静默登录脚本获取 Token
    // 目前返回占位响应，实际集成在 Tauri command 层
    serde_json::json!({
        "success": false,
        "message": "导入功能需要通过 Python 脚本获取 Token（待集成）"
    })
}

/// `cursor:accounts:switch` — 切换账号（传统路径）。
/// 移植自原版 `cursor:accounts:switch` handler。
/// 流程：关闭 Cursor → 写入 Token → 重置指纹 → 启动 Cursor。
pub async fn handle_accounts_switch(email: String) -> Value {
    let account = {
        let store = CURSOR_ACCOUNT_STORE.lock().unwrap();
        store.get_raw(&email).cloned()
    };

    let (refresh_token, access_token) = match account {
        Some(acct) => {
            let rt = acct.refresh_token.clone().unwrap_or_default();
            let at = acct.access_token.clone().unwrap_or_default();
            if rt.is_empty() {
                return serde_json::json!({
                    "success": false,
                    "message": "账号没有 Token，请删除后重新导入"
                });
            }
            (rt, at)
        }
        None => {
            return serde_json::json!({
                "success": false,
                "message": "Cursor 账号不存在，请先导入"
            });
        }
    };

    // 调用核心换号逻辑
    match perform_cursor_switch(&email, &access_token, &refresh_token).await {
        Ok(_) => {
            // 更新使用计数
            let mut store = CURSOR_ACCOUNT_STORE.lock().unwrap();
            let _ = store.bump_usage(&email);
            serde_json::json!({ "success": true, "message": "换号成功" })
        }
        Err(e) => {
            serde_json::json!({ "success": false, "message": format!("Cursor 换号内部错误：{e}") })
        }
    }
}

/// `cursor:accounts:switch-with-token` — 使用指定 Token 切换账号。
pub async fn handle_accounts_switch_with_token(
    email: String,
    access_token: String,
    refresh_token: String,
) -> Value {
    if email.is_empty() || access_token.is_empty() || refresh_token.is_empty() {
        return serde_json::json!({
            "success": false,
            "message": "账号或 Token 不能为空"
        });
    }

    match perform_cursor_switch(&email, &access_token, &refresh_token).await {
        Ok(_) => serde_json::json!({ "success": true, "message": "换号成功" }),
        Err(e) => serde_json::json!({ "success": false, "message": format!("Cursor 换号内部错误：{e}") }),
    }
}

/// `cursor:accounts:batch-verify` — 批量验证账号。
pub async fn handle_batch_verify(accounts: Vec<Value>) -> Value {
    if accounts.is_empty() {
        return serde_json::json!({
            "success": false,
            "message": "没有账号需要验证",
            "results": []
        });
    }

    eprintln!("[cursor:batch-verify] 开始验证 {} 个账号", accounts.len());

    let mut results = Vec::new();
    let batch_size = 50;

    for chunk in accounts.chunks(batch_size) {
        for item in chunk {
            let email = item.get("email").and_then(|v| v.as_str()).unwrap_or("").to_string();
            let access_token = item.get("accessToken").and_then(|v| v.as_str()).unwrap_or("").to_string();

            if access_token.is_empty() {
                results.push(serde_json::json!({
                    "email": email,
                    "valid": false,
                    "error": "Token 为空"
                }));
                continue;
            }

            // 调用 usage API 验证 Token
            match fetch_cursor_usage_remote(&access_token).await {
                Ok(usage) => {
                    let plan = usage.get("plan").and_then(|v| v.as_str()).unwrap_or("free").to_string();
                    let account_type = if plan.to_lowercase() == "free" { "FREE" } else { "PRO_TRIAL" };
                    results.push(serde_json::json!({
                        "email": email,
                        "valid": true,
                        "plan": plan,
                        "accountType": account_type,
                        "usageLimit": usage.get("usageLimit"),
                        "usageCount": usage.get("usageCount"),
                        "remainingCredits": usage.get("remainingCredits"),
                    }));
                }
                Err(e) => {
                    results.push(serde_json::json!({
                        "email": email,
                        "valid": false,
                        "error": e
                    }));
                }
            }
        }
        if !results.is_empty() {
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        }
    }

    let valid_count = results.iter().filter(|r| r.get("valid").and_then(|v| v.as_bool()).unwrap_or(false)).count();
    eprintln!("[cursor:batch-verify] 验证完成: 有效 {}/{}", valid_count, accounts.len());

    serde_json::json!({
        "success": true,
        "message": format!("验证完成: 有效 {}/{}", valid_count, accounts.len()),
        "results": results
    })
}

/// `cursor:get-usage` — 获取使用量。
pub async fn handle_get_usage(session_token: String) -> Value {
    if session_token.is_empty() {
        return serde_json::json!({
            "success": false,
            "message": "需要提供 Session Token"
        });
    }
    match fetch_cursor_usage_remote(&session_token).await {
        Ok(usage) => serde_json::json!({ "success": true, "data": usage }),
        Err(e) => serde_json::json!({ "success": false, "message": e }),
    }
}

/// `cursor:batch-get-usage` — 批量获取使用量。
pub async fn handle_batch_get_usage(accounts: Vec<Value>) -> Value {
    if accounts.is_empty() {
        return serde_json::json!({
            "success": false,
            "message": "账号列表不能为空"
        });
    }

    let mut credits = serde_json::Map::new();
    for acct in &accounts {
        let email = acct.get("email").and_then(|v| v.as_str()).unwrap_or("");
        let session_token = acct.get("sessionToken").and_then(|v| v.as_str()).unwrap_or("");

        if session_token.is_empty() {
            credits.insert(email.to_string(), Value::Null);
            continue;
        }

        match fetch_cursor_usage_remote(session_token).await {
            Ok(usage) => { credits.insert(email.to_string(), usage); }
            Err(_) => { credits.insert(email.to_string(), Value::Null); }
        }

        // 间隔 500ms
        tokio::time::sleep(std::time::Duration::from_millis(500)).await;
    }

    serde_json::json!({ "success": true, "credits": credits })
}

/// `cursor:batch-get-info` — 批量登录并获取信息。
pub async fn handle_batch_get_info(accounts: Vec<Value>) -> Value {
    if accounts.is_empty() {
        return serde_json::json!({
            "success": false,
            "message": "账号列表不能为空"
        });
    }

    let mut results = Vec::new();
    for acct in &accounts {
        let email = acct.get("email").and_then(|v| v.as_str()).unwrap_or("");
        let _password = acct.get("password").and_then(|v| v.as_str()).unwrap_or("");

        // TODO: 调用实际的 login_and_get_info 逻辑
        results.push(serde_json::json!({
            "email": email,
            "success": false,
            "error": "待集成"
        }));

        tokio::time::sleep(std::time::Duration::from_secs(2)).await;
    }

    serde_json::json!({ "success": true, "data": results })
}

/// `cursor:accounts:reset-status` — 重置账号状态。
pub fn handle_accounts_reset_status(emails: Vec<String>) -> Value {
    if emails.is_empty() {
        return serde_json::json!({
            "success": false,
            "message": "未选择要重置的账号"
        });
    }
    let mut store = CURSOR_ACCOUNT_STORE.lock().unwrap();
    let count = store.reset_status(&emails).unwrap_or(0);
    serde_json::json!({ "success": true, "resetCount": count })
}

/// `cursor:cleaner:get-status` — 获取清理器状态。
pub fn handle_cleaner_get_status() -> Value {
    let data_dir = super::nirvana_common::ide_data_dir(super::nirvana_common::NirvanaIde::Cursor);
    let vscdb_path = data_dir.join("User").join("globalStorage").join("state.vscdb");
    let has_state_db = vscdb_path.exists();

    let cache_size_mb = calculate_dir_size_mb(&data_dir.join("User").join("globalStorage"));

    serde_json::json!({
        "cacheSizeMB": cache_size_mb,
        "hasStateDb": has_state_db
    })
}

// ──────────────────────────── 内部辅助函数 ────────────────────────────

/// 远程获取 Cursor 使用量信息（通过 reqwest HTTP 请求）。
/// 移植自原版 `fetchCursorUsage()` 函数。
async fn fetch_cursor_usage_remote(session_token: &str) -> Result<Value, String> {
    let url = "https://www2.cursor.sh/api/usage";
    let client = reqwest::Client::new();
    let resp = client
        .get(url)
        .header("Authorization", format!("Bearer {}", session_token))
        .header("User-Agent", "Cursor/0.45.0")
        .send()
        .await
        .map_err(|e| format!("请求失败: {}", e))?;

    let status = resp.status();
    if !status.is_success() {
        return Err(format!("HTTP {}: Token 可能已失效", status.as_u16()));
    }

    let body: Value = resp
        .json()
        .await
        .map_err(|e| format!("解析响应失败: {}", e))?;

    Ok(body)
}

/// 执行 Cursor 换号（传统路径）。
/// 移植自原版 `cursor:accounts:switch` handler 中的换号逻辑。
async fn perform_cursor_switch(
    email: &str,
    access_token: &str,
    refresh_token: &str,
) -> Result<(), String> {
    eprintln!("[CursorSwitch] 传统路径切换: {}", email);

    // 1. 关闭 Cursor
    let _ = super::nirvana_common::close_ide(super::nirvana_common::NirvanaIde::Cursor);
    tokio::time::sleep(std::time::Duration::from_secs(2)).await;

    // 2. 写入 Token 到 DB
    let token = super::nirvana_cursor_core_ops::TokenInfo {
        session_token: refresh_token.to_string(),
        email: email.to_string(),
        user_id: None,
        usage_info: None,
    };
    let write_ok = super::nirvana_cursor_core_ops::write_token_to_db(&token);
    if !write_ok {
        return Err("写入 Cursor 数据库失败".to_string());
    }

    // 3. 重置 telemetry IDs
    let _ = super::nirvana_cursor_core_ops::reset_storage_json_ids();

    // 4. 重置 machineId 文件
    let _ = super::nirvana_cursor_core_ops::reset_machine_id_file();

    // 5. Patch main.js
    let _ = super::nirvana_cursor_patch::patch_cursor_machine_id();

    // 6. Windows: 重置 MachineGuid
    #[cfg(target_os = "windows")]
    {
        let _ = super::nirvana_common::reset_windows_machine_guid();
    }

    // 7. 等待 1.5 秒后启动 Cursor
    tokio::time::sleep(std::time::Duration::from_millis(1500)).await;
    let _ = super::nirvana_common::start_ide(super::nirvana_common::NirvanaIde::Cursor);

    eprintln!("[CursorSwitch] 换号成功: {}", email);
    Ok(())
}

/// 计算目录大小（MB）。
fn calculate_dir_size_mb(path: &std::path::Path) -> f64 {
    if !path.exists() {
        return 0.0;
    }
    let mut total = 0u64;
    fn walk_dir(dir: &std::path::Path, total: &mut u64) {
        if let Ok(entries) = std::fs::read_dir(dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_dir() {
                    walk_dir(&path, total);
                } else if let Ok(meta) = path.metadata() {
                    *total += meta.len();
                }
            }
        }
    }
    walk_dir(path, &mut total);
    total as f64 / (1024.0 * 1024.0)
}

/// 获取所有 Cursor IPC handler 名称列表。
pub fn get_cursor_ipc_channel_names() -> Vec<&'static str> {
    vec![
        "cursor:accounts:list",
        "cursor:accounts:stats",
        "cursor:accounts:add",
        "cursor:accounts:delete",
        "cursor:cloud-pull",
        "cursor:accounts:import-with-token",
        "cursor:accounts:switch",
        "cursor:accounts:switch-with-token",
        "cursor:accounts:batch-verify",
        "cursor:get-usage",
        "cursor:batch-get-usage",
        "cursor:batch-get-info",
        "cursor:accounts:reset-status",
        "cursor:cleaner:get-status",
    ]
}
