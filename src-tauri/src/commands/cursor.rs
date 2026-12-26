use std::time::Instant;
use tauri::{AppHandle, Emitter};

use crate::models::cursor::{CursorAccount, CursorAccountListPage};
use crate::modules::{cursor_account, cursor_oauth, logger, renewal_apps_auto_update, renewal_console_status, wuxian_seamless_server, wuyou_native, xubei_cursor_injector, xubei_renewal_prefs, xubei_switch_client};

fn emit_cursor_accounts_changed(app: &AppHandle, account_id: &str, reason: &str) {
    let _ = app.emit(
        "accounts:changed",
        serde_json::json!({
            "platformId": "cursor",
            "accountId": account_id,
            "reason": reason,
        }),
    );
}

#[tauri::command]
pub async fn list_cursor_accounts() -> Result<Vec<CursorAccount>, String> {
    tauri::async_runtime::spawn_blocking(cursor_account::list_accounts_for_ui)
        .await
        .map_err(|e| format!("list_cursor_accounts join: {e}"))
}

/// 0012：当前账号实时额度（强制拉 usage，查不到返回 queried=false）
#[tauri::command]
pub async fn refresh_cursor_current_account_realtime(
) -> Result<crate::models::cursor::CursorCurrentQuotaSnapshot, String> {
    Ok(cursor_account::current_account_quota_realtime().await)
}

#[tauri::command]
pub async fn list_cursor_accounts_page(
    offset: usize,
    limit: Option<usize>,
) -> Result<CursorAccountListPage, String> {
    let limit = limit.unwrap_or(200);
    tauri::async_runtime::spawn_blocking(move || {
        cursor_account::list_accounts_page_for_ui(offset, limit)
    })
    .await
    .map_err(|e| format!("list_cursor_accounts_page join: {e}"))
}

#[tauri::command]
pub fn delete_cursor_account(account_id: String) -> Result<(), String> {
    cursor_account::remove_account(&account_id)
}

#[tauri::command]
pub fn delete_cursor_accounts(account_ids: Vec<String>) -> Result<(), String> {
    cursor_account::remove_accounts(&account_ids)
}

#[tauri::command]
pub async fn import_cursor_from_json(json_content: String) -> Result<Vec<CursorAccount>, String> {
    let accounts = cursor_account::import_from_json(&json_content)?;
    // JSON 导入后异步刷新每个账号的在线信息
    let mut refreshed = Vec::new();
    for account in accounts {
        match cursor_account::refresh_account_async(&account.id).await {
            Ok(result) => refreshed.push(result.account),
            Err(e) => {
                logger::log_warn(&format!(
                    "[Cursor Import] JSON导入账号在线刷新失败（保留本地字段）: id={}, error={}",
                    account.id, e
                ));
                refreshed.push(account);
            }
        }
    }
    Ok(refreshed)
}

#[tauri::command]
pub async fn import_cursor_from_local(app: AppHandle) -> Result<Vec<CursorAccount>, String> {
    match cursor_account::import_from_local()? {
        Some(mut account) => {
            // 本地导入后立即在线拉取完整信息（user_meta + stripe_profile + usage_summary）
            match cursor_account::refresh_account_async(&account.id).await {
                Ok(refreshed) => {
                    account = refreshed.account;
                    logger::log_info(&format!(
                        "[Cursor Import] 本地导入 + 在线全字段刷新成功: id={}, email={}",
                        account.id, account.email
                    ));
                }
                Err(e) => {
                    logger::log_warn(&format!(
                        "[Cursor Import] 本地导入成功但在线刷新失败（已保留本地字段）: id={}, email={}, error={}",
                        account.id, account.email, e
                    ));
                }
            }
            let _ = crate::modules::tray::update_tray_menu(&app);
            Ok(vec![account])
        }
        None => Err("未找到本地 Cursor 登录信息".to_string()),
    }
}

#[tauri::command]
pub fn export_cursor_accounts(account_ids: Vec<String>) -> Result<String, String> {
    cursor_account::export_accounts(&account_ids)
}

#[tauri::command]
pub async fn refresh_cursor_token(
    app: AppHandle,
    account_id: String,
) -> Result<CursorAccount, String> {
    let started_at = Instant::now();
    logger::log_info(&format!(
        "[Cursor Command] 手动刷新账号开始: account_id={}",
        account_id
    ));

    match cursor_account::refresh_account_fast_async(&account_id).await {
        Ok(refreshed) => {
            let account = refreshed.account;
            if refreshed.persisted {
                emit_cursor_accounts_changed(&app, &account.id, "refresh");
            }
            if let Err(e) = cursor_account::run_quota_alert_if_needed() {
                logger::log_warn(&format!("[QuotaAlert][Cursor] 预警检查失败: {}", e));
            }
            let app_for_tray = app.clone();
            tauri::async_runtime::spawn(async move {
                let _ = crate::modules::tray::update_tray_menu(&app_for_tray);
            });
            logger::log_info(&format!(
                "[Cursor Command] 刷新完成: account_id={}, email={}, elapsed={}ms, mode=fast_usage_only, persisted={}",
                account.id,
                account.email,
                started_at.elapsed().as_millis(),
                refreshed.persisted
            ));
            Ok(account)
        }
        Err(err) => {
            logger::log_warn(&format!(
                "[Cursor Command] 刷新失败: account_id={}, elapsed={}ms, error={}",
                account_id,
                started_at.elapsed().as_millis(),
                err
            ));
            Err(err)
        }
    }
}

