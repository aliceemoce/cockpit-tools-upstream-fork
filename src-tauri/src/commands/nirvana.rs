//! 无忧小助手 Tauri 命令。
//!
//! 将 nirvana_* 模块的函数暴露为 Tauri invoke 命令。

use serde_json::Value;
use tauri::command;

// ──────────────────────────── 通用 ────────────────────────────

#[command]
pub fn nirvana_get_platform() -> String {
    crate::modules::nirvana_common::get_platform()
}

#[command]
pub fn nirvana_get_proxy_detection() -> Value {
    crate::modules::nirvana_common::get_proxy_detection()
}

#[command]
pub fn nirvana_get_device_fingerprint() -> Value {
    serde_json::to_value(crate::modules::nirvana_common::get_device_fingerprint()).unwrap_or_default()
}

#[command]
pub fn nirvana_read_preferences() -> Value {
    serde_json::to_value(crate::modules::nirvana_common::read_preferences()).unwrap_or_default()
}

#[command]
pub fn nirvana_get_preference(key: String) -> Option<Value> {
    crate::modules::nirvana_common::get_preference(&key)
}

#[command]
pub fn nirvana_set_preference(key: String, value: Value) -> Result<(), String> {
    crate::modules::nirvana_common::set_preference(&key, value)
}

#[command]
pub fn nirvana_export_switch_logs() -> Result<String, String> {
    crate::modules::nirvana_common::export_switch_logs()
}

// ──────────────────────────── Cursor ────────────────────────────

#[command]
pub fn nirvana_cursor_detect_install_path() -> Value {
    serde_json::to_value(crate::modules::nirvana_cursor::detect_install_path()).unwrap_or_default()
}

#[command]
pub fn nirvana_cursor_accounts_list(filter_type: Option<String>) -> Value {
    serde_json::to_value(crate::modules::nirvana_cursor::accounts_list(filter_type)).unwrap_or_default()
}

#[command]
pub fn nirvana_cursor_accounts_stats() -> Value {
    crate::modules::nirvana_cursor::accounts_stats()
}

#[command]
pub fn nirvana_cursor_accounts_add(email: String, password: String, refresh_token: Option<String>) -> Value {
    crate::modules::nirvana_cursor::accounts_add(email, password, refresh_token)
}

#[command]
pub fn nirvana_cursor_accounts_delete(email: String) -> Value {
    crate::modules::nirvana_cursor::accounts_delete(email)
}

#[command]
pub fn nirvana_cursor_accounts_reset_status(emails: Vec<String>) -> Value {
    crate::modules::nirvana_cursor::accounts_reset_status(emails)
}

#[command]
pub fn nirvana_cursor_accounts_batch_verify(accounts: Vec<Value>) -> Value {
    serde_json::to_value(crate::modules::nirvana_cursor::accounts_batch_verify(accounts)).unwrap_or_default()
}

#[command]
pub fn nirvana_cursor_get_token(email: String, password: String) -> Value {
    crate::modules::nirvana_cursor::get_token(email, password)
}

#[command]
pub fn nirvana_cursor_cleaner_get_status() -> Value {
    crate::modules::nirvana_cursor::cleaner_get_status()
}

#[command]
pub fn nirvana_cursor_cleaner_run() -> Value {
    serde_json::to_value(crate::modules::nirvana_cursor::cleaner_run()).unwrap_or_default()
}

#[command]
pub fn nirvana_cursor_restore_original_machineguid() -> Value {
    serde_json::to_value(crate::modules::nirvana_cursor::restore_original_machineguid()).unwrap_or_default()
}

#[command]
pub fn nirvana_cursor_get_machineguid_backups() -> Value {
    crate::modules::nirvana_cursor::get_machineguid_backups()
}

#[command]
pub fn nirvana_cursor_seamless_check_setup() -> Value {
    crate::modules::nirvana_cursor::seamless_check_setup()
}

#[command]
pub fn nirvana_cursor_seamless_setup() -> Value {
    crate::modules::nirvana_cursor::seamless_setup()
}

#[command]
pub fn nirvana_cursor_seamless_teardown() -> Value {
    crate::modules::nirvana_cursor::seamless_teardown()
}

#[command]
pub fn nirvana_cursor_seamless_ping() -> Value {
    crate::modules::nirvana_cursor::seamless_ping()
}

#[command]
pub fn nirvana_cursor_is_running() -> bool {
    crate::modules::nirvana_cursor::is_running()
}

#[command]
pub fn nirvana_cursor_restart() -> Value {
    crate::modules::nirvana_cursor::restart()
}

#[command]
pub fn nirvana_cursor_get_local_account() -> Value {
    serde_json::to_value(crate::modules::nirvana_cursor::get_local_account()).unwrap_or_default()
}

#[command]
pub fn nirvana_cursor_get_usage(email: Option<String>) -> Value {
    serde_json::to_value(crate::modules::nirvana_cursor::get_usage(email)).unwrap_or_default()
}

#[command]
pub fn nirvana_cursor_batch_get_info() -> Value {
    crate::modules::nirvana_cursor::batch_get_info()
}

#[command]
pub fn nirvana_cursor_batch_get_usage() -> Value {
    crate::modules::nirvana_cursor::batch_get_usage()
}

#[command]
pub fn nirvana_cursor_cloud_pull() -> Value {
    crate::modules::nirvana_cursor::cloud_pull()
}

#[command]
pub fn nirvana_cursor_open_website(url: Option<String>) -> Value {
    crate::modules::nirvana_cursor::open_website(url)
}

// ──────────────────────────── Kiro ────────────────────────────

