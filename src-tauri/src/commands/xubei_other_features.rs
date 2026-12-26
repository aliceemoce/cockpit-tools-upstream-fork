//! 「其他功能」Tauri 命令层 —— 对话备份/导入 + 网络设置。
//!
//! 只做薄的转发，业务行为全部由 `modules::xubei_other_features` 决定
//! （移植自续杯管家 `other_features.py`）。本文件禁止自造逻辑。
//!
//! 命令名与前端约定一致：`xubei_*`。

use crate::modules::xubei_other_features;

// ───────── 序列化镜像 ─────────
// 模块里的 `BackupOutcome` / `ImportOutcome` 未派生 Serialize（模块已定稿不可改），
// 这里做同名字段的镜像，字段名与模块逐一对应。

#[derive(serde::Serialize)]
pub struct BackupOutcomePayload {
    pub ok: bool,
    pub path: Option<String>,
    pub size: u64,
    pub method: String,
    pub elapsed_sec: f64,
    pub message: String,
    pub skipped: bool,
    pub skip_reason: Option<String>,
}

impl From<xubei_other_features::BackupOutcome> for BackupOutcomePayload {
    fn from(v: xubei_other_features::BackupOutcome) -> Self {
        Self {
            ok: v.ok,
            path: v.path,
            size: v.size,
            method: v.method,
            elapsed_sec: v.elapsed_sec,
            message: v.message,
            skipped: v.skipped,
            skip_reason: v.skip_reason,
        }
    }
}

#[derive(serde::Serialize)]
pub struct ImportOutcomePayload {
    pub ok: bool,
    pub imported: Option<String>,
    pub safety: Option<String>,
    pub message: String,
}

impl From<xubei_other_features::ImportOutcome> for ImportOutcomePayload {
    fn from(v: xubei_other_features::ImportOutcome) -> Self {
        Self {
            ok: v.ok,
            imported: v.imported,
            safety: v.safety,
            message: v.message,
        }
    }
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupStatusPayload {
    pub count: usize,
    pub latest: Option<String>,
    pub has_network_backup: bool,
    pub cursor_running: bool,
}

/// 汇总备份概况（数量 / 最新备份文件名 / 是否存在网络配置备份 / Cursor 是否在运行）。
#[tauri::command]
pub fn xubei_get_backup_status() -> Result<BackupStatusPayload, String> {
    let count = xubei_other_features::get_backup_count()?;
    let latest = xubei_other_features::get_latest_backup()?
        .as_ref()
        .and_then(|p| p.file_name())
        .map(|n| n.to_string_lossy().to_string());

    Ok(BackupStatusPayload {
        count,
        latest,
        has_network_backup: xubei_other_features::has_network_backup(),
        cursor_running: xubei_other_features::cursor_running(),
    })
}

/// 全量备份 Cursor 对话（管家 other_features.py:150-280）。
///
/// 耗时操作，放到阻塞线程池执行，避免卡住主线程。
#[tauri::command]
pub async fn xubei_backup_all_chats(
    max_bytes: Option<u64>,
    allow_large: bool,
    timeout_sec: u64,
) -> Result<BackupOutcomePayload, String> {
    let outcome = tauri::async_runtime::spawn_blocking(move || {
        xubei_other_features::backup_all_chats(max_bytes, allow_large, timeout_sec)
    })
    .await
    .map_err(|e| format!("备份任务异常退出: {e}"))?;

    xubei_other_features::log_op("backup_all_chats", outcome.ok, &outcome.message);
    Ok(outcome.into())
}

/// 导入对话备份（管家 :283-350）。Cursor 未退出时模块内部会拒绝导入。
#[tauri::command]
pub async fn xubei_import_latest_chat(
    filename: Option<String>,
) -> Result<ImportOutcomePayload, String> {
    let outcome = tauri::async_runtime::spawn_blocking(move || {
        xubei_other_features::import_latest_chat(filename.as_deref())
    })
    .await
    .map_err(|e| format!("导入任务异常退出: {e}"))?;

    xubei_other_features::log_op("import_latest_chat", outcome.ok, &outcome.message);
    Ok(outcome.into())
}

/// 删除指定对话备份（管家 :530-546）。只允许传备份文件名。
#[tauri::command]
pub fn xubei_delete_backup(filename: String) -> Result<bool, String> {
    xubei_other_features::delete_backup(&filename)
}

/// 重置 Cursor 会话配置（清除代理），重置前自动备份原配置（管家 :393-432）。
#[tauri::command]
pub fn xubei_reset_session_network() -> Result<serde_json::Value, String> {
    let v = xubei_other_features::reset_session_network()?;
    let msg = v.get("message").and_then(|m| m.as_str()).unwrap_or("");
    xubei_other_features::log_op("reset_session_network", true, msg);
    Ok(v)
}

/// 从备份恢复 Cursor 会话配置（管家 :435-484）。
#[tauri::command]
pub fn xubei_restore_session_network() -> Result<serde_json::Value, String> {
    let v = xubei_other_features::restore_session_network()?;
    let ok = v.get("ok").and_then(|o| o.as_bool()).unwrap_or(false);
    let msg = v
        .get("message")
        .or_else(|| v.get("error"))
        .and_then(|m| m.as_str())
        .unwrap_or("");
    xubei_other_features::log_op("restore_session_network", ok, msg);
    Ok(v)
}

/// 当前网络/代理设置（管家 :549-562）。未设置的键不出现在结果里。
#[tauri::command]
pub fn xubei_get_network_settings() -> serde_json::Value {
    serde_json::Value::Object(xubei_other_features::get_network_settings())
}