#[tauri::command]
pub async fn refresh_all_cursor_tokens(app: AppHandle) -> Result<i32, String> {
    let started_at = Instant::now();
    logger::log_info("[Cursor Command] 批量刷新开始");

    let results = cursor_account::refresh_all_tokens().await?;
    let success_count = results.iter().filter(|(_, r)| r.is_ok()).count();

    if success_count > 0 {
        if let Err(e) = cursor_account::run_quota_alert_if_needed() {
            logger::log_warn(&format!(
                "[QuotaAlert][Cursor] 全量刷新后预警检查失败: {}",
                e
            ));
        }
    }

    emit_cursor_accounts_changed(&app, "", "refresh-batch-complete");
    let _ = crate::modules::tray::update_tray_menu(&app);
    logger::log_info(&format!(
        "[Cursor Command] 批量刷新完成: success={}, elapsed={}ms",
        success_count,
        started_at.elapsed().as_millis()
    ));
    Ok(success_count as i32)
}

/// 续杯管家无感换号：由**管家原版代码本体**执行（云端要号 + 写 wuxian 热替换 + Cursor 落盘）。
///
/// 执行者不是本程序另写的一套，而是管家还原代码包里的换号回调：
/// `xubei_restored.seamless_callbacks.make_switch_callback()`。
#[tauri::command]
pub async fn switch_cursor_account_from_xubei_seamless(
    app: AppHandle,
) -> Result<CursorAccount, String> {
    let started_at = Instant::now();
    logger::log_info("[Cursor Command] 续杯无感换号开始（执行者：管家原版代码）");

    let result = tokio::task::spawn_blocking(|| {
        crate::modules::xubei_native_switch::switch_via_native("cockpit/seamless-switch")
    })
    .await
    .map_err(|e| format!("续杯无感换号任务失败: {e}"))??;

    let success = result
        .get("success")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    if !success {
        // 管家代码自己的失败语义原样透出：换号进行中 / 云端拒绝 / 写盘异常。
        let msg = result
            .get("message")
            .and_then(|v| v.as_str())
            .unwrap_or("管家代码换号失败（未给出原因）");
        logger::log_warn(&format!("[Cursor Command] 管家代码换号失败: {msg}"));
        return Err(msg.to_string());
    }

    let email_hint = result
        .get("email")
        .and_then(|v| v.as_str())
        .map(str::to_string);
    let account = tokio::task::spawn_blocking(move || {
        crate::modules::xubei_native_switch::sync_account_into_pool(email_hint.as_deref())
    })
    .await
    .map_err(|e| format!("同步管家换号结果失败: {e}"))??;

    emit_cursor_accounts_changed(&app, &account.id, "xubei_native_switch");
    let app_for_tray = app.clone();
    tauri::async_runtime::spawn(async move {
        let _ = crate::modules::tray::update_tray_menu(&app_for_tray);
    });
    logger::log_info(&format!(
        "[Cursor Command] 续杯无感换号完成（管家代码执行）: id={}, email={}, elapsed={}ms",
        account.id,
        account.email,
        started_at.elapsed().as_millis()
    ));
    Ok(account)
}

/// 换号方式偏好文件（`~/.wuxian-assistant/switch_method.json`）。
/// 独立小文件，不污染上游 UserConfig / GeneralConfig。
fn switch_method_path() -> std::path::PathBuf {
    dirs::home_dir()
        .unwrap_or_default()
        .join(".wuxian-assistant")
        .join("switch_method.json")
}

/// 换号方式：default | xubei | xubei_fallback_local
fn read_switch_method() -> String {
    let p = switch_method_path();
    std::fs::read_to_string(&p)
        .ok()
        .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok())
        .and_then(|v| v.get("method").and_then(|m| m.as_str()).map(str::to_string))
        .unwrap_or_else(|| "default".to_string())
}

fn write_switch_method(method: &str) -> Result<(), String> {
    let p = switch_method_path();
    if let Some(dir) = p.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    std::fs::write(
        &p,
        serde_json::to_string_pretty(&serde_json::json!({ "method": method }))
            .map_err(|e| format!("序列化换号方式失败: {e}"))?,
    )
    .map_err(|e| format!("写换号方式失败: {e}"))
}

/// 读换号方式偏好。
#[tauri::command]
pub fn get_switch_method() -> String {
    read_switch_method()
}

/// 写换号方式偏好（default / xubei / xubei_fallback_local）。
#[tauri::command]
pub fn set_switch_method(method: String) -> Result<String, String> {
    let m = match method.as_str() {
        "default" | "xubei" | "xubei_fallback_local" => method.clone(),
        other => return Err(format!("未知换号方式: {other}")),
    };
    write_switch_method(&m)?;
    logger::log_info(&format!("[Switch Method] 换号方式已设为: {m}"));
    Ok(m)
}

