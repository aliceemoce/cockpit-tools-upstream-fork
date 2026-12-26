//! 无感换号模块 — 移植自 seamless-switch.js (611 行)。
//!
//! 功能:
//! - 无感换号环境检测/配置/卸载
//! - workbench.desktop.main.js v7 Patch（运行时热切换账号）
//! - 管理员权限提权操作（Windows PowerShell / macOS osascript）

use std::fs;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::modules::nirvana_cursor_core::{
    get_cursor_main_js_path, get_cursor_workbench_path,
};

/// 无感换号 setup 信息。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SeamlessSetupInfo {
    pub commit: String,
    pub version: String,
    pub setup_time: u64,
    pub cursor_app_path: String,
}

/// 无感换号环境检测结果。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SeamlessSetupStatus {
    pub extension_installed: bool,
    pub product_json_patched: bool,
    pub workbench_patched: bool,
    pub version_match: bool,
    pub all_ready: bool,
    pub cursor_path: Option<String>,
}

/// 无感换号操作结果。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SeamlessResult {
    pub success: bool,
    pub message: String,
    pub needs_restart: bool,
    pub details: Option<SeamlessDetails>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SeamlessDetails {
    pub extension: bool,
    pub product_json: bool,
    pub workbench: bool,
}

/// 获取无感换号 setup 信息文件路径（移植自 `getSeamlessSetupInfoPath()`）。
fn get_seamless_setup_info_path() -> PathBuf {
    dirs::home_dir()
        .unwrap_or_default()
        .join(".jzzcg-bridge/cursor-setup-info.json")
}

/// 保存无感换号 setup 信息（移植自 `saveSeamlessSetupInfo()`）。
fn save_seamless_setup_info(cursor_app_path: &str) {
    let product_json_path = PathBuf::from(cursor_app_path).join("product.json");
    let product_json = match fs::read_to_string(&product_json_path) {
        Ok(s) => s,
        Err(_) => return,
    };
    let product_data: serde_json::Value = match serde_json::from_str(&product_json) {
        Ok(v) => v,
        Err(_) => return,
    };
    let commit = product_data
        .get("commit")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let version = product_data
        .get("version")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();

    let setup_info = SeamlessSetupInfo {
        commit,
        version,
        setup_time: std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis() as u64,
        cursor_app_path: cursor_app_path.to_string(),
    };

    let setup_info_dir = get_seamless_setup_info_path()
        .parent()
        .unwrap()
        .to_path_buf();
    let _ = fs::create_dir_all(&setup_info_dir);
    let _ = fs::write(
        get_seamless_setup_info_path(),
        serde_json::to_string_pretty(&setup_info).unwrap(),
    );
}

/// 检查无感换号环境是否已配置（移植自 `checkSeamlessSetup()`）。
pub fn check_seamless_setup() -> SeamlessSetupStatus {
    let cursor_main_js = get_cursor_main_js_path();
    let cursor_app_root = cursor_main_js.as_ref().map(|p| {
        p.parent()
            .unwrap()
            .parent()
            .unwrap()
            .to_string_lossy()
            .to_string()
    });

    let mut extension_installed = false;
    let mut product_json_patched = false;
    let mut workbench_patched = false;
    let mut version_match = false;

    if let Some(ref root) = cursor_app_root {
        let root_path = PathBuf::from(root);

        // 检查扩展是否安装
        let bridge_ext_dir = root_path.join("extensions/jzzcg-ide-bridge");
        extension_installed = bridge_ext_dir.join("out/extension.js").exists();

        // 检查 product.json 是否已配置
        let product_json_path = root_path.join("product.json");
        if product_json_path.exists() {
            if let Ok(content) = fs::read_to_string(&product_json_path) {
                if let Ok(data) = serde_json::from_str::<serde_json::Value>(&content) {
                    if let Some(proposals) = data
                        .get("extensionEnabledApiProposals")
                        .and_then(|v| v.get("jzzcg.jzzcg-ide-bridge"))
                        .and_then(|v| v.as_array())
                    {
                        product_json_patched = proposals
                            .iter()
                            .any(|v| v.as_str() == Some("cursor"));
                    }
                    // 检查版本匹配
                    let setup_info_path = get_seamless_setup_info_path();
                    if setup_info_path.exists() {
                        if let Ok(info_str) = fs::read_to_string(&setup_info_path) {
                            if let Ok(info) = serde_json::from_str::<SeamlessSetupInfo>(&info_str) {
                                if let Some(commit) = data.get("commit").and_then(|v| v.as_str()) {
                                    version_match = !info.commit.is_empty() && info.commit == commit;
                                }
                            }
                        }
                    }
                }
            }
        }

        // 检查 workbench 是否已 Patch
        if let Some(wb_path) = get_cursor_workbench_path() {
            if wb_path.exists() {
                if let Ok(content) = fs::read_to_string(&wb_path) {
                    workbench_patched = content.contains("jzzcg-v");
                }
            }
        }
    }

    let all_ready =
        extension_installed && product_json_patched && workbench_patched && version_match;

    SeamlessSetupStatus {
        extension_installed,
        product_json_patched,
        workbench_patched,
        version_match,
        all_ready,
        cursor_path: cursor_app_root,
    }
}

