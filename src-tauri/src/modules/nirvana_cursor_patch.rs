// nirvana_cursor_patch.rs — Cursor main.js / workbench.js Patch + 无感换号环境
// 移植自 main_restored.js:22432-23585
// 功能: patchCursorMachineId, patchCursorWorkbench(v6), patchCursorWorkbenchV7,
//       restoreCursorMainJs, setupSeamlessEnvironment, teardownSeamlessEnvironment,
//       checkSeamlessSetup, getMachineGuidBackupInfo, restoreOriginalMachineGuid

use std::path::{Path, PathBuf};
use std::fs;
use serde::{Deserialize, Serialize};
use regex::Regex;

/// Patch 操作结果
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PatchResult {
    pub success: bool,
    pub message: String,
    pub patched: bool,
}

/// 无感换号环境配置结果
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SeamlessResult {
    pub success: bool,
    pub message: String,
    pub needs_restart: bool,
    pub details: Option<SeamlessDetails>,
}

/// 无感换号环境详细状态
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SeamlessDetails {
    pub extension: bool,
    pub product_json: bool,
    pub workbench: bool,
}

/// 无感换号环境检查信息
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SeamlessSetupInfo {
    pub extension_installed: bool,
    pub product_json_patched: bool,
    pub workbench_patched: bool,
    pub version_match: bool,
    pub all_ready: bool,
    pub cursor_app_path: Option<String>,
}

/// MachineGuid 备份信息
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MachineGuidBackupInfo {
    pub success: bool,
    pub backups: Vec<BackupEntry>,
    pub has_mac_backup: bool,
}

/// 单个备份条目
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BackupEntry {
    pub file: String,
    pub timestamp: String,
    pub guid: String,
}

/// 恢复结果
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RestoreResult {
    pub success: bool,
    pub message: String,
}

// ─── 路径获取 (内部) ─────────────────────────────────────────────────────

/// 获取 Cursor main.js 路径（patch 模块内部版本）
fn patch_get_main_js_path() -> Option<PathBuf> {
    let candidates: Vec<PathBuf> = if cfg!(target_os = "macos") {
        vec![PathBuf::from("/Applications/Cursor.app/Contents/Resources/app/out/main.js")]
    } else if cfg!(target_os = "windows") {
        let la = std::env::var("LOCALAPPDATA").unwrap_or_default();
        let pf = std::env::var("PROGRAMFILES").unwrap_or_default();
        let px = std::env::var("PROGRAMFILES(X86)").unwrap_or_default();
        vec![
            PathBuf::from(&la).join("Programs/Cursor/resources/app/out/main.js"),
            PathBuf::from(&la).join("Cursor/resources/app/out/main.js"),
            PathBuf::from(&pf).join("Cursor/resources/app/out/main.js"),
            PathBuf::from(&px).join("Cursor/resources/app/out/main.js"),
        ]
    } else {
        vec![
            PathBuf::from("/opt/Cursor/resources/app/out/main.js"),
            PathBuf::from("/usr/share/cursor/resources/app/out/main.js"),
        ]
    };
    for c in &candidates {
        if c.exists() {
            tracing::info!("[getCursorMainJsPath] 使用默认路径: {:?}", c);
            return Some(c.clone());
        }
    }
    None
}

/// 获取 Cursor workbench 路径（内部版本）
fn patch_get_workbench_path() -> Option<PathBuf> {
    let main_js = patch_get_main_js_path()?;
    let wb = main_js.parent()?.join("vs").join("workbench").join("workbench.desktop.main.js");
    if wb.exists() { Some(wb) } else { None }
}

/// 获取 Cursor 应用根目录
fn get_cursor_app_root() -> Option<PathBuf> {
    let main_js = patch_get_main_js_path()?;
    main_js.parent()?.parent()?.parent().map(|p| p.to_path_buf())
}

// ─── main.js Patch ─────────────────────────────────────────────────────────