/// 0032：管家拉云端失败拉本地 —— 先走管家云端拉号，失败立即降级本地号池自动换号。
///
/// 返回 (最终邮箱, 来源)，来源 = "xubei"（云端成功）或 "local_fallback"（降级本地）。
#[tauri::command]
pub async fn switch_cursor_account_with_fallback(
    app: AppHandle,
) -> Result<String, String> {
    let started_at = Instant::now();
    logger::log_info("[Switch Method] 开始「管家拉云端失败拉本地」换号");

    // 第一步：管家云端拉号
    let xubei_result = tokio::task::spawn_blocking(|| {
        crate::modules::xubei_native_switch::switch_via_native("cockpit/fallback-cloud-first")
    })
    .await
    .map_err(|e| format!("管家换号任务失败: {e}"))?;

    let success = xubei_result
        .as_ref()
        .ok()
        .and_then(|v| v.get("success").and_then(|x| x.as_bool()))
        .unwrap_or(false);

    if success {
        let email_hint = xubei_result
            .as_ref()
            .ok()
            .and_then(|v| v.get("email").and_then(|x| x.as_str()))
            .map(str::to_string);
        let account = tokio::task::spawn_blocking(move || {
            crate::modules::xubei_native_switch::sync_account_into_pool(email_hint.as_deref())
        })
        .await
        .map_err(|e| format!("同步管家换号结果失败: {e}"))??;
        emit_cursor_accounts_changed(&app, &account.id, "xubei_fallback_cloud");
        logger::log_info(&format!(
            "[Switch Method] 管家云端拉号成功（未降级）: email={}, elapsed={}ms",
            account.email,
            started_at.elapsed().as_millis()
        ));
        return Ok(format!("管家云端换号成功: {}", account.email));
    }

    // 第二步：云端失败，降级本地
    let cloud_err = xubei_result
        .as_ref()
        .err()
        .cloned()
        .unwrap_or_else(|| "云端换号失败(success=false)".to_string());
    logger::log_warn(&format!(
        "[Switch Method] 管家云端拉号失败，降级本地号池换号: {cloud_err}"
    ));

    let local_result = inject_cursor_account_auto(app.clone()).await?;
    logger::log_info(&format!(
        "[Switch Method] 降级本地换号完成: {local_result}, elapsed={}ms",
        started_at.elapsed().as_millis()
    ));
    Ok(format!("管家云端拉号失败，已降级本地换号: {local_result}"))
}

/// 续杯管家池内换号：同样由**管家原版代码本体**执行。
///
/// 管家界面只有一个换号入口（无感换号），本程序的两个按钮本就同源；
/// 两者都交给管家代码执行，避免一个走管家代码、一个走自写实现。
#[tauri::command]
pub async fn switch_cursor_account_from_xubei_pool(
    app: AppHandle,
) -> Result<CursorAccount, String> {
    let started_at = Instant::now();
    logger::log_info("[Cursor Command] 续杯池内换号开始（执行者：管家原版代码）");

    let result = tokio::task::spawn_blocking(|| {
        crate::modules::xubei_native_switch::switch_via_native("cockpit/pool-switch")
    })
    .await
    .map_err(|e| format!("续杯池内换号任务失败: {e}"))??;

    let success = result
        .get("success")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    if !success {
        let msg = result
            .get("message")
            .and_then(|v| v.as_str())
            .unwrap_or("管家代码换号失败（未给出原因）");
        logger::log_warn(&format!("[Cursor Command] 管家代码池内换号失败: {msg}"));
        return Err(msg.to_string());
    }

    let email_hint = result
        .get("email")
        .and_then(|v| v.as_str())
        .map(str::to_string);
    let account = tokio::task::spawn_blocking(move || {
        crate::modules::xubei_native_switch::sync_account_into_pool(email_hint.as_deref())
    })
    .await
    .map_err(|e| format!("同步管家换号结果失败: {e}"))??;

    emit_cursor_accounts_changed(&app, &account.id, "xubei_native_switch_pool");
    let app_for_tray = app.clone();
    tauri::async_runtime::spawn(async move {
        let _ = crate::modules::tray::update_tray_menu(&app_for_tray);
    });
    logger::log_info(&format!(
        "[Cursor Command] 续杯池内换号完成（管家代码执行）: id={}, email={}, elapsed={}ms",
        account.id,
        account.email,
        started_at.elapsed().as_millis()
    ));
    Ok(account)
}

/// 续杯管家云端拉号：只进总控账号池，不写 Cursor / 不碰无感通道。
///
/// 内部主体抽成 `pull_cursor_account_into_pool_internal`，供本命令与 0028 定时拉号后台任务共用，
/// 禁止在此之外另写第二套拉号逻辑。
pub(crate) async fn pull_cursor_account_into_pool_internal(
    app: &AppHandle,
) -> Result<CursorAccount, String> {
    let started_at = Instant::now();
    logger::log_info("[Cursor Command] 续杯拉号开始");
    let account = tokio::task::spawn_blocking(|| {
        xubei_switch_client::pull_account_into_pool_from("cockpit/tauri-manual")
    })
        .await
        .map_err(|e| format!("拉号任务失败: {e}"))??;
    emit_cursor_accounts_changed(app, &account.id, "xubei_pull");
    let app_for_tray = app.clone();
    tauri::async_runtime::spawn(async move {
        let _ = crate::modules::tray::update_tray_menu(&app_for_tray);
    });
    logger::log_info(&format!(
        "[Cursor Command] 续杯拉号完成: id={}, email={}, elapsed={}ms",
        account.id,
        account.email,
        started_at.elapsed().as_millis()
    ));
    Ok(account)
}

#[tauri::command]
pub async fn pull_cursor_account_from_xubei(app: AppHandle) -> Result<CursorAccount, String> {
    pull_cursor_account_into_pool_internal(&app).await
}

/// 批量云端拉号：连续拉到 `count` 个真实新号并全部字段落盘。
///
/// 供应方约束（2026-10-30 实测）：单次请求只发一个号；两次之间不少于 15 秒；
/// 每日上限由服务端 `license.fetch_limit` 决定（当前 45）。所以这里必须串行 +
/// 间隔，遇到「暂时无法获取账号」「过于频繁」这类可重试拒绝就退避重试，
/// 遇到每日额度冷却就停，并把每一轮如实写进任务账本。
#[tauri::command]
pub async fn pull_cursor_accounts_from_xubei(
    app: AppHandle,
    count: u32,
) -> Result<serde_json::Value, String> {
    let target = count.clamp(1, 50) as usize;
    let app_handle = app.clone();
    tokio::task::spawn_blocking(move || batch_pull_cursor_accounts(target, &app_handle))
        .await
        .map_err(|e| format!("批量拉号任务失败: {e}"))?
}

