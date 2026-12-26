//! TraePool 拉号源相关命令（前端「云端拉号」面板选择 TraePool 时调用）。

use serde_json::Value;

#[tauri::command]
pub fn traepool_trae_pull_account(region: Option<String>, force: Option<bool>) -> Value {
    crate::modules::traepool_trae::pull_account(region, force.unwrap_or(false))
}

/// 真换号：复刻 TraePool「弃用并换号」——abandon 当前号后 lease 新号。
/// force=true 表示用户已确认未达用量门槛仍要换（冷却期内仍会被硬拦）。
/// region 对齐 TraePool 前端「区域偏好」：None=自动，或 "US" / "SG"。
#[tauri::command]
pub fn traepool_trae_switch_account(force: Option<bool>, region: Option<String>) -> Value {
    crate::modules::traepool_trae::switch_account(force.unwrap_or(false), region)
}

#[tauri::command]
pub fn traepool_trae_status() -> Value {
    crate::modules::traepool_trae::status()
}

#[tauri::command]
pub fn traepool_trae_get_config() -> Value {
    crate::modules::traepool_trae::get_config_view()
}

#[tauri::command]
pub fn traepool_trae_set_config(
    server_url: Option<String>,
    code: Option<String>,
    machine_id: Option<String>,
) -> Value {
    match crate::modules::traepool_trae::save_config(server_url, code, machine_id) {
        Ok(cfg) => serde_json::json!({
            "success": true,
            "serverUrl": cfg.server_url,
            "machineId": cfg.machine_id,
            "hasCode": !cfg.code.trim().is_empty(),
        }),
        Err(err) => serde_json::json!({"success": false, "message": err}),
    }
}