#[command]
pub fn nirvana_kiro_detect_install_path() -> Value {
    serde_json::to_value(crate::modules::nirvana_kiro::detect_install_path()).unwrap_or_default()
}

#[command]
pub fn nirvana_kiro_check_installation() -> Value {
    crate::modules::nirvana_kiro::check_installation()
}

#[command]
pub fn nirvana_kiro_get_local_account() -> Value {
    serde_json::to_value(crate::modules::nirvana_kiro::get_local_account()).unwrap_or_default()
}

#[command]
pub fn nirvana_kiro_get_cached_account() -> Value {
    crate::modules::nirvana_kiro::get_cached_account()
}

#[command]
pub fn nirvana_kiro_switch_with_token(email: String, sso_token: String, region: Option<String>, account_type: Option<String>) -> Value {
    crate::modules::nirvana_kiro::switch_with_token(email, sso_token, region, account_type)
}

#[command]
pub fn nirvana_kiro_batch_verify(accounts: Vec<Value>) -> Value {
    serde_json::to_value(crate::modules::nirvana_kiro::batch_verify(accounts)).unwrap_or_default()
}

#[command]
pub fn nirvana_kiro_extract_token() -> Value {
    crate::modules::nirvana_kiro::extract_token()
}

#[command]
pub fn nirvana_kiro_verify_token(token: Option<String>) -> Value {
    crate::modules::nirvana_kiro::verify_token(token)
}

#[command]
pub fn nirvana_kiro_refresh_token(refresh_token: Option<String>, client_id: Option<String>, client_secret: Option<String>) -> Value {
    crate::modules::nirvana_kiro::refresh_token(refresh_token, client_id, client_secret)
}

#[command]
pub fn nirvana_kiro_get_usage(access_token: Option<String>, refresh_token: Option<String>, client_id: Option<String>, client_secret: Option<String>, region: Option<String>) -> Value {
    serde_json::to_value(crate::modules::nirvana_kiro::get_usage(access_token, refresh_token, client_id, client_secret, region)).unwrap_or_default()
}

#[command]
pub fn nirvana_kiro_cleaner_run() -> Value {
    serde_json::to_value(crate::modules::nirvana_kiro::cleaner_run()).unwrap_or_default()
}

#[command]
pub fn nirvana_kiro_restore_original_machineid() -> Value {
    serde_json::to_value(crate::modules::nirvana_kiro::restore_original_machineid()).unwrap_or_default()
}

#[command]
pub fn nirvana_kiro_pull_account(account_type: Option<String>) -> Value {
    crate::modules::nirvana_kiro::pull_account(account_type)
}

#[command]
pub fn nirvana_kiro_debug_config_files() -> Value {
    crate::modules::nirvana_kiro::debug_config_files()
}

#[command]
pub fn nirvana_kiro_registration_start(email: String) -> Value {
    crate::modules::nirvana_kiro::registration_start(email)
}

#[command]
pub fn nirvana_kiro_registration_wait_callback() -> Value {
    crate::modules::nirvana_kiro::registration_wait_callback()
}

#[command]
pub fn nirvana_kiro_registration_cancel() -> Value {
    crate::modules::nirvana_kiro::registration_cancel()
}

#[command]
pub fn nirvana_kiro_registration_status() -> Value {
    crate::modules::nirvana_kiro::registration_status()
}

#[command]
pub fn nirvana_kiro_accounts_list() -> Value {
    serde_json::to_value(crate::modules::nirvana_kiro::accounts_list()).unwrap_or_default()
}

#[command]
pub fn nirvana_kiro_accounts_delete(email: String) -> Value {
    crate::modules::nirvana_kiro::accounts_delete(email)
}

// ──────────────────────────── Qoder ────────────────────────────

#[command]
pub fn nirvana_qoder_detect_install_path() -> Value {
    serde_json::to_value(crate::modules::nirvana_qoder::detect_install_path()).unwrap_or_default()
}

#[command]
pub fn nirvana_qoder_get_local_account() -> Value {
    serde_json::to_value(crate::modules::nirvana_qoder::get_local_account()).unwrap_or_default()
}

#[command]
pub fn nirvana_qoder_switch(email: String, token: String) -> Value {
    serde_json::to_value(crate::modules::nirvana_qoder::switch(email, token)).unwrap_or_default()
}

#[command]
pub fn nirvana_qoder_get_usage(device_token: Option<String>) -> Value {
    crate::modules::nirvana_qoder::get_usage(device_token)
}

#[command]
pub fn nirvana_qoder_health_check() -> Value {
    crate::modules::nirvana_qoder::health_check()
}

#[command]
pub fn nirvana_qoder_is_running() -> bool {
    crate::modules::nirvana_qoder::is_running()
}

#[command]
pub fn nirvana_qoder_cleaner_run() -> Value {
    serde_json::to_value(crate::modules::nirvana_qoder::cleaner_run()).unwrap_or_default()
}

#[command]
pub fn nirvana_qoder_get_public_ip() -> Value {
    crate::modules::nirvana_qoder::get_public_ip()
}

#[command]
pub fn nirvana_qoder_list_nics() -> Value {
    crate::modules::nirvana_qoder::list_nics()
}

#[command]
pub fn nirvana_qoder_get_current_fingerprint() -> Value {
    serde_json::to_value(crate::modules::nirvana_qoder::get_current_fingerprint()).unwrap_or_default()
}

#[command]
pub fn nirvana_qoder_check_sideload() -> Value {
    crate::modules::nirvana_qoder::check_sideload()
}

#[command]
pub fn nirvana_qoder_deploy_sideload() -> Value {
    crate::modules::nirvana_qoder::deploy_sideload()
}