/// 拉号间隔：5 分钟一个。
///
/// 与 0028 切片写死的常量一致（`docs/development/0028-scheduled-pull.md`：
/// 「间隔写死 5 分钟常量」），也等于 Trae 拉号脚本 config.json 的
/// `interval_sec: 300`。短于该间隔会撞供应方风控。
const CURSOR_PULL_INTERVAL_SECS: u64 = 300;

fn cursor_pull_ledger_path() -> std::path::PathBuf {
    let home = std::env::var("USERPROFILE")
        .or_else(|_| std::env::var("HOME"))
        .unwrap_or_default();
    std::path::PathBuf::from(home)
        .join(".antigravity_cockpit")
        .join("account_pull_tasks")
        .join("cursor_daily50_runs.jsonl")
}

fn append_cursor_pull_ledger(row: &serde_json::Value) {
    let path = cursor_pull_ledger_path();
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    use std::io::Write;
    if let Ok(mut file) = std::fs::OpenOptions::new().create(true).append(true).open(&path) {
        let _ = writeln!(file, "{row}");
    }
}

fn batch_pull_cursor_accounts(
    target: usize,
    app: &AppHandle,
) -> Result<serde_json::Value, String> {
    let started_at = Instant::now();
    // 50 个 × 5 分钟间隔 ≈ 250 分钟，再留余量；超时就如实报未凑满。
    let deadline = started_at + std::time::Duration::from_secs(300 * 60);
    let mut saved: Vec<serde_json::Value> = Vec::new();
    let mut failures: Vec<serde_json::Value> = Vec::new();
    let mut attempts = 0usize;
    let mut stop_reason = "target_reached".to_string();

    logger::log_info(&format!(
        "[Cursor Batch Pull] 开始：目标 {} 个，账本 {}",
        target,
        cursor_pull_ledger_path().display()
    ));

    while saved.len() < target {
        if Instant::now() >= deadline {
            stop_reason = "deadline_reached".to_string();
            break;
        }
        attempts += 1;
        match xubei_switch_client::pull_account_into_pool_from("cockpit/batch-daily50") {
            Ok(account) => {
                emit_cursor_accounts_changed(app, &account.id, "xubei_batch_pull");
                logger::log_info(&format!(
                    "[Cursor Batch Pull] 第 {}/{} 个成功: {} ({})",
                    saved.len() + 1,
                    target,
                    account.email,
                    account.id
                ));
                saved.push(serde_json::json!({
                    "id": account.id,
                    "email": account.email,
                    "membership_type": account.membership_type,
                    "sign_up_type": account.sign_up_type,
                    "usage_present": account.cursor_usage_raw.is_some(),
                    "full_field_count": account.cursor_auth_raw
                        .as_ref()
                        .and_then(|raw| raw.as_object())
                        .map(|object| object.len())
                        .unwrap_or(0),
                }));
                if saved.len() < target {
                    // 规格：每 5 分钟拉一个号（0028 用户原话「每五分钟拉一个账号」，
                    // 常量为 300 秒）。短于这个间隔会触发供应方风控并可能导致封号。
                    std::thread::sleep(std::time::Duration::from_secs(
                        CURSOR_PULL_INTERVAL_SECS,
                    ));
                }
            }
            Err(error) => {
                logger::log_warn(&format!("[Cursor Batch Pull] 第 {attempts} 次失败: {error}"));
                failures.push(serde_json::json!({
                    "attempt": attempts,
                    "error": error.chars().take(300).collect::<String>(),
                }));
                if error.contains("冷却至") || error.contains("额度已用完") {
                    stop_reason = "server_daily_limit".to_string();
                    break;
                }
                // 失败也按同一条 5 分钟节奏重试：缩短间隔就是撞风控封号。
                std::thread::sleep(std::time::Duration::from_secs(
                    CURSOR_PULL_INTERVAL_SECS,
                ));
            }
        }
    }

    let summary = serde_json::json!({
        "target": target,
        "saved": saved.len(),
        "attempts": attempts,
        "stop_reason": stop_reason,
        "elapsed_ms": started_at.elapsed().as_millis(),
        "accounts": saved,
        "failures": failures,
    });
    append_cursor_pull_ledger(&summary);
    logger::log_info(&format!(
        "[Cursor Batch Pull] 结束：目标 {} 保存 {} 尝试 {} 停止原因 {}",
        target,
        summary["saved"],
        attempts,
        stop_reason
    ));
    Ok(summary)
}

/// 只读：续杯/虚备 get-token 当前邮箱（续费控制台状态条）。
#[tauri::command]
pub async fn read_wuxian_get_token_email() -> Result<Option<String>, String> {
    tokio::task::spawn_blocking(cursor_account::read_wuxian_get_token_email)
        .await
        .map_err(|e| format!("get-token 读取任务失败: {e}"))?
}

/// 续费控制台三程序只读状态（替换前端占位假数据）。
#[tauri::command]
pub async fn get_renewal_console_status() -> Result<renewal_console_status::RenewalConsoleStatus, String> {
    tokio::task::spawn_blocking(renewal_console_status::collect_renewal_console_status)
        .await
        .map_err(|e| format!("状态收集失败: {e}"))?
}

/// 无忧原生能力探测（ASAR 指纹 / 传统切号就绪）。
#[tauri::command]
pub async fn get_wuyou_native_status() -> Result<wuyou_native::WuyouNativeStatus, String> {
    tokio::task::spawn_blocking(wuyou_native::collect_status)
        .await
        .map_err(|e| format!("无忧状态收集失败: {e}"))
}

