use cockpit_core::modules::dpapi::decrypt_dpapi_payload;
use cockpit_core::modules::patcher::{
    generate_deterministic_machine_ids, patch_cursor_main_js, patch_kiro_main_js,
    restore_cursor_main_js, restore_kiro_main_js, DeterministicMachineIds,
};
use std::path::PathBuf;

#[tauri::command]
pub fn generate_machine_ids(seed: String) -> DeterministicMachineIds {
    generate_deterministic_machine_ids(&seed)
}

#[tauri::command]
pub fn patch_cursor(main_js_path: String) -> Result<bool, String> {
    let path = PathBuf::from(main_js_path);
    patch_cursor_main_js(&path).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn restore_cursor(main_js_path: String) -> Result<bool, String> {
    let path = PathBuf::from(main_js_path);
    restore_cursor_main_js(&path).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn patch_kiro(main_js_path: String) -> Result<bool, String> {
    let path = PathBuf::from(main_js_path);
    patch_kiro_main_js(&path).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn restore_kiro(main_js_path: String) -> Result<bool, String> {
    let path = PathBuf::from(main_js_path);
    restore_kiro_main_js(&path).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn decrypt_warp_dpapi(encrypted_base64: String) -> Result<String, String> {
    let encrypted_bytes = base64::Engine::decode(
        &base64::engine::general_purpose::STANDARD,
        &encrypted_base64,
    )
    .map_err(|e| format!("Base64 decode error: {}", e))?;

    let decrypted = decrypt_dpapi_payload(&encrypted_bytes).map_err(|e| e.to_string())?;
    String::from_utf8(decrypted).map_err(|e| format!("UTF-8 conversion error: {}", e))
}