#[command]
pub fn nirvana_qoder_restore_official() -> Value {
    crate::modules::nirvana_qoder::restore_official()
}

#[command]
pub fn nirvana_qoder_has_conversation_backup() -> Value {
    crate::modules::nirvana_qoder::has_conversation_backup()
}

#[command]
pub fn nirvana_qoder_accounts_list() -> Value {
    serde_json::to_value(crate::modules::nirvana_qoder::accounts_list()).unwrap_or_default()
}

#[command]
pub fn nirvana_qoder_accounts_delete(email: String) -> Value {
    crate::modules::nirvana_qoder::accounts_delete(email)
}

// ──────────────────────────── Trae ────────────────────────────

#[command]
pub fn nirvana_trae_detect_install_path() -> Value {
    serde_json::to_value(crate::modules::nirvana_trae::detect_install_path()).unwrap_or_default()
}

#[command]
pub fn nirvana_trae_detect_edition() -> Value {
    crate::modules::nirvana_trae::detect_edition()
}

#[command]
pub fn nirvana_trae_get_local_account() -> Value {
    serde_json::to_value(crate::modules::nirvana_trae::get_local_account()).unwrap_or_default()
}

#[command]
pub fn nirvana_trae_switch_with_token(email: String, token: String) -> Value {
    crate::modules::nirvana_trae::switch_with_token(email, token)
}

#[command]
pub fn nirvana_trae_pull_account(
    account_type: Option<String>,
    use_points: Option<bool>,
) -> Value {
    crate::modules::nirvana_trae::pull_account(account_type, use_points)
}

#[command]
pub fn nirvana_trae_batch_verify(accounts: Vec<Value>) -> Value {
    serde_json::to_value(crate::modules::nirvana_trae::batch_verify(accounts)).unwrap_or_default()
}

#[command]
pub fn nirvana_trae_query_local_quota() -> Value {
    serde_json::to_value(crate::modules::nirvana_trae::query_local_quota()).unwrap_or_default()
}

#[command]
pub fn nirvana_trae_query_quota(params: Option<Value>) -> Value {
    crate::modules::nirvana_trae::query_quota(params)
}

#[command]
pub fn nirvana_trae_cache_get(key: String) -> Value {
    crate::modules::nirvana_trae::cache_get(key)
}

#[command]
pub fn nirvana_trae_cache_set(key: String, value: String) -> Value {
    crate::modules::nirvana_trae::cache_set(key, value)
}

#[command]
pub fn nirvana_trae_cache_delete(key: String) -> Value {
    crate::modules::nirvana_trae::cache_delete(key)
}

#[command]
pub fn nirvana_trae_cache_list() -> Value {
    crate::modules::nirvana_trae::cache_list()
}

#[command]
pub fn nirvana_trae_cleaner_run() -> Value {
    serde_json::to_value(crate::modules::nirvana_trae::cleaner_run()).unwrap_or_default()
}

#[command]
pub fn nirvana_trae_accounts_list() -> Value {
    serde_json::to_value(crate::modules::nirvana_trae::accounts_list()).unwrap_or_default()
}

#[command]
pub fn nirvana_trae_accounts_delete(email: String) -> Value {
    crate::modules::nirvana_trae::accounts_delete(email)
}

// ──────────────────────────── Warp ────────────────────────────

#[command]
pub fn nirvana_warp_detect_install_path() -> Value {
    serde_json::to_value(crate::modules::nirvana_warp::detect_install_path()).unwrap_or_default()
}

#[command]
pub fn nirvana_warp_get_local_account() -> Value {
    serde_json::to_value(crate::modules::nirvana_warp::get_local_account()).unwrap_or_default()
}

#[command]
pub fn nirvana_warp_switch_account(email: String, token: String) -> Value {
    serde_json::to_value(crate::modules::nirvana_warp::switch_account(email, token)).unwrap_or_default()
}

#[command]
pub fn nirvana_warp_batch_verify(accounts: Vec<Value>) -> Value {
    serde_json::to_value(crate::modules::nirvana_warp::batch_verify(accounts)).unwrap_or_default()
}

#[command]
pub fn nirvana_warp_verify_token(token: Option<String>) -> Value {
    crate::modules::nirvana_warp::verify_token(token)
}

#[command]
pub fn nirvana_warp_smart_import_check() -> Value {
    crate::modules::nirvana_warp::smart_import_check()
}

#[command]
pub fn nirvana_warp_force_clean() -> Value {
    serde_json::to_value(crate::modules::nirvana_warp::force_clean()).unwrap_or_default()
}

#[command]
pub fn nirvana_warp_restore_machine_guid() -> Value {
    serde_json::to_value(crate::modules::nirvana_warp::restore_machine_guid()).unwrap_or_default()
}

#[command]
pub fn nirvana_warp_accounts_list() -> Value {
    serde_json::to_value(crate::modules::nirvana_warp::accounts_list()).unwrap_or_default()
}

#[command]
pub fn nirvana_warp_accounts_delete(email: String) -> Value {
    crate::modules::nirvana_warp::accounts_delete(email)
}

// ──────────────────────────── Windsurf ────────────────────────────

#[command]
pub fn nirvana_windsurf_detect_install_path() -> Value {
    serde_json::to_value(crate::modules::nirvana_windsurf::detect_install_path()).unwrap_or_default()
}

#[command]
pub fn nirvana_windsurf_get_local_account() -> Value {
    serde_json::to_value(crate::modules::nirvana_windsurf::get_local_account()).unwrap_or_default()
}