/// 无忧传统切号：指纹 fail-closed 后走 Cockpit 默认实例切号链。
#[tauri::command]
pub async fn wuyou_traditional_switch(app: AppHandle, account_id: String) -> Result<String, String> {
    let status = tokio::task::spawn_blocking(wuyou_native::require_traditional_switch_ready)
        .await
        .map_err(|e| format!("无忧前置检查失败: {e}"))??;
    logger::log_info(&format!(
        "[Wuyou Switch] fingerprint_ok={} account_id={}",
        status.fingerprint_verified, account_id
    ));
    inject_cursor_account(app, account_id).await
}

/// 续杯管家续费台偏好只读（四开关）。
#[tauri::command]
pub async fn get_xubei_renewal_prefs() -> Result<xubei_renewal_prefs::XubeiRenewalPrefs, String> {
    tokio::task::spawn_blocking(xubei_renewal_prefs::read_xubei_renewal_prefs)
        .await
        .map_err(|e| format!("偏好读取失败: {e}"))?
}

/// 续杯管家续费台偏好写入（对齐 wuxian + cursor-switch-assistant/config.json）。
#[tauri::command]
pub async fn set_xubei_renewal_pref(
    key: String,
    value: bool,
) -> Result<xubei_renewal_prefs::XubeiRenewalPrefs, String> {
    let pref_key = match key.as_str() {
        "seamless_enabled" | "seamlessEnabled" => {
            xubei_renewal_prefs::XubeiRenewalPrefKey::SeamlessEnabled
        }
        "auto_switch" | "autoSwitch" => xubei_renewal_prefs::XubeiRenewalPrefKey::AutoSwitch,
        "auto_enable_auto_switch" | "autoEnableAutoSwitch" => {
            xubei_renewal_prefs::XubeiRenewalPrefKey::AutoEnableAutoSwitch
        }
        "auto_reset_machine" | "autoResetMachine" => {
            xubei_renewal_prefs::XubeiRenewalPrefKey::AutoResetMachine
        }
        "auto_send_continue" | "autoSendContinue" => {
            xubei_renewal_prefs::XubeiRenewalPrefKey::AutoSendContinue
        }
        // 0028：定时拉号（前端 camelCase + 磁盘 snake_case 双接受）
        "scheduled_pull_enabled" | "scheduledPullEnabled" => {
            xubei_renewal_prefs::XubeiRenewalPrefKey::ScheduledPullEnabled
        }
        other => return Err(format!("未知续杯偏好键: {other}")),
    };
    logger::log_info(&format!(
        "[Cursor Command] 续杯偏好写入: key={key}, value={value}"
    ));
    xubei_renewal_prefs::set_xubei_renewal_pref(pref_key, value)
}

/// 0024：「换号后自动发送」设置只读。
#[tauri::command]
pub async fn get_xubei_send_settings() -> Result<xubei_renewal_prefs::XubeiSendSettings, String> {
    tokio::task::spawn_blocking(xubei_renewal_prefs::read_xubei_send_settings)
        .await
        .map_err(|e| format!("发送设置读取失败: {e}"))
}

/// 0024：「换号后自动发送」设置保存（延迟 > 600 秒返回 Err，不静默夹取）。
#[tauri::command]
pub async fn save_xubei_send_settings(
    auto_text: String,
    manual_text: String,
    delay_sec: u32,
) -> Result<xubei_renewal_prefs::XubeiSendSettings, String> {
    tokio::task::spawn_blocking(move || {
        xubei_renewal_prefs::save_xubei_send_settings(&auto_text, &manual_text, delay_sec)
    })
    .await
    .map_err(|e| format!("发送设置保存失败: {e}"))?
}

/// 三续费程序自动更新：运行 scripts/sync_external_renewal_apps.ps1 并返回报告。
/// 须异步 + spawn_blocking：同步命令会占满阻塞线程，进续费台后切走时整窗卡死。
#[tauri::command]
pub async fn sync_renewal_apps_auto_update(
    launch_xubei: Option<bool>,
) -> renewal_apps_auto_update::RenewalAppsSyncResult {
    let launch = launch_xubei.unwrap_or(false);
    match tauri::async_runtime::spawn_blocking(move || {
        renewal_apps_auto_update::sync_renewal_apps_now(launch)
    })
    .await
    {
        Ok(result) => result,
        Err(err) => renewal_apps_auto_update::RenewalAppsSyncResult {
            ok: false,
            report_path: String::new(),
            report: None,
            error: Some(format!("续费程序同步任务失败: {}", err)),
        },
    }
}

#[tauri::command]
pub fn add_cursor_account_with_token(
    app: AppHandle,
    access_token: String,
) -> Result<CursorAccount, String> {
    let email = "unknown".to_string();
    let payload = crate::models::cursor::CursorImportPayload {
        email,
        auth_id: None,
        name: None,
        access_token,
        refresh_token: None,
        membership_type: None,
        subscription_status: None,
        sign_up_type: None,
        cursor_auth_raw: None,
        cursor_usage_raw: None,
        status: None,
        status_reason: None,
    };
    let account = cursor_account::upsert_import_payload(payload)?;
    let _ = crate::modules::tray::update_tray_menu(&app);
    Ok(account)
}

#[tauri::command]
pub async fn update_cursor_account_tags(
    account_id: String,
    tags: Vec<String>,
) -> Result<CursorAccount, String> {
    cursor_account::update_account_tags(&account_id, tags)
}