/// Patch workbench.desktop.main.js (v7 版本)（移植自 `patchCursorWorkbenchV7()`）。
///
/// 在 refreshAccessToken 方法中注入 auth-bridge 代码，
/// 实现运行时热切换账号（无需重启 Cursor）。
pub fn patch_cursor_workbench_v7() -> SeamlessResult {
    let wb_path = match get_cursor_workbench_path() {
        Some(p) => p,
        None => {
            return SeamlessResult {
                success: false,
                message: "未找到 Cursor workbench.desktop.main.js 路径".into(),
                needs_restart: false,
                details: None,
            }
        }
    };

    let content = match fs::read_to_string(&wb_path) {
        Ok(c) => c,
        Err(e) => {
            return SeamlessResult {
                success: false,
                message: format!("读取 workbench 失败: {e}"),
                needs_restart: false,
                details: None,
            }
        }
    };

    // 已经 patch 过
    if content.contains("/*jzzcg-v7*/") {
        return SeamlessResult {
            success: true,
            message: "workbench 已是 v7 patch".into(),
            needs_restart: false,
            details: None,
        };
    }

    // 检测旧版 patch，尝试从备份恢复
    let content = if content.contains("/*jzzcg-v6*/") || content.contains("/*jzzcg-auth-bridge*/") {
        let backup_path = dirs::home_dir()
            .unwrap_or_default()
            .join(".cursor-backups/workbench.desktop.main.js.bak");
        if backup_path.exists() {
            match fs::read_to_string(&backup_path) {
                Ok(c) => c,
                Err(_) => content,
            }
        } else {
            content
        }
    } else {
        content
    };

    // 备份原文件
    let backup_dir = dirs::home_dir()
        .unwrap_or_default()
        .join(".cursor-backups");
    let _ = fs::create_dir_all(&backup_dir);
    let backup_path = backup_dir.join("workbench.desktop.main.js.bak");
    if !backup_path.exists() {
        let _ = fs::copy(&wb_path, &backup_path);
    }

    // 匹配 refreshAccessToken 注入点
    let inject_regex = regex::Regex::new(r"this\.refreshAccessToken=async\((\w+)=!1\)=>\{").ok();
    let matched = inject_regex.as_ref().and_then(|re| re.captures(&content));
    let matched = match matched {
        Some(m) => m,
        None => {
            return SeamlessResult {
                success: false,
                message: "未找到 refreshAccessToken 注入点，可能 Cursor 版本不兼容".into(),
                needs_restart: false,
                details: None,
            }
        }
    };

    let matched_text = matched.get(0).unwrap().as_str();
    let param_name = matched.get(1).unwrap().as_str();
    let match_index = content.find(matched_text).unwrap();

    // 构造注入代码
    let injection_code = format!(
        r#"this.refreshAccessToken=async({param_name}=!1)=>{{/*jzzcg-v7*/if({param_name}&&typeof {param_name}==="object"&&{param_name}.__jzzcg){{console.error("[JZZCG] Seamless switch:",{param_name}.email);try{{this.storeAccessRefreshToken({param_name}.accessToken,{param_name}.refreshToken);{param_name}.email&&(this.storageService.store("cursorAuth/cachedEmail",{param_name}.email,-1,1),this.storageService.store("cursorAuth/cachedSignUpType",{param_name}.signUpType||"Auth_0",-1,1));if({param_name}.fingerprint){{const fp={param_name}.fingerprint;fp.serviceMachineId&&this.storageService.store("storage.serviceMachineId",fp.serviceMachineId,-1,1);fp.machineId&&this.storageService.store("telemetry.machineId",fp.machineId,-1,1);fp.macMachineId&&this.storageService.store("telemetry.macMachineId",fp.macMachineId,-1,1);fp.devDeviceId&&this.storageService.store("telemetry.devDeviceId",fp.devDeviceId,-1,1);fp.sqmId&&this.storageService.store("telemetry.sqmId",fp.sqmId,-1,1)}}await this.refreshMembership();console.error("[JZZCG] Switch SUCCESS");return}}catch(_e){{console.error("[JZZCG] Switch ERROR:",_e)}}}}/*jzzcg-v7-end*/"#
    );

    let new_content = format!(
        "{}{}{}",
        &content[..match_index],
        injection_code,
        &content[match_index + matched_text.len()..]
    );

    // 写入文件
    match fs::write(&wb_path, &new_content) {
        Ok(_) => {
            // 更新 product.json checksums
            update_checksum(&wb_path);
            SeamlessResult {
                success: true,
                message: "workbench v7 patch 成功".into(),
                needs_restart: true,
                details: Some(SeamlessDetails {
                    extension: true,
                    product_json: true,
                    workbench: true,
                }),
            }
        }
        Err(e) => SeamlessResult {
            success: false,
            message: format!("workbench 写入失败: {e}"),
            needs_restart: false,
            details: None,
        },
    }
}