/// Patch Cursor main.js
pub fn patch_cursor_machine_id() -> PatchResult {
    tracing::info!("开始 Patch Cursor main.js...");
    let main_js_path = match patch_get_main_js_path() {
        Some(p) => p,
        None => return PatchResult { success: false, message: "未找到 Cursor 安装路径".into(), patched: false },
    };
    let content = match fs::read_to_string(&main_js_path) {
        Ok(c) => c,
        Err(e) => return PatchResult { success: false, message: format!("读取失败: {}", e), patched: false },
    };
    if content.contains("/*csp1*/") || content.contains("/*csp2*/") {
        return PatchResult { success: true, message: "main.js 已经 patch 过".into(), patched: false };
    }
    if content.contains("async getMachineId(){return this._telemetryService.machineId}") {
        return PatchResult { success: true, message: "新版 Cursor 无需 Patch".into(), patched: false };
    }
    backup_file(&main_js_path, "main.js.bak");
    let mut patched = content.clone();
    let mut items = Vec::new();
    let machine_id = uuid::Uuid::new_v4().to_string();
    let mac_address = generate_mac_address();
    let device_id = uuid::Uuid::new_v4().to_string();

    // MachineId (csp1)
    if let Ok(re) = Regex::new(r"=.{0,50}timeout.{0,10}5e3.*?,") {
        if re.is_match(&patched) {
            patched = re.replace(&patched, format!("=/*csp1*/\"{}\"/*1csp*/,", machine_id)).to_string();
            items.push("MachineId");
        }
    }
    // MacAddress (csp2)
    if let Ok(re) = Regex::new(r"(function .{0,50}\{).{0,300}Unable to retrieve mac address.*?(\})") {
        if re.is_match(&patched) {
            patched = re.replace(&patched, format!("$1return/*csp2*/\"{}\"/*2csp*/;$2", mac_address)).to_string();
            items.push("MacAddress");
        }
    }
    // DeviceId (csp4)
    if let Ok(re) = Regex::new(r"return.{0,50}vscode/deviceid.*?getDeviceId\(\)") {
        if re.is_match(&patched) {
            patched = re.replace(&patched, format!("return/*csp4*/\"{}\"/*4csp*/", device_id)).to_string();
            items.push("DeviceId");
        }
    }
    // getMachineId/getMacMachineId fallback
    for (pat, rep, name) in &[
        (r"async getMachineId\(\)\{return[^}]*?\?\?([^}]+)\}", "async getMachineId(){return $1}", "getMachineId"),
        (r"async getMacMachineId\(\)\{return[^}]*?\?\?([^}]+)\}", "async getMacMachineId(){return $1}", "getMacMachineId"),
    ] {
        if let Ok(re) = Regex::new(pat) {
            let new_c = re.replace(&patched, *rep).to_string();
            if new_c != patched { items.push(*name); patched = new_c; }
        }
    }
    if items.is_empty() {
        return PatchResult { success: true, message: "未找到需要 patch 的模式".into(), patched: false };
    }
    tracing::info!("将要 Patch: {}", items.join(", "));
    match write_file_with_fallback(&main_js_path, &patched) {
        Ok(_) => PatchResult { success: true, message: format!("Patch 成功: {}", items.join(", ")), patched: true },
        Err(_) => PatchResult { success: true, message: "main.js 写入失败，已跳过".into(), patched: false },
    }
}

/// 恢复 main.js 备份
pub fn restore_cursor_main_js() -> RestoreResult {
    let main_js_path = match patch_get_main_js_path() {
        Some(p) => p,
        None => return RestoreResult { success: false, message: "未找到 Cursor 安装路径".into() },
    };
    let home = dirs::home_dir().unwrap_or_default();
    let inline_bak = main_js_path.with_extension("js.bak");
    let safe_bak = home.join(".cursor-backups").join("main.js.bak");
    let bak = if inline_bak.exists() { inline_bak } else if safe_bak.exists() { safe_bak } else {
        return RestoreResult { success: false, message: "未找到备份文件".into() };
    };
    match fs::copy(&bak, &main_js_path) {
        Ok(_) => { tracing::info!("已恢复 main.js 备份"); RestoreResult { success: true, message: "已恢复备份".into() } }
        Err(e) => RestoreResult { success: false, message: e.to_string() },
    }
}