#[command]
pub fn nirvana_windsurf_batch_verify(accounts: Vec<Value>) -> Value {
    serde_json::to_value(crate::modules::nirvana_windsurf::batch_verify(accounts)).unwrap_or_default()
}

#[command]
pub fn nirvana_windsurf_verify_apikey(api_key: Option<String>) -> Value {
    crate::modules::nirvana_windsurf::verify_apikey(api_key)
}

#[command]
pub fn nirvana_windsurf_abort_verify() -> Value {
    crate::modules::nirvana_windsurf::abort_verify()
}

#[command]
pub fn nirvana_windsurf_accounts_list() -> Value {
    serde_json::to_value(crate::modules::nirvana_windsurf::accounts_list()).unwrap_or_default()
}

#[command]
pub fn nirvana_windsurf_accounts_delete(email: String) -> Value {
    crate::modules::nirvana_windsurf::accounts_delete(email)
}

#[command]
pub fn nirvana_windsurf_cleaner_run() -> Value {
    serde_json::to_value(crate::modules::nirvana_windsurf::cleaner_run()).unwrap_or_default()
}

#[command]
pub fn nirvana_windsurf_restore_machine_guid() -> Value {
    serde_json::to_value(crate::modules::nirvana_windsurf::restore_machine_guid()).unwrap_or_default()
}

// ──────────────── Windsurf 高级切号 (nirvana_windsurf_switcher) ────────────────

#[command]
pub fn nirvana_windsurf_switcher_get_proxy() -> Option<String> {
    crate::modules::nirvana_windsurf_switcher::WindsurfSwitcher::get_system_proxy()
}

#[command]
pub fn nirvana_windsurf_switcher_verify_account(email: String, password: String) -> Value {
    serde_json::to_value(
        crate::modules::nirvana_windsurf_switcher::WindsurfSwitcher::verify_account(&email, &password),
    ).unwrap_or_default()
}

#[command]
pub fn nirvana_windsurf_switcher_silent_login(email: String, password: String) -> Value {
    serde_json::to_value(
        crate::modules::nirvana_windsurf_switcher::WindsurfSwitcher::silent_login_and_switch(&email, &password),
    ).unwrap_or_default()
}

#[command]
pub fn nirvana_windsurf_switcher_silent_login_no_close(email: String, password: String) -> Value {
    serde_json::to_value(
        crate::modules::nirvana_windsurf_switcher::WindsurfSwitcher::silent_login_and_switch_without_close(&email, &password),
    ).unwrap_or_default()
}

#[command]
pub fn nirvana_windsurf_switcher_by_api_key(email: String, api_key: String) -> Value {
    serde_json::to_value(
        crate::modules::nirvana_windsurf_switcher::WindsurfSwitcher::switch_by_api_key(&email, &api_key),
    ).unwrap_or_default()
}

#[command]
pub fn nirvana_windsurf_switcher_get_credits(email: String, password: String, api_key: Option<String>) -> Value {
    serde_json::to_value(
        crate::modules::nirvana_windsurf_switcher::WindsurfSwitcher::get_user_credits(
            &email, &password, api_key.as_deref(),
        ),
    ).unwrap_or_default()
}

#[command]
pub fn nirvana_windsurf_switcher_batch_credits(pairs: Vec<Value>) -> Value {
    serde_json::to_value(
        crate::modules::nirvana_windsurf_switcher::WindsurfSwitcher::batch_get_credits(&pairs, None),
    ).unwrap_or_default()
}

// ──────────────── Windsurf Firebase 登录 ────────────────

#[command]
pub fn nirvana_windsurf_firebase_detect_proxy() -> Value {
    serde_json::to_value(
        crate::modules::nirvana_windsurf_firebase_login::detect_system_proxy(),
    ).unwrap_or_default()
}

#[command]
pub async fn nirvana_windsurf_firebase_sign_in(email: String, password: String) -> Value {
    let client = reqwest::Client::builder().timeout(std::time::Duration::from_secs(30)).build()
        .unwrap_or_default();
    serde_json::to_value(
        crate::modules::nirvana_windsurf_firebase_login::firebase_sign_in(&client, &email, &password).await,
    ).unwrap_or_default()
}

#[command]
pub async fn nirvana_windsurf_firebase_get_api_key(id_token: String) -> Value {
    let client = reqwest::Client::builder().timeout(std::time::Duration::from_secs(30)).build()
        .unwrap_or_default();
    serde_json::to_value(
        crate::modules::nirvana_windsurf_firebase_login::get_windsurf_api_key(&client, &id_token, None).await,
    ).unwrap_or_default()
}

#[command]
pub async fn nirvana_windsurf_firebase_verify(email: String, password: String) -> Value {
    let client = reqwest::Client::builder().timeout(std::time::Duration::from_secs(30)).build()
        .unwrap_or_default();
    serde_json::to_value(
        crate::modules::nirvana_windsurf_firebase_login::verify_account(&client, &email, &password).await,
    ).unwrap_or_default()
}

#[command]
pub async fn nirvana_windsurf_firebase_silent_switch(email: String, password: String) -> Value {
    let client = reqwest::Client::builder().timeout(std::time::Duration::from_secs(30)).build()
        .unwrap_or_default();
    serde_json::to_value(
        crate::modules::nirvana_windsurf_firebase_login::silent_login_and_switch_without_close(&client, &email, &password).await,
    ).unwrap_or_default()
}

#[command]
pub fn nirvana_windsurf_firebase_get_paths() -> Value {
    serde_json::to_value(
        crate::modules::nirvana_windsurf_firebase_login::get_all_windsurf_paths(),
    ).unwrap_or_default()
}