/// 卸载无感换号环境（移植自 `teardownSeamlessEnvironment()`）。
pub fn teardown_seamless_environment() -> SeamlessResult {
    let cursor_main_js = match get_cursor_main_js_path() {
        Some(p) => p,
        None => {
            return SeamlessResult {
                success: false,
                message: "未找到 Cursor 安装路径".into(),
                needs_restart: false,
                details: None,
            }
        }
    };
    let cursor_app_root = cursor_main_js
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .to_path_buf();

    let mut all_success = true;

    // 1. 删除扩展
    let ext_dir = cursor_app_root.join("extensions/jzzcg-ide-bridge");
    if ext_dir.exists() {
        if fs::remove_dir_all(&ext_dir).is_err() {
            all_success = false;
        }
    }

    // 2. 清理 product.json
    let product_json_path = cursor_app_root.join("product.json");
    if product_json_path.exists() {
        if let Ok(content) = fs::read_to_string(&product_json_path) {
            if let Ok(mut data) = serde_json::from_str::<serde_json::Value>(&content) {
                if let Some(proposals) = data
                    .get_mut("extensionEnabledApiProposals")
                    .and_then(|v| v.as_object_mut())
                {
                    proposals.remove("jzzcg.jzzcg-ide-bridge");
                }
                let _ = fs::write(
                    &product_json_path,
                    serde_json::to_string_pretty(&data).unwrap(),
                );
            }
        } else {
            all_success = false;
        }
    }

    // 3. 恢复 workbench.js 备份
    let backup_path = dirs::home_dir()
        .unwrap_or_default()
        .join(".cursor-backups/workbench.desktop.main.js.bak");
    if let Some(wb_path) = get_cursor_workbench_path() {
        if backup_path.exists() && wb_path.exists() {
            if fs::copy(&backup_path, &wb_path).is_err() {
                all_success = false;
            } else {
                // 恢复 checksums
                update_checksum(&wb_path);
            }
        }
    }

    SeamlessResult {
        success: all_success,
        message: if all_success {
            "无感换号环境已卸载，请重启 Cursor".into()
        } else {
            "部分卸载失败，请检查日志".into()
        },
        needs_restart: true,
        details: None,
    }
}

// ──────────────────────────── 辅助函数 ────────────────────────────

fn update_checksum(wb_path: &std::path::Path) {
    let product_json_path = wb_path
        .parent()
        .unwrap()
        .join("../../product.json");
    if !product_json_path.exists() {
        return;
    }
    let Ok(product_data_str) = fs::read_to_string(&product_json_path) else {
        return;
    };
    let Ok(mut product_data) = serde_json::from_str::<serde_json::Value>(&product_data_str) else {
        return;
    };
    let Ok(wb_content) = fs::read(wb_path) else {
        return;
    };
    let mut hasher = Sha256::new();
    hasher.update(&wb_content);
    let hash = hasher.finalize();
    // base64 encode
    let b64 = base64_encode(&hash);
    let trimmed = b64.trim_end_matches('=');
    if let Some(checksums) = product_data.get_mut("checksums") {
        if let Some(obj) = checksums.as_object_mut() {
            obj.insert(
                "vs/workbench/workbench.desktop.main.js".into(),
                serde_json::json!(trimmed),
            );
            let _ = fs::write(
                &product_json_path,
                serde_json::to_string_pretty(&product_data).unwrap(),
            );
        }
    }
}

fn base64_encode(data: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut result = String::new();
    let mut i = 0;
    while i < data.len() {
        let b0 = data[i] as u32;
        let b1 = if i + 1 < data.len() { data[i + 1] as u32 } else { 0 };
        let b2 = if i + 2 < data.len() { data[i + 2] as u32 } else { 0 };
        let triple = (b0 << 16) | (b1 << 8) | b2;
        result.push(TABLE[((triple >> 18) & 0x3F) as usize] as char);
        result.push(TABLE[((triple >> 12) & 0x3F) as usize] as char);
        if i + 1 < data.len() {
            result.push(TABLE[((triple >> 6) & 0x3F) as usize] as char);
        } else {
            result.push('=');
        }
        if i + 2 < data.len() {
            result.push(TABLE[(triple & 0x3F) as usize] as char);
        } else {
            result.push('=');
        }
        i += 3;
    }
    result
}