// ─── workbench.js Patch (v6) ──────────────────────────────────────────────

/// Patch workbench v6 — 注入 auth-bridge
pub fn patch_cursor_workbench_v6() -> PatchResult {
    tracing::info!("开始 Patch workbench v6...");
    let wb_path = match patch_get_workbench_path() {
        Some(p) => p,
        None => return PatchResult { success: false, message: "未找到 workbench 路径".into(), patched: false },
    };
    let content = match fs::read_to_string(&wb_path) {
        Ok(c) => c,
        Err(e) => return PatchResult { success: false, message: format!("读取失败: {}", e), patched: false },
    };
    if content.contains("/*jzzcg-auth-bridge*/") {
        return PatchResult { success: true, message: "workbench 已经 patch 过".into(), patched: false };
    }
    backup_file(&wb_path, "workbench.desktop.main.js.bak");
    let inject = "this.logout=";
    let pos = match content.find(inject) {
        Some(p) => p,
        None => return PatchResult { success: false, message: "未找到 this.logout= 注入点".into(), patched: false },
    };
    let bridge = r#"/*jzzcg-auth-bridge*/globalThis.__cursorAuthBridge={switchAccount:(at,rt,em,st)=>{this.storeAccessRefreshToken(at,rt);em&&(this.storageService.store("cursorAuth/cachedEmail",em,-1,1),this.storageService.store("cursorAuth/cachedSignUpType",st||"Auth_0",-1,1));this.refreshMembership()}},/*jzzcg-auth-bridge-end*/"#;
    let mut new_content = content[..pos].to_string();
    new_content.push_str(bridge);
    new_content.push_str(&content[pos..]);
    match write_file_with_fallback(&wb_path, &new_content) {
        Ok(_) => PatchResult { success: true, message: "workbench v6 patch 成功".into(), patched: true },
        Err(_) => PatchResult { success: true, message: "workbench 写入失败，已跳过".into(), patched: false },
    }
}

// ─── workbench.js Patch (v7) ──────────────────────────────────────────────