#[command]
pub fn nirvana_windsurf_firebase_find_path() -> Value {
    serde_json::to_value(
        crate::modules::nirvana_windsurf_firebase_login::find_windsurf_path(),
    ).unwrap_or_default()
}

// ──────────────── Windsurf Token 刷新 ────────────────

#[command]
pub async fn nirvana_windsurf_token_quick_refresh(auth1_token: String) -> Value {
    match crate::modules::nirvana_windsurf_token_refresher::quick_refresh(&auth1_token).await {
        Ok(Some(r)) => serde_json::to_value(r).unwrap_or_default(),
        Ok(None) => serde_json::json!({ "success": false, "message": "无刷新结果" }),
        Err(e) => serde_json::json!({ "success": false, "error": format!("{}", e) }),
    }
}

#[command]
pub async fn nirvana_windsurf_token_quick_post_auth(auth1_token: String) -> Value {
    match crate::modules::nirvana_windsurf_token_refresher::quick_post_auth(&auth1_token).await {
        Ok(Some(r)) => serde_json::to_value(r).unwrap_or_default(),
        Ok(None) => serde_json::json!({ "success": false, "message": "无PostAuth结果" }),
        Err(e) => serde_json::json!({ "success": false, "error": format!("{}", e) }),
    }
}

// ──────────────── MachineGuid 管理 (nirvana_machine_guid) ────────────────

#[command]
pub fn nirvana_machine_guid_read() -> Value {
    serde_json::to_value(
        crate::modules::nirvana_machine_guid::read_machine_guid(),
    ).unwrap_or_default()
}

#[command]
pub fn nirvana_machine_guid_write(guid: String) -> Value {
    serde_json::to_value(
        crate::modules::nirvana_machine_guid::write_machine_guid(&guid),
    ).unwrap_or_default()
}

#[command]
pub fn nirvana_machine_guid_backup() -> Value {
    let mut log = Vec::<String>::new();
    let mut log_fn = |line: &str| { log.push(line.to_string()); };
    serde_json::to_value(
        crate::modules::nirvana_machine_guid::backup_machine_guid(&mut log_fn),
    ).unwrap_or_default()
}

#[command]
pub fn nirvana_machine_guid_restore() -> Value {
    let mut log = Vec::<String>::new();
    let mut log_fn = |line: &str| { log.push(line.to_string()); };
    serde_json::to_value(
        crate::modules::nirvana_machine_guid::restore_machine_guid(&mut log_fn),
    ).unwrap_or_default()
}

#[command]
pub fn nirvana_machine_guid_generate_uuid() -> String {
    crate::modules::nirvana_machine_guid::generate_uuid()
}

#[command]
pub fn nirvana_machine_guid_generate_random_serial() -> String {
    crate::modules::nirvana_machine_guid::generate_random_serial()
}

#[command]
pub fn nirvana_machine_guid_generate_random_mac() -> String {
    crate::modules::nirvana_machine_guid::generate_random_mac()
}

// ──────────────── 账号健康检查 (nirvana_account_validator) ────────────────

#[command]
pub async fn nirvana_account_check_health(account: Value) -> Value {
    let client = reqwest::Client::builder().timeout(std::time::Duration::from_secs(30)).build()
        .unwrap_or_default();
    serde_json::to_value(
        crate::modules::nirvana_account_validator::check_account_health(&client, &account).await,
    ).unwrap_or_default()
}

#[command]
pub async fn nirvana_account_batch_check_health(accounts: Vec<Value>, concurrency: Option<u32>) -> Value {
    let client = reqwest::Client::builder().timeout(std::time::Duration::from_secs(30)).build()
        .unwrap_or_default();
    serde_json::to_value(
        crate::modules::nirvana_account_validator::batch_check_health(&client, &accounts, concurrency.unwrap_or(5) as usize).await,
    ).unwrap_or_default()
}

#[command]
pub async fn nirvana_account_get_quota(account: Value) -> Value {
    let client = reqwest::Client::builder().timeout(std::time::Duration::from_secs(30)).build()
        .unwrap_or_default();
    serde_json::to_value(
        crate::modules::nirvana_account_validator::get_quota_info(&client, &account).await,
    ).unwrap_or_default()
}

#[command]
pub fn nirvana_account_filter(accounts: Vec<Value>, provider: Option<String>, email_pattern: Option<String>, exclude_banned: Option<bool>, exclude_expired: Option<bool>) -> Value {
    let filter = crate::modules::nirvana_account_validator::AccountFilter {
        provider,
        email_pattern,
        exclude_banned: exclude_banned.unwrap_or(false),
        exclude_expired: exclude_expired.unwrap_or(false),
        ..Default::default()
    };
    serde_json::to_value(
        crate::modules::nirvana_account_validator::filter_accounts(&accounts, &filter),
    ).unwrap_or_default()
}

#[command]
pub fn nirvana_account_find_duplicates(accounts: Vec<Value>) -> Value {
    serde_json::to_value(
        crate::modules::nirvana_account_validator::find_duplicate_emails(&accounts),
    ).unwrap_or_default()
}

#[command]
pub fn nirvana_account_deduplicate(accounts: Vec<Value>) -> Value {
    let mut acc = accounts;
    let removed = crate::modules::nirvana_account_validator::deduplicate_accounts(&mut acc);
    serde_json::json!({ "removed": removed, "accounts": acc })
}

#[command]
pub fn nirvana_account_statistics(accounts: Vec<Value>) -> Value {
    serde_json::to_value(
        crate::modules::nirvana_account_validator::compute_account_statistics(&accounts),
    ).unwrap_or_default()
}