#[tauri::command]
pub fn get_cursor_accounts_index_path() -> Result<String, String> {
    cursor_account::accounts_index_path_string()
}

#[tauri::command]
pub fn cursor_oauth_login_start() -> Result<cursor_oauth::CursorOAuthStartResponse, String> {
    logger::log_info("[Cursor Command] OAuth 登录开始");
    cursor_oauth::start_login()
}

#[tauri::command]
pub async fn cursor_oauth_login_complete(
    app: AppHandle,
    login_id: String,
) -> Result<CursorAccount, String> {
    logger::log_info(&format!(
        "[Cursor Command] OAuth 等待完成: login_id={}",
        login_id
    ));
    let payload = cursor_oauth::complete_login(&login_id).await?;
    let mut account = cursor_account::upsert_import_payload(payload)?;

    match cursor_account::refresh_account_async(&account.id).await {
        Ok(refreshed) => account = refreshed.account,
        Err(e) => {
            logger::log_warn(&format!("[Cursor OAuth] 登录后自动刷新配额失败: {}", e));
        }
    }

    let _ = crate::modules::tray::update_tray_menu(&app);
    logger::log_info(&format!(
        "[Cursor Command] OAuth 登录完成: account_id={}, email={}",
        account.id, account.email
    ));
    Ok(account)
}

#[tauri::command]
pub fn cursor_oauth_login_cancel(login_id: Option<String>) -> Result<(), String> {
    logger::log_info(&format!(
        "[Cursor Command] OAuth 取消: login_id={}",
        login_id.as_deref().unwrap_or("<none>")
    ));
    cursor_oauth::cancel_login(login_id.as_deref())
}

#[tauri::command]
pub async fn inject_cursor_account(app: AppHandle, account_id: String) -> Result<String, String> {
    let started_at = Instant::now();
    logger::log_info(&format!(
        "[Cursor Switch] 开始切换账号: account_id={}",
        account_id
    ));

    let account = cursor_account::load_account(&account_id)
        .ok_or_else(|| format!("Cursor account not found: {}", account_id))?;

    let launch_warning =
        match crate::commands::cursor_instance::start_cursor_instance_with_account_switch(
            "__default__".to_string(),
            Some(account_id.clone()),
        )
        .await
        {
            Ok(_) => None,
            Err(err) => {
                if err.starts_with("APP_PATH_NOT_FOUND:") || err.contains("启动 Cursor 失败") {
                    Some(err)
                } else {
                    return Err(err);
                }
            }
        };

    let _ =
        crate::modules::provider_current_state::set_current_account_id("cursor", Some(&account_id));

    let app_for_tray = app.clone();
    tauri::async_runtime::spawn(async move {
        let _ = crate::modules::tray::update_tray_menu(&app_for_tray);
    });

    if let Some(err) = launch_warning {
        logger::log_warn(&format!(
            "[Cursor Switch] 切号完成但启动失败: account_id={}, email={}, elapsed={}ms, error={}",
            account.id,
            account.email,
            started_at.elapsed().as_millis(),
            err
        ));
        if err.contains("未找到 Cursor") || err.contains("APP_PATH_NOT_FOUND") {
            let _ = app.emit(
                "app:path_missing",
                serde_json::json!({ "app": "cursor", "retry": { "kind": "default" } }),
            );
        }
        Ok(format!("切换完成，但 Cursor 启动失败: {}", err))
    } else {
        logger::log_info(&format!(
            "[Cursor Switch] 切号流程完成: account_id={}, email={}, elapsed={}ms (验收以 probe_post 日志为准)",
            account.id,
            account.email,
            started_at.elapsed().as_millis()
        ));
        Ok(format!("切换完成: {}", account.email))
    }
}

/// 默认自动换号：与多开「启动」同构（forced_account_id=None），写默认 profile。
#[tauri::command]
pub async fn inject_cursor_account_auto(app: AppHandle) -> Result<String, String> {
    let started_at = Instant::now();
    logger::log_info("[Cursor Switch] 开始默认自动换号");

    let view = match crate::commands::cursor_instance::start_cursor_instance_with_account_switch(
        "__default__".to_string(),
        None,
    )
    .await
    {
        Ok(v) => v,
        Err(err) => {
            if err.starts_with("APP_PATH_NOT_FOUND:") || err.contains("启动 Cursor 失败") {
                logger::log_warn(&format!(
                    "[Cursor Switch] 自动换号写库完成但启动失败: elapsed={}ms, error={}",
                    started_at.elapsed().as_millis(),
                    err
                ));
                if err.contains("未找到 Cursor") || err.contains("APP_PATH_NOT_FOUND") {
                    let _ = app.emit(
                        "app:path_missing",
                        serde_json::json!({ "app": "cursor", "retry": { "kind": "default" } }),
                    );
                }
                return Ok(format!("自动换号完成，但 Cursor 启动失败: {}", err));
            }
            return Err(err);
        }
    };

    let account_id = view
        .bind_account_id
        .clone()
        .or_else(|| {
            crate::modules::provider_current_state::get_current_account_id("cursor")
                .ok()
                .flatten()
        })
        .unwrap_or_default();
    if !account_id.is_empty() {
        let _ = crate::modules::provider_current_state::set_current_account_id(
            "cursor",
            Some(&account_id),
        );
    }
    let email = cursor_account::load_account(&account_id)
        .map(|a| a.email)
        .unwrap_or_else(|| account_id.clone());

    let app_for_tray = app.clone();
    tauri::async_runtime::spawn(async move {
        let _ = crate::modules::tray::update_tray_menu(&app_for_tray);
    });

    logger::log_info(&format!(
        "[Cursor Switch] 默认自动换号完成: account_id={}, email={}, elapsed={}ms",
        account_id,
        email,
        started_at.elapsed().as_millis()
    ));
    Ok(format!("自动换号完成: {}", email))
}