/// Patch workbench v7 — 注入 refreshAccessToken 热切换
pub fn patch_cursor_workbench_v7() -> PatchResult {
    tracing::info!("[Seamless] 开始 Patch workbench v7...");
    let wb_path = match patch_get_workbench_path() {
        Some(p) => p,
        None => return PatchResult { success: false, message: "未找到 workbench 路径".into(), patched: false },
    };
    let mut content = match fs::read_to_string(&wb_path) {
        Ok(c) => c,
        Err(e) => return PatchResult { success: false, message: format!("读取失败: {}", e), patched: false },
    };
    if content.contains("/*jzzcg-v7*/") {
        return PatchResult { success: true, message: "workbench 已是 v7 patch".into(), patched: false };
    }
    if content.contains("/*jzzcg-v6*/") || content.contains("/*jzzcg-auth-bridge*/") {
        let home = dirs::home_dir().unwrap_or_default();
        let bak = home.join(".cursor-backups").join("workbench.desktop.main.js.bak");
        if bak.exists() {
            content = fs::read_to_string(&bak).unwrap_or(content);
            tracing::info!("[Seamless] 已从备份恢复干净版本");
        }
    }
    backup_file(&wb_path, "workbench.desktop.main.js.bak");
    let re = Regex::new(r"this\.refreshAccessToken=async\((\w+)=!1\)=>\{").unwrap();
    let caps = match re.captures(&content) {
        Some(c) => c,
        None => return PatchResult { success: false, message: "未找到 refreshAccessToken 注入点".into(), patched: false },
    };
    let full_match = caps.get(0).unwrap().as_str();
    let p = caps.get(1).unwrap().as_str();
    let match_pos = content.find(full_match).unwrap();
    tracing::info!("[Seamless] 找到 refreshAccessToken，参数名: {}", p);

    let injection = format!(
        "this.refreshAccessToken=async({p}=!1)=>{{/*jzzcg-v7*/if({p}&&typeof {p}===\"object\"&&{p}.__jzzcg){{console.error(\"[JZZCG] Seamless switch:\",{p}.email);try{{this.storeAccessRefreshToken({p}.accessToken,{p}.refreshToken);{p}.email&&(this.storageService.store(\"cursorAuth/cachedEmail\",{p}.email,-1,1),this.storageService.store(\"cursorAuth/cachedSignUpType\",{p}.signUpType||\"Auth_0\",-1,1));if({p}.fingerprint){{const fp={p}.fingerprint;fp.serviceMachineId&&this.storageService.store(\"storage.serviceMachineId\",fp.serviceMachineId,-1,1);fp.machineId&&this.storageService.store(\"telemetry.machineId\",fp.machineId,-1,1);fp.macMachineId&&this.storageService.store(\"telemetry.macMachineId\",fp.macMachineId,-1,1);fp.devDeviceId&&this.storageService.store(\"telemetry.devDeviceId\",fp.devDeviceId,-1,1);fp.sqmId&&this.storageService.store(\"telemetry.sqmId\",fp.sqmId,-1,1)}}await this.refreshMembership();console.error(\"[JZZCG] Switch SUCCESS\");return}}catch(_e){{console.error(\"[JZZCG] Switch ERROR:\",_e)}}}}/*jzzcg-v7-end*/"
    );
    let new_content = format!("{}{}{}", &content[..match_pos], injection, &content[match_pos + full_match.len()..]);
    match write_file_with_fallback(&wb_path, &new_content) {
        Ok(_) => {
            update_product_json_checksums(&wb_path);
            PatchResult { success: true, message: "workbench v7 patch 成功".into(), patched: true }
        }
        Err(_) => PatchResult { success: false, message: "workbench 写入失败".into(), patched: false },
    }
}

// ─── 无感换号环境 ─────────────────────────────────────────────────────────

/// 检查无感换号环境配置状态
pub fn check_seamless_setup() -> SeamlessSetupInfo {
    let app_root = get_cursor_app_root();
    let mut info = SeamlessSetupInfo {
        extension_installed: false, product_json_patched: false,
        workbench_patched: false, version_match: false, all_ready: false,
        cursor_app_path: app_root.as_ref().map(|p| p.to_string_lossy().to_string()),
    };
    let app_root = match app_root { Some(r) => r, None => return info };
    let ext_dir = app_root.join("extensions").join("jzzcg-ide-bridge");
    info.extension_installed = ext_dir.join("out").join("extension.js").exists();
    let pj_path = app_root.join("product.json");
    if pj_path.exists() {
        if let Ok(content) = fs::read_to_string(&pj_path) {
            if let Ok(val) = serde_json::from_str::<serde_json::Value>(&content) {
                if let Some(proposals) = val.get("extensionEnabledApiProposals").and_then(|p| p.get("jzzcg.jzzcg-ide-bridge")) {
                    if let Some(arr) = proposals.as_array() {
                        info.product_json_patched = arr.iter().any(|v| v.as_str() == Some("cursor"));
                    }
                }
                let setup_path = get_seamless_setup_info_path();
                if setup_path.exists() {
                    if let Ok(sc) = fs::read_to_string(&setup_path) {
                        if let Ok(sv) = serde_json::from_str::<serde_json::Value>(&sc) {
                            let saved = sv.get("commit").and_then(|c| c.as_str()).unwrap_or("");
                            let curr = val.get("commit").and_then(|c| c.as_str()).unwrap_or("");
                            if !saved.is_empty() && saved == curr { info.version_match = true; }
                        }
                    }
                }
            }
        }
    }
    if let Some(wb) = patch_get_workbench_path() {
        if wb.exists() {
            if let Ok(c) = fs::read_to_string(&wb) { info.workbench_patched = c.contains("jzzcg-v"); }
        }
    }
    info.all_ready = info.extension_installed && info.product_json_patched && info.workbench_patched && info.version_match;
    info
}