#[command]
pub fn nirvana_account_validate_api_key(api_key: String, provider: String) -> Value {
    let (valid, msg) = crate::modules::nirvana_account_validator::validate_api_key_format(&api_key, &provider);
    serde_json::json!({ "valid": valid, "message": msg })
}

#[command]
pub fn nirvana_account_validate_email(email: String) -> Value {
    let (valid, msg) = crate::modules::nirvana_account_validator::validate_email_format(&email);
    serde_json::json!({ "valid": valid, "message": msg })
}

#[command]
pub fn nirvana_account_export_report_markdown(report: Value) -> String {
    match serde_json::from_value::<crate::modules::nirvana_account_validator::BatchHealthReport>(report) {
        Ok(r) => crate::modules::nirvana_account_validator::export_health_report_markdown(&r),
        Err(e) => format!("报告解析失败: {}", e),
    }
}

#[command]
pub fn nirvana_account_export_report_json(report: Value) -> Value {
    match serde_json::from_value::<crate::modules::nirvana_account_validator::BatchHealthReport>(report) {
        Ok(r) => serde_json::to_value(
            crate::modules::nirvana_account_validator::export_health_report_json(&r),
        ).unwrap_or_default(),
        Err(e) => serde_json::json!({ "error": format!("报告解析失败: {}", e) }),
    }
}

#[command]
pub fn nirvana_account_export_report_csv(report: Value) -> String {
    match serde_json::from_value::<crate::modules::nirvana_account_validator::BatchHealthReport>(report) {
        Ok(r) => crate::modules::nirvana_account_validator::export_health_report_csv(&r),
        Err(e) => format!("报告解析失败: {}", e),
    }
}

// ──────────────── 环境清理 (nirvana_env_cleanup) ────────────────

#[command]
pub fn nirvana_env_clean(base_path: String, options: Option<Value>) -> Value {
    let path = std::path::Path::new(&base_path);
    let opts: crate::modules::nirvana_env_cleanup::CleanupOptions = options
        .and_then(|v| serde_json::from_value(v).ok())
        .unwrap_or_default();
    serde_json::to_value(
        crate::modules::nirvana_env_cleanup::clean_environment(path, &opts),
    ).unwrap_or_default()
}

#[command]
pub fn nirvana_env_scan_cleanable(base_path: String) -> Value {
    let path = std::path::Path::new(&base_path);
    serde_json::to_value(
        crate::modules::nirvana_env_cleanup::scan_cleanable_items(path),
    ).unwrap_or_default()
}

#[command]
pub fn nirvana_env_format_report(base_path: String) -> String {
    let path = std::path::Path::new(&base_path);
    crate::modules::nirvana_env_cleanup::format_cleanable_report(path)
}

// ──────────────── 剪贴板管理 (nirvana_clipboard_manager) ────────────────

#[command]
pub fn nirvana_clipboard_copy(text: String) -> Value {
    serde_json::to_value(
        crate::modules::nirvana_clipboard_manager::copy_to_clipboard(&text),
    ).unwrap_or_default()
}

#[command]
pub fn nirvana_clipboard_paste() -> Value {
    serde_json::to_value(
        crate::modules::nirvana_clipboard_manager::paste_from_clipboard(),
    ).unwrap_or_default()
}

#[command]
pub fn nirvana_clipboard_serialize_accounts(accounts: Vec<Value>, format: String) -> String {
    let fmt = match format.to_lowercase().as_str() {
        "json" => crate::modules::nirvana_clipboard_manager::AccountSerializationFormat::Json,
        "json_pretty" | "jsonpretty" => crate::modules::nirvana_clipboard_manager::AccountSerializationFormat::JsonPretty,
        "csv" => crate::modules::nirvana_clipboard_manager::AccountSerializationFormat::Csv,
        "tsv" => crate::modules::nirvana_clipboard_manager::AccountSerializationFormat::Tsv,
        "markdown" | "md" => crate::modules::nirvana_clipboard_manager::AccountSerializationFormat::Markdown,
        "yaml" => crate::modules::nirvana_clipboard_manager::AccountSerializationFormat::Yaml,
        _ => crate::modules::nirvana_clipboard_manager::AccountSerializationFormat::TextPerLine,
    };
    crate::modules::nirvana_clipboard_manager::serialize_accounts(&accounts, fmt)
}

#[command]
pub fn nirvana_clipboard_parse_accounts() -> Value {
    serde_json::to_value(
        crate::modules::nirvana_clipboard_manager::parse_accounts_from_clipboard(),
    ).unwrap_or_default()
}

#[command]
pub fn nirvana_clipboard_copy_accounts(accounts: Vec<Value>) -> Value {
    serde_json::to_value(
        crate::modules::nirvana_clipboard_manager::copy_accounts_to_clipboard(&accounts),
    ).unwrap_or_default()
}

#[command]
pub fn nirvana_clipboard_compute_summary(accounts: Vec<Value>) -> Value {
    serde_json::to_value(
        crate::modules::nirvana_clipboard_manager::compute_summary(&accounts),
    ).unwrap_or_default()
}

#[command]
pub fn nirvana_clipboard_batch_validate(accounts: Vec<Value>) -> Value {
    serde_json::to_value(
        crate::modules::nirvana_clipboard_manager::batch_validate_accounts(&accounts),
    ).unwrap_or_default()
}

// ──────────────── Cursor Patch (nirvana_cursor_patch) ────────────────

#[command]
pub fn nirvana_cursor_patch_machine_id() -> Value {
    serde_json::to_value(
        crate::modules::nirvana_cursor_patch::patch_cursor_machine_id(),
    ).unwrap_or_default()
}