/// 窗内对话验活：在**真实 Cursor 窗口**里新建一个对话、发一条标记消息，读回回复或失败原因。
///
/// 与 `probe_cursor_account_chat`（命令行临时目录探针）的区别：
/// 那条在 `%TEMP%` 隔离目录里跑完即删，窗口内不留任何痕迹；
/// 本命令走 CDP 驱动用户真实看到的那个 Cursor 窗口，验活证据是窗口里真的多出一个对话。
#[tauri::command]
pub async fn verify_cursor_account_chat(
    app: AppHandle,
    account_id: Option<String>,
    screenshot_path: Option<String>,
) -> Result<serde_json::Value, String> {
    let started_at = Instant::now();
    logger::log_info(&format!(
        "[Cursor Command] 窗内对话验活开始: account_id={:?}",
        account_id
    ));

    // 1) 需要先换号时：走与「换号」按钮同一条链路（写默认库 + 启动默认实例），
    //    保证窗口里登录的就是被验的这个号。
    if let Some(id) = account_id.as_deref() {
        if !id.trim().is_empty() {
            match crate::commands::cursor_instance::start_cursor_instance_with_account_switch(
                "__default__".to_string(),
                Some(id.to_string()),
            )
            .await
            {
                Ok(_) => {
                    let _ = crate::modules::provider_current_state::set_current_account_id(
                        "cursor",
                        Some(id),
                    );
                }
                Err(err) => {
                    logger::log_warn(&format!(
                        "[Cursor Command] 窗内验活换号未完成，改用手头窗口继续验活: {}",
                        err
                    ));
                }
            }
        }
    }

    // 2) 真窗验活（内部会轮询等 CDP 就绪，拿不到端口会给出明确错误）
    let result = crate::modules::deep_link_actions::execute_verify_cursor_chat(
        "default",
        None,
        screenshot_path,
    )
    .await?;

    logger::log_info(&format!(
        "[Cursor Command] 窗内对话验活完成: ok={} 新建对话={} 失败原因={:?} 耗时={}ms",
        result
            .get("dialogue_ok")
            .and_then(|v| v.as_bool())
            .unwrap_or(false),
        result
            .get("new_chat_created")
            .and_then(|v| v.as_bool())
            .unwrap_or(false),
        result.get("failure_reason"),
        started_at.elapsed().as_millis()
    ));

    let _ = app.emit(
        "cursor-chat-verify-result",
        serde_json::json!({ "account_id": account_id, "result": result }),
    );

    Ok(result)
}

#[tauri::command]
pub async fn probe_cursor_account_chat(
    app: AppHandle,
    account_id: String,
) -> Result<CursorAccount, String> {
    let started_at = Instant::now();
    logger::log_info(&format!(
        "[Cursor Command] 对话验活开始: account_id={}",
        account_id
    ));
    let account = tauri::async_runtime::spawn_blocking(move || {
        crate::modules::cursor_chat_probe::probe_account_chat(&account_id)
    })
    .await
    .map_err(|e| format!("对话验活任务失败: {}", e))??;

    emit_cursor_accounts_changed(&app, &account.id, "chat_probe");
    logger::log_info(&format!(
        "[Cursor Command] 对话验活完成: account_id={}, email={}, outcome={:?}, elapsed={}ms",
        account.id,
        account.email,
        account.chat_probe.as_ref().map(|p| p.outcome.as_str()),
        started_at.elapsed().as_millis()
    ));
    Ok(account)
}

#[tauri::command]
pub async fn probe_cursor_accounts_chat(
    app: AppHandle,
    account_ids: Vec<String>,
) -> Result<Vec<CursorAccount>, String> {
    let started_at = Instant::now();
    logger::log_info(&format!(
        "[Cursor Command] 批量对话验活开始: count={}",
        account_ids.len()
    ));
    let accounts = tauri::async_runtime::spawn_blocking(move || {
        crate::modules::cursor_chat_probe::probe_accounts_chat(&account_ids)
    })
    .await
    .map_err(|e| format!("批量对话验活任务失败: {}", e))??;

    for account in &accounts {
        emit_cursor_accounts_changed(&app, &account.id, "chat_probe");
    }
    logger::log_info(&format!(
        "[Cursor Command] 批量对话验活完成: count={}, elapsed={}ms",
        accounts.len(),
        started_at.elapsed().as_millis()
    ));
    Ok(accounts)
}

/// 指定 Cursor 路径：打开文件对话框让用户选择 Cursor.exe 或 Cursor 安装目录。
#[tauri::command]
pub async fn pick_cursor_path(app: AppHandle) -> Result<String, String> {
    use tauri_plugin_dialog::DialogExt;
    let (tx, rx) = std::sync::mpsc::channel();
    app.dialog()
        .file()
        .add_filter("Cursor 可执行文件", &["exe"])
        .add_filter("所有文件", &["*"])
        .set_title("选择 Cursor.exe 或 Cursor 安装目录")
        .pick_file(move |path| {
            let _ = tx.send(path);
        });
    // 等待回调
    let file_path = rx.recv_timeout(std::time::Duration::from_secs(120))
        .map_err(|_| "等待文件选择超时")?;
    match file_path {
        Some(path) => {
            use tauri_plugin_dialog::FilePath;
            let path_str = match path {
                FilePath::Url(url) => url.to_string(),
                FilePath::Path(p) => p.to_string_lossy().to_string(),
            };
            logger::log_info(&format!("[Cursor Command] 指定 Cursor 路径: {}", path_str));
            // 保存到配置
            let cfg_dir = dirs::home_dir()
                .ok_or_else(|| "无法获取主目录".to_string())?
                .join(".cursor-switch-assistant");
            if !cfg_dir.exists() {
                std::fs::create_dir_all(&cfg_dir).map_err(|e| format!("创建配置目录失败: {}", e))?;
            }
            let cfg_path = cfg_dir.join("cursor_path.json");
            let doc = serde_json::json!({ "cursor_path": path_str, "updated_at": chrono::Utc::now().to_rfc3339() });
            crate::modules::atomic_write::write_string_atomic(
                &cfg_path,
                &serde_json::to_string_pretty(&doc).map_err(|e| e.to_string())?,
            )
            .map_err(|e| format!("保存 Cursor 路径失败: {}", e))?;
            Ok(path_str)
        }
        None => Err("未选择文件".to_string()),
    }
}