/// 配置无感换号环境
pub fn setup_seamless_environment() -> SeamlessResult {
    tracing::info!("[Seamless] 开始配置无感换号环境...");
    let app_root = match get_cursor_app_root() {
        Some(r) => r,
        None => return SeamlessResult { success: false, message: "未找到 Cursor 安装路径".into(), needs_restart: false, details: Some(SeamlessDetails { extension: false, product_json: false, workbench: false }) },
    };
    let mut details = SeamlessDetails { extension: false, product_json: false, workbench: false };
    #[cfg(target_os = "windows")]
    if !is_directory_writable(&app_root) {
        return SeamlessResult { success: false, message: "需要管理员权限".into(), needs_restart: false, details: Some(details) };
    }
    // product.json
    let pj_path = app_root.join("product.json");
    if pj_path.exists() {
        if let Ok(content) = fs::read_to_string(&pj_path) {
            if let Ok(mut val) = serde_json::from_str::<serde_json::Value>(&content) {
                if val.get("extensionEnabledApiProposals").is_none() { val["extensionEnabledApiProposals"] = serde_json::json!({}); }
                if let Some(obj) = val["extensionEnabledApiProposals"].as_object_mut() {
                    let key = "jzzcg.jzzcg-ide-bridge";
                    let mut arr = obj.get(key).and_then(|v| v.as_array()).cloned().unwrap_or_default();
                    if !arr.iter().any(|v| v.as_str() == Some("cursor")) { arr.push(serde_json::json!("cursor")); }
                    obj.insert(key.to_string(), serde_json::json!(arr));
                    if let Ok(j) = serde_json::to_string_pretty(&val) { let _ = fs::write(&pj_path, j); }
                }
                details.product_json = true;
            }
        }
    }
    // workbench
    let wb_r = patch_cursor_workbench_v7();
    details.workbench = wb_r.success;
    let ok = details.extension && details.product_json && details.workbench;
    if ok { save_seamless_setup_info(&app_root); }
    SeamlessResult { success: ok, message: if ok { "无感换号环境配置成功，请重启 Cursor".into() } else { "部分配置失败".into() }, needs_restart: true, details: Some(details) }
}

/// 卸载无感换号环境
pub fn teardown_seamless_environment() -> SeamlessResult {
    tracing::info!("[Seamless] 开始卸载无感换号环境...");
    let app_root = match get_cursor_app_root() {
        Some(r) => r,
        None => return SeamlessResult { success: false, message: "未找到 Cursor 安装路径".into(), needs_restart: false, details: None },
    };
    let mut ok = true;
    let ext_dir = app_root.join("extensions").join("jzzcg-ide-bridge");
    if ext_dir.exists() { if let Err(e) = fs::remove_dir_all(&ext_dir) { tracing::error!("删除扩展失败: {}", e); ok = false; } }
    let pj_path = app_root.join("product.json");
    if pj_path.exists() {
        if let Ok(c) = fs::read_to_string(&pj_path) {
            if let Ok(mut v) = serde_json::from_str::<serde_json::Value>(&c) {
                if let Some(p) = v.get_mut("extensionEnabledApiProposals").and_then(|p| p.as_object_mut()) { p.remove("jzzcg.jzzcg-ide-bridge"); }
                if let Ok(j) = serde_json::to_string_pretty(&v) { let _ = fs::write(&pj_path, j); }
            }
        }
    }
    let home = dirs::home_dir().unwrap_or_default();
    let bak = home.join(".cursor-backups").join("workbench.desktop.main.js.bak");
    if let Some(wb) = patch_get_workbench_path() {
        if bak.exists() && wb.exists() {
            if let Err(e) = fs::copy(&bak, &wb) { tracing::error!("恢复 workbench 失败: {}", e); ok = false; }
            else { update_product_json_checksums(&wb); }
        }
    }
    SeamlessResult { success: ok, message: if ok { "无感换号环境已卸载".into() } else { "部分卸载失败".into() }, needs_restart: true, details: None }
}

