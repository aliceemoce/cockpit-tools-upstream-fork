// System commands 统一入口。
// 按配置模型、备份/WebDAV、网络/通用设置和应用命令职责拆分，
// 通过 include! 保持 Tauri command 注册路径与调用行为不变。
include!("system_config_types.rs");
include!("system_backup_webdav.rs");
include!("system_mfa_recovery.rs");
include!("system_mfa_vault.rs");
include!("system_apikey_fun_vault.rs");
include!("system_apikey_fun_gemini_cli.rs");
include!("system_network_general.rs");
include!("system_app_commands.rs");

#[tauri::command]
pub async fn load_ui_preferences() -> Result<modules::ui_preferences::UiPreferences, String> {
    tauri::async_runtime::spawn_blocking(modules::ui_preferences::load_ui_preferences)
        .await.map_err(|error| format!("读取界面偏好任务失败: {}", error))?
}

#[tauri::command]
pub async fn save_ui_preferences(
    values: std::collections::BTreeMap<String, String>,
) -> Result<modules::ui_preferences::UiPreferences, String> {
    tauri::async_runtime::spawn_blocking(move || modules::ui_preferences::save_ui_preferences(values))
        .await.map_err(|error| format!("保存界面偏好任务失败: {}", error))?
}

#[tauri::command]
pub async fn migrate_ui_preference_values(
    legacy: std::collections::BTreeMap<String, String>,
) -> Result<modules::ui_preferences::UiPreferences, String> {
    tauri::async_runtime::spawn_blocking(move || modules::ui_preferences::migrate_ui_preference_values(legacy))
        .await.map_err(|error| error.to_string())?
}

#[tauri::command]
pub async fn update_ui_preference(
    app: tauri::AppHandle,
    key: String,
    value: String,
    expected_revision: u64,
) -> Result<modules::ui_preferences::UiPreferences, String> {
    let changed_key = key.clone();
    let mut snapshot = tauri::async_runtime::spawn_blocking(move || {
        modules::ui_preferences::update_ui_preference(key, value, expected_revision)
    }).await.map_err(|error| error.to_string())??;
    snapshot.values.retain(|key, _| key == &changed_key);
    snapshot.revisions.retain(|key, _| key == &changed_key);
    let _ = tauri::Emitter::emit(&app, "ui-preferences:updated", &snapshot);
    Ok(snapshot)
}

/// 应用内点击：等待前端真点到（或明确失败原因）再返回。派发成功 ≠ 已点击。
#[tauri::command]
pub fn gui_trigger_click(
    app: tauri::AppHandle,
    action_id: String,
) -> Result<crate::modules::gui_in_app_click::ClickResult, String> {
    crate::modules::gui_in_app_click::trigger_click_wait(&app, &action_id, None)
}

/// 前端回执应用内点击是否真正点到控件（含 request_id / 元素信息）
#[tauri::command]
pub fn gui_click_ack(
    action_id: String,
    success: bool,
    detail: Option<String>,
    element_info: Option<String>,
    request_id: Option<String>,
) -> Result<(), String> {
    crate::modules::gui_in_app_click::ack_from_frontend_enhanced(
        action_id,
        request_id,
        success,
        detail,
        element_info,
    );
    Ok(())
}

/// 查询最近的应用内点击结果（供 Agent / DeepLink 验证操作是否真实生效）。
#[tauri::command]
pub fn gui_click_recent_acks() -> Vec<crate::modules::gui_in_app_click::ClickAckRecord> {
    crate::modules::gui_in_app_click::get_recent_ack_results()
}

/// 查询指定 action_id 的最新一条 ack。
#[tauri::command]
pub fn gui_click_latest_ack(
    action_id: String,
) -> Option<crate::modules::gui_in_app_click::ClickAckRecord> {
    crate::modules::gui_in_app_click::get_latest_ack_for(&action_id)
}

/// 派发可点元素枚举并等待前端回执。
#[tauri::command]
pub fn gui_enumerate_actions(
    app: tauri::AppHandle,
) -> Result<crate::modules::gui_in_app_click::EnumerateAckRecord, String> {
    crate::modules::gui_in_app_click::trigger_enumerate_wait(&app, None)
}

/// 前端枚举回执（含危险标记与拦截原因）。
#[tauri::command]
pub fn gui_enumerate_ack(
    request_id: Option<String>,
    success: bool,
    route: Option<String>,
    total_clickable: usize,
    legacy_action_ids: Vec<String>,
    actions: serde_json::Value,
    detail: Option<String>,
) -> Result<(), String> {
    crate::modules::gui_in_app_click::enumerate_ack_from_frontend(
        request_id,
        success,
        route,
        total_clickable,
        legacy_action_ids,
        actions,
        detail,
    );
    Ok(())
}

/// 查询最近一次枚举结果。
#[tauri::command]
pub fn gui_enumerate_latest(
) -> Option<crate::modules::gui_in_app_click::EnumerateAckRecord> {
    crate::modules::gui_in_app_click::get_last_enumerate_result()
}

#[cfg(test)]
mod tests {
    include!("system_tests.rs");
    include!("system_tests_floating_appearance.rs");
    include!("system_tests_codex_refresh_scope.rs");
    include!("system_tests_codex_path_validation.rs");
}