#[command]
pub fn nirvana_cursor_restore_main_js() -> Value {
    serde_json::to_value(
        crate::modules::nirvana_cursor_patch::restore_cursor_main_js(),
    ).unwrap_or_default()
}

#[command]
pub fn nirvana_cursor_patch_workbench_v6() -> Value {
    serde_json::to_value(
        crate::modules::nirvana_cursor_patch::patch_cursor_workbench_v6(),
    ).unwrap_or_default()
}

#[command]
pub fn nirvana_cursor_patch_workbench_v7() -> Value {
    serde_json::to_value(
        crate::modules::nirvana_cursor_patch::patch_cursor_workbench_v7(),
    ).unwrap_or_default()
}

#[command]
pub fn nirvana_cursor_patch_check_seamless() -> Value {
    serde_json::to_value(
        crate::modules::nirvana_cursor_patch::check_seamless_setup(),
    ).unwrap_or_default()
}

#[command]
pub fn nirvana_cursor_patch_setup_seamless() -> Value {
    serde_json::to_value(
        crate::modules::nirvana_cursor_patch::setup_seamless_environment(),
    ).unwrap_or_default()
}

#[command]
pub fn nirvana_cursor_patch_teardown_seamless() -> Value {
    serde_json::to_value(
        crate::modules::nirvana_cursor_patch::teardown_seamless_environment(),
    ).unwrap_or_default()
}

#[command]
pub fn nirvana_cursor_patch_guid_backup_info() -> Value {
    serde_json::to_value(
        crate::modules::nirvana_cursor_patch::get_machine_guid_backup_info(),
    ).unwrap_or_default()
}

#[command]
pub fn nirvana_cursor_patch_restore_guid() -> Value {
    serde_json::to_value(
        crate::modules::nirvana_cursor_patch::restore_original_machine_guid(),
    ).unwrap_or_default()
}

// ──────────────── IDE 进程管理 (nirvana_ide_process_manager) ────────────────

#[command]
pub fn nirvana_ide_is_running(ide_type: String) -> bool {
    crate::modules::nirvana_ide_process_manager::is_ide_running(&ide_type)
}

#[command]
pub fn nirvana_ide_shutdown(ide_type: String) -> Value {
    serde_json::to_value(
        crate::modules::nirvana_ide_process_manager::shutdown_ide(&ide_type),
    ).unwrap_or_default()
}

#[command]
pub fn nirvana_ide_launch(ide_type: String) -> Value {
    serde_json::to_value(
        crate::modules::nirvana_ide_process_manager::launch_ide(&ide_type),
    ).unwrap_or_default()
}

#[command]
pub fn nirvana_ide_restart(ide_type: String) -> Value {
    serde_json::to_value(
        crate::modules::nirvana_ide_process_manager::restart_ide(&ide_type),
    ).unwrap_or_default()
}

#[command]
pub fn nirvana_ide_all_status() -> Value {
    serde_json::to_value(
        crate::modules::nirvana_ide_process_manager::get_all_ide_status(),
    ).unwrap_or_default()
}

#[command]
pub fn nirvana_ide_get_version(ide_type: String) -> Value {
    serde_json::to_value(
        crate::modules::nirvana_ide_process_manager::get_ide_version(&ide_type),
    ).unwrap_or_default()
}

#[command]
pub fn nirvana_ide_detect_path(ide_type: String) -> Value {
    serde_json::to_value(
        crate::modules::nirvana_ide_process_manager::detect_ide_path(&ide_type),
    ).unwrap_or_default()
}

#[command]
pub fn nirvana_ide_ensure_stopped(ide_type: String) -> bool {
    crate::modules::nirvana_ide_process_manager::ensure_ide_stopped(&ide_type)
}

// ──────────────── 导入/导出 (nirvana_import_export) ────────────────

#[command]
pub fn nirvana_import_quick_parse(text: String, ide_type: String) -> Value {
    serde_json::to_value(
        crate::modules::nirvana_import_export::quick_parse_accounts(&text, &ide_type),
    ).unwrap_or_default()
}

#[command]
pub fn nirvana_import_quick_from_file(path: String, ide_type: String) -> Value {
    serde_json::to_value(
        crate::modules::nirvana_import_export::quick_import_from_file(&path, &ide_type),
    ).unwrap_or_default()
}

#[command]
pub fn nirvana_export_quick_json(accounts: Vec<Value>) -> String {
    let parsed: Vec<crate::modules::nirvana_import_export::ParsedAccount> = accounts.iter()
        .filter_map(|v| crate::modules::nirvana_import_export::account_from_json_value(v))
        .collect();
    crate::modules::nirvana_import_export::quick_export_to_json(&parsed)
}

#[command]
pub fn nirvana_export_quick_csv(accounts: Vec<Value>) -> String {
    let parsed: Vec<crate::modules::nirvana_import_export::ParsedAccount> = accounts.iter()
        .filter_map(|v| crate::modules::nirvana_import_export::account_from_json_value(v))
        .collect();
    crate::modules::nirvana_import_export::quick_export_to_csv(&parsed)
}

#[command]
pub fn nirvana_export_quick_text(accounts: Vec<Value>, separator: String) -> String {
    let parsed: Vec<crate::modules::nirvana_import_export::ParsedAccount> = accounts.iter()
        .filter_map(|v| crate::modules::nirvana_import_export::account_from_json_value(v))
        .collect();
    crate::modules::nirvana_import_export::quick_export_to_text(&parsed, &separator)
}

#[command]
pub fn nirvana_import_smart_detect(content: String, ide_type: String) -> Value {
    let (fmt, accounts) = crate::modules::nirvana_import_export::smart_detect_and_parse(&content, &ide_type);
    serde_json::json!({ "format": format!("{:?}", fmt), "accounts": accounts })
}