// ─── MachineGuid 备份/恢复 ────────────────────────────────────────────────

/// 获取 MachineGuid 备份信息
pub fn get_machine_guid_backup_info() -> MachineGuidBackupInfo {
    let mut info = MachineGuidBackupInfo { success: true, backups: Vec::new(), has_mac_backup: false };
    #[cfg(target_os = "windows")]
    {
        let home = dirs::home_dir().unwrap_or_default();
        let dir = home.join("MachineGuid_Backups");
        if dir.exists() {
            let mut files: Vec<_> = fs::read_dir(&dir).map(|e| e.filter_map(|x| x.ok()).filter(|x| {
                let n = x.file_name().to_string_lossy().to_string();
                n.starts_with("MachineGuid_") && n.ends_with(".txt")
            }).collect()).unwrap_or_default();
            files.sort_by_key(|e| e.file_name());
            for entry in &files {
                let name = entry.file_name().to_string_lossy().to_string();
                let guid = fs::read_to_string(entry.path()).map(|s| s.trim().to_string()).unwrap_or_default();
                info.backups.push(BackupEntry { file: name.clone(), timestamp: name.replace("MachineGuid_", "").replace(".txt", ""), guid });
            }
        }
    }
    #[cfg(target_os = "macos")]
    {
        let home = dirs::home_dir().unwrap_or_default();
        let has = Path::new("/Applications/Cursor.backup.app").exists()
            || Path::new("/Applications/Cursor.app/Contents/Resources/app/out/main.js.bak").exists()
            || home.join(".cursor-backups/main.js.bak").exists();
        info.has_mac_backup = has;
    }
    info
}

/// 恢复原始 MachineGuid (Windows)
pub fn restore_original_machine_guid() -> RestoreResult {
    #[cfg(target_os = "windows")]
    {
        let home = dirs::home_dir().unwrap_or_default();
        let dir = home.join("MachineGuid_Backups");
        if !dir.exists() { return RestoreResult { success: false, message: "未找到备份目录".into() }; }
        let mut files: Vec<_> = fs::read_dir(&dir).map(|e| e.filter_map(|x| x.ok()).filter(|x| {
            let n = x.file_name().to_string_lossy().to_string(); n.starts_with("MachineGuid_") && n.ends_with(".txt")
        }).collect()).unwrap_or_default();
        files.sort_by_key(|e| e.file_name());
        if files.is_empty() { return RestoreResult { success: false, message: "未找到备份文件".into() }; }
        let guid = fs::read_to_string(files[0].path()).map(|s| s.trim().to_string()).unwrap_or_default();
        if guid.is_empty() { return RestoreResult { success: false, message: "备份文件为空".into() }; }
        let cmd = format!("Set-ItemProperty -Path 'HKLM:\\SOFTWARE\\Microsoft\\Cryptography' -Name MachineGuid -Value '{}'", guid);
        match std::process::Command::new("powershell").args(["-Command", &cmd]).output() {
            Ok(_) => RestoreResult { success: true, message: format!("已恢复原始机器码: {}", guid) },
            Err(e) => RestoreResult { success: false, message: format!("恢复失败: {}", e) },
        }
    }
    #[cfg(not(target_os = "windows"))]
    { RestoreResult { success: false, message: "仅支持 Windows".into() } }
}