/// 手动发送继续：向 wuxian 本地服务发送 resume 信号。
#[tauri::command]
pub async fn manual_send_continue() -> Result<String, String> {
    logger::log_info("[Cursor Command] 手动发送继续");
    // alone：ensure-start + HTTP 扫口全放阻塞线程，禁止在 async worker 上同步扫端口卡 UI
    tokio::task::spawn_blocking(cursor_account::manual_send_continue_to_xubei)
        .await
        .map_err(|e| format!("手动发送继续任务失败: {e}"))?
}

/// 重置 Cursor 机器码（对齐续杯管家「重置机器码」按钮）。
#[tauri::command]
pub async fn reset_cursor_machine_id() -> Result<String, String> {
    logger::log_info("[Cursor Command] 重置机器码");
    tokio::task::spawn_blocking(cursor_account::reset_cursor_machine_id_live)
        .await
        .map_err(|e| format!("重置机器码任务失败: {e}"))?
}

/// 续杯 Basic 注入（对齐管家「注入」：workbench i0/i1/i2 + exthost + main）。
#[tauri::command]
pub async fn inject_xubei_basic(allow_live_write: Option<bool>) -> Result<String, String> {
    let allow = allow_live_write.unwrap_or(false);
    logger::log_info(&format!(
        "[Cursor Command] 续杯 Basic 注入开始 allow_live_write={allow}"
    ));
    tokio::task::spawn_blocking(move || {
        // alone：ensure-start 放阻塞线程，避免 async worker 同步扫口
        let _ = wuxian_seamless_server::start(None);
        xubei_cursor_injector::inject_basic(allow)
    })
        .await
        .map_err(|e| format!("注入任务失败: {e}"))?
}

/// 还原续杯注入（对齐续杯管家「还原」按钮：从 .bak 恢复被注入文件）。
#[tauri::command]
pub async fn restore_cursor_injection() -> Result<String, String> {
    logger::log_info("[Cursor Command] 还原续杯注入");
    tokio::task::spawn_blocking(cursor_account::restore_cursor_injection)
        .await
        .map_err(|e| format!("还原任务失败: {e}"))?
}

/// 启动 Cockpit 内置 wuxian 无感 HTTP 服务。
#[tauri::command]
pub fn start_wuxian_seamless_server() -> Result<serde_json::Value, String> {
    match wuxian_seamless_server::start(None) {
        Ok(port) => Ok(serde_json::json!({
            "ok": true,
            "port": port,
            "adoptedExternal": wuxian_seamless_server::is_adopted_external(),
        })),
        Err(e) => Err(e),
    }
}

/// 停止 Cockpit 内置 wuxian 无感 HTTP 服务。
#[tauri::command]
pub fn stop_wuxian_seamless_server() -> Result<serde_json::Value, String> {
    wuxian_seamless_server::stop();
    Ok(serde_json::json!({ "ok": true }))
}

/// 查询 wuxian 无感服务状态。
#[tauri::command]
pub fn get_wuxian_seamless_server_status() -> serde_json::Value {
    serde_json::json!({
        "running": wuxian_seamless_server::is_running(),
        "port": wuxian_seamless_server::active_port(),
        "adoptedExternal": wuxian_seamless_server::is_adopted_external(),
    })
}

/// 激活卡密（对齐续杯管家「激活卡密」）。
#[tauri::command]
pub async fn activate_card_key(card_key: String) -> Result<serde_json::Value, String> {
    logger::log_info(&format!(
        "[Cursor Command] 激活卡密: key={}…",
        &card_key[..card_key.len().min(6)]
    ));
    tokio::task::spawn_blocking(move || xubei_switch_client::activate_card_key(&card_key))
        .await
        .map_err(|e| format!("卡密激活任务失败: {e}"))?
}

/// 查询本地卡密激活状态。
#[tauri::command]
pub fn verify_card_key() -> Result<serde_json::Value, String> {
    xubei_switch_client::verify_card_key()
}

/// 修改续杯管家密码。
#[tauri::command]
pub async fn change_xubei_password(
    old_password: String,
    new_password: String,
) -> Result<serde_json::Value, String> {
    logger::log_info("[Cursor Command] 修改续杯密码");
    tokio::task::spawn_blocking(move || {
        xubei_switch_client::change_xubei_password(&old_password, &new_password)
    })
    .await
    .map_err(|e| format!("修改密码任务失败: {e}"))?
}

/// 退出续杯管家登录。
#[tauri::command]
pub fn logout_xubei() -> Result<serde_json::Value, String> {
    logger::log_info("[Cursor Command] 退出续杯登录");
    xubei_switch_client::logout_xubei()
}