#[command]
pub fn nirvana_import_is_valid_email(email: String) -> bool {
    crate::modules::nirvana_import_export::is_valid_email(&email)
}

#[command]
pub fn nirvana_import_is_valid_api_key(key: String) -> bool {
    crate::modules::nirvana_import_export::is_valid_api_key_format(&key)
}

#[command]
pub fn nirvana_import_mask_api_key(key: String) -> String {
    crate::modules::nirvana_import_export::mask_api_key(&key)
}

// ──────────────── 无感换号 (nirvana_seamless_switch) ────────────────

#[command]
pub fn nirvana_seamless_check() -> Value {
    serde_json::to_value(
        crate::modules::nirvana_seamless_switch::check_seamless_setup(),
    ).unwrap_or_default()
}

#[command]
pub fn nirvana_seamless_patch_v7() -> Value {
    serde_json::to_value(
        crate::modules::nirvana_seamless_switch::patch_cursor_workbench_v7(),
    ).unwrap_or_default()
}

#[command]
pub fn nirvana_seamless_teardown() -> Value {
    serde_json::to_value(
        crate::modules::nirvana_seamless_switch::teardown_seamless_environment(),
    ).unwrap_or_default()
}

// ──────────────── Nirvana Proxy 桥（Qoder 无感组合） ────────────────

#[command]
pub fn nirvana_proxy_detect() -> Value {
    serde_json::to_value(crate::modules::nirvana_proxy_bridge::detect_install()).unwrap_or_default()
}

#[command]
pub fn nirvana_proxy_launch() -> Value {
    serde_json::to_value(crate::modules::nirvana_proxy_bridge::launch()).unwrap_or_default()
}

#[command]
pub fn nirvana_proxy_combo_status() -> Value {
    serde_json::to_value(crate::modules::nirvana_proxy_bridge::combo_status()).unwrap_or_default()
}

#[command]
pub fn nirvana_proxy_prepare_qoder() -> Value {
    serde_json::to_value(crate::modules::nirvana_proxy_bridge::prepare_qoder_combo()).unwrap_or_default()
}

#[command]
pub fn nirvana_qoder_pull_account(account_type: Option<String>, use_points: Option<bool>) -> Value {
    crate::modules::nirvana_qoder::pull_account(account_type, use_points)
}

#[command]
pub fn nirvana_proxy_feed_wuyou_qoder(
    account_type: Option<String>,
    use_points: Option<bool>,
) -> Value {
    serde_json::to_value(crate::modules::nirvana_proxy_bridge::feed_wuyou_qoder_into_proxy_pool(
        account_type,
        use_points,
    ))
    .unwrap_or_default()
}

// ──────────────── Cursor IPC 高级 (nirvana_cursor_ipc) ────────────────

#[command]
pub fn nirvana_cursor_ipc_accounts_list(filter_type: Option<String>) -> Value {
    crate::modules::nirvana_cursor_ipc::handle_accounts_list(filter_type)
}

#[command]
pub fn nirvana_cursor_ipc_accounts_stats() -> Value {
    crate::modules::nirvana_cursor_ipc::handle_accounts_stats()
}

#[command]
pub fn nirvana_cursor_ipc_accounts_add(email: String, password: String, options: Option<Value>) -> Value {
    crate::modules::nirvana_cursor_ipc::handle_accounts_add(email, password, options)
}

#[command]
pub fn nirvana_cursor_ipc_accounts_delete(email: String) -> Value {
    crate::modules::nirvana_cursor_ipc::handle_accounts_delete(email)
}

#[command]
pub fn nirvana_cursor_ipc_cloud_pull() -> Value {
    crate::modules::nirvana_cursor_ipc::handle_cloud_pull()
}

#[command]
pub fn nirvana_cursor_ipc_import_with_token(email: String, password: String) -> Value {
    crate::modules::nirvana_cursor_ipc::handle_import_with_token(email, password)
}

#[command]
pub async fn nirvana_cursor_ipc_accounts_switch(email: String) -> Value {
    crate::modules::nirvana_cursor_ipc::handle_accounts_switch(email).await
}

#[command]
pub async fn nirvana_cursor_ipc_switch_with_token(email: String, access_token: String, refresh_token: String) -> Value {
    crate::modules::nirvana_cursor_ipc::handle_accounts_switch_with_token(email, access_token, refresh_token).await
}

#[command]
pub async fn nirvana_cursor_ipc_batch_verify(accounts: Vec<Value>) -> Value {
    crate::modules::nirvana_cursor_ipc::handle_batch_verify(accounts).await
}

#[command]
pub async fn nirvana_cursor_ipc_get_usage(session_token: String) -> Value {
    crate::modules::nirvana_cursor_ipc::handle_get_usage(session_token).await
}

#[command]
pub async fn nirvana_cursor_ipc_batch_get_usage(accounts: Vec<Value>) -> Value {
    crate::modules::nirvana_cursor_ipc::handle_batch_get_usage(accounts).await
}

#[command]
pub async fn nirvana_cursor_ipc_batch_get_info(accounts: Vec<Value>) -> Value {
    crate::modules::nirvana_cursor_ipc::handle_batch_get_info(accounts).await
}

#[command]
pub fn nirvana_cursor_ipc_reset_status(emails: Vec<String>) -> Value {
    crate::modules::nirvana_cursor_ipc::handle_accounts_reset_status(emails)
}

#[command]
pub fn nirvana_cursor_ipc_cleaner_status() -> Value {
    crate::modules::nirvana_cursor_ipc::handle_cleaner_get_status()
}