// ─── 辅助函数 ─────────────────────────────────────────────────────────────

/// 生成随机 MAC 地址
pub fn generate_mac_address() -> String {
    use rand::Rng;
    let hex = "0123456789ABCDEF";
    let mut rng = rand::thread_rng();
    let parts: Vec<String> = (0..6).map(|_| {
        format!("{}{}", hex.chars().nth(rng.gen_range(0..16)).unwrap(), hex.chars().nth(rng.gen_range(0..16)).unwrap())
    }).collect();
    let r = parts.join(":");
    if r == "00:00:00:00:00:00" || r == "FF:FF:FF:FF:FF:FF" { generate_mac_address() } else { r }
}

fn get_seamless_setup_info_path() -> PathBuf {
    dirs::home_dir().unwrap_or_default().join(".jzzcg-bridge").join("cursor-setup-info.json")
}

fn save_seamless_setup_info(app_path: &Path) {
    let pj = app_path.join("product.json");
    if let Ok(c) = fs::read_to_string(&pj) {
        if let Ok(v) = serde_json::from_str::<serde_json::Value>(&c) {
            let info = serde_json::json!({
                "commit": v.get("commit").and_then(|c| c.as_str()).unwrap_or(""),
                "version": v.get("version").and_then(|v| v.as_str()).unwrap_or(""),
                "setupTime": chrono::Utc::now().timestamp_millis(),
                "cursorAppPath": app_path.to_string_lossy()
            });
            let p = get_seamless_setup_info_path();
            if let Some(parent) = p.parent() { let _ = fs::create_dir_all(parent); }
            if let Ok(j) = serde_json::to_string_pretty(&info) { let _ = fs::write(&p, j); }
        }
    }
}

fn backup_file(source: &Path, name: &str) {
    let dir = dirs::home_dir().unwrap_or_default().join(".cursor-backups");
    let _ = fs::create_dir_all(&dir);
    let bak = dir.join(name);
    if !bak.exists() { let _ = fs::copy(source, &bak); }
}

fn write_file_with_fallback(path: &Path, content: &str) -> Result<(), String> {
    match fs::write(path, content) {
        Ok(_) => Ok(()),
        Err(e) => {
            #[cfg(target_os = "macos")]
            { let _ = std::process::Command::new("chmod").args(["666", &path.to_string_lossy()]).output(); return fs::write(path, content).map_err(|e2| e2.to_string()); }
            #[cfg(not(target_os = "macos"))]
            { Err(e.to_string()) }
        }
    }
}

fn update_product_json_checksums(wb_path: &Path) {
    use sha2::{Digest, Sha256};
    let root = match get_cursor_app_root() { Some(r) => r, None => return };
    let pj = root.join("product.json");
    if !pj.exists() { return; }
    if let Ok(c) = fs::read_to_string(&pj) {
        if let Ok(mut v) = serde_json::from_str::<serde_json::Value>(&c) {
            if let Some(cs) = v.get_mut("checksums") {
                if cs.get("vs/workbench/workbench.desktop.main.js").is_some() {
                    if let Ok(bytes) = fs::read(wb_path) {
                        let mut h = Sha256::new(); h.update(&bytes);
                        let hash = base64::Engine::encode(&base64::engine::general_purpose::STANDARD, h.finalize()).trim_end_matches('=').to_string();
                        cs["vs/workbench/workbench.desktop.main.js"] = serde_json::json!(hash);
                        if let Ok(j) = serde_json::to_string_pretty(&v) { let _ = fs::write(&pj, j); }
                    }
                }
            }
        }
    }
}

fn is_directory_writable(dir: &Path) -> bool {
    let test = dir.join(format!(".write-test-{}", chrono::Utc::now().timestamp_millis()));
    match fs::write(&test, "test") { Ok(_) => { let _ = fs::remove_file(&test); true } Err(_) => false }
}
