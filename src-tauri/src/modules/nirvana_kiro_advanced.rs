//! 无忧小助手 — Kiro 高级模块。
//!
//! 移植自 main_restored.js 行 24484-26179：
//! - `FingerprintGenerator`：确定性设备指纹（HMAC-SHA256）
//! - `KiroConfigManager`：storage.json / SQLite / machineId / settings.json / patchMainJs
//! - `KiroSilentAuth`：完整换号流程（含 MachineGuid 重置）
//! - `KiroProcessManager`：进程管理（检测/关闭/启动）

use std::fs;
use std::path::{Path, PathBuf};

use hmac::{Hmac, Mac};
use sha2::{Digest, Sha256, Sha512};
use serde_json::Value;

use super::nirvana_common::*;
use super::nirvana_cursor_patch::PatchResult;

type HmacSha256 = Hmac<Sha256>;
type HmacSha512 = Hmac<Sha512>;

/// 确定性指纹生成 HMAC 密钥（原版 `ws`）。
const FINGERPRINT_KEY: &str = "nirvana-proxy-machine-id-v1";

// ──────────────────────────── FingerprintGenerator ────────────────────────────

/// 确定性设备指纹生成器（移植自原版 `Ft` 类）。
/// 使用 HMAC-SHA256，同一 email 永远产生相同指纹。
pub struct FingerprintGenerator;

impl FingerprintGenerator {
    /// 生成 machineId：64 字符 hex（SHA-256）。
    pub fn generate_machine_id(email: &str) -> String {
        let mut mac =
            HmacSha256::new_from_slice(FINGERPRINT_KEY.as_bytes()).expect("HMAC key error");
        mac.update(email.as_bytes());
        hex::encode(mac.finalize().into_bytes())
    }

    /// 生成 macMachineId：128 字符 hex（SHA-512）。
    pub fn generate_mac_machine_id(email: &str) -> String {
        let key = format!("{FINGERPRINT_KEY}-mac");
        let mut mac = HmacSha512::new_from_slice(key.as_bytes()).expect("HMAC key error");
        mac.update(email.as_bytes());
        hex::encode(mac.finalize().into_bytes())
    }

    /// 生成 devDeviceId：UUID v4 格式（确定性派生）。
    pub fn generate_device_id(email: &str) -> String {
        let key = format!("{FINGERPRINT_KEY}-dev");
        let mut mac =
            HmacSha256::new_from_slice(key.as_bytes()).expect("HMAC key error");
        mac.update(email.as_bytes());
        let mut bytes = mac.finalize().into_bytes().to_vec();
        // UUID v4: byte[6] = (byte[6] & 0x0f) | 0x40; byte[8] = (byte[8] & 0x3f) | 0x80
        bytes[6] = (bytes[6] & 0x0f) | 0x40;
        bytes[8] = (bytes[8] & 0x3f) | 0x80;
        let hex_str = hex::encode(&bytes[..16]);
        format!(
            "{}-{}-{}-{}-{}",
            &hex_str[0..8],
            &hex_str[8..12],
            &hex_str[12..16],
            &hex_str[16..20],
            &hex_str[20..32]
        )
    }

    /// 生成 sqmId：`{UUID}` 大写格式（确定性）。
    pub fn generate_sqm_id(email: &str) -> String {
        let key = format!("{FINGERPRINT_KEY}-sqm");
        let mut mac =
            HmacSha256::new_from_slice(key.as_bytes()).expect("HMAC key error");
        mac.update(email.as_bytes());
        let mut bytes = mac.finalize().into_bytes().to_vec();
        bytes[6] = (bytes[6] & 0x0f) | 0x40;
        bytes[8] = (bytes[8] & 0x3f) | 0x80;
        let hex_str = hex::encode(&bytes[..16]).to_uppercase();
        format!(
            "{{{}-{}-{}-{}-{}}}",
            &hex_str[0..8],
            &hex_str[8..12],
            &hex_str[12..16],
            &hex_str[16..20],
            &hex_str[20..32]
        )
    }

    /// 生成完整的确定性 ID 集合。
    pub fn generate_all_ids(email: &str) -> Value {
        let dev_device_id = Self::generate_device_id(email);
        let machine_id = Self::generate_machine_id(email);
        let mac_machine_id = Self::generate_mac_machine_id(email);
        let sqm_id = Self::generate_sqm_id(email);
        serde_json::json!({
            "telemetry.devDeviceId": dev_device_id,
            "telemetry.macMachineId": mac_machine_id,
            "telemetry.machineId": machine_id,
            "telemetry.sqmId": sqm_id,
            "storage.serviceMachineId": dev_device_id,
        })
    }
}

// ──────────────────────────── KiroConfigManager ────────────────────────────

/// Kiro 配置管理器（移植自原版 `Le` 类）。
pub struct KiroConfigManager;

impl KiroConfigManager {
    /// 获取 storage.json 路径。
    fn storage_json_path() -> PathBuf {
        kiro_config_path().join("User/globalStorage/storage.json")
    }

    /// 获取 state.vscdb 路径。
    fn sqlite_db_path() -> PathBuf {
        kiro_config_path().join("User/globalStorage/state.vscdb")
    }

    /// 获取 machineId 文件路径。
    fn machine_id_path() -> PathBuf {
        kiro_config_path().join("machineId")
    }

    /// 获取原始 machineId 备份路径。
    fn original_machine_id_backup_path() -> PathBuf {
        kiro_config_path().join("original_machineId.bak")
    }

    /// 获取 ~/.kiro 路径。
    fn kiro_dot_path() -> PathBuf {
        dirs::home_dir()
            .unwrap_or_default()
            .join(".kiro")
    }

    /// 带时间戳备份文件。
    pub fn backup_file(path: &Path) -> Option<String> {
        if !path.exists() {
            return None;
        }
        let timestamp = chrono::Utc::now()
            .format("%Y-%m-%dT%H-%M-%S-%f")
            .to_string()
            .replace(':', "-");
        let backup = format!("{}.backup.{}", path.display(), timestamp);
        match fs::copy(path, &backup) {
            Ok(_) => {
                tracing::info!("[KiroConfigManager] 备份文件: {}", backup);
                Some(backup)
            }
            Err(e) => {
                tracing::error!("[KiroConfigManager] 备份文件失败: {}", e);
                None
            }
        }
    }

    /// 更新 storage.json（按 key 字母排序）。
    pub fn update_storage_json(entries: &[(String, String)]) -> bool {
        let path = Self::storage_json_path();
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let mut data: serde_json::Map<String, Value> = if path.exists() {
            match fs::read_to_string(&path) {
                Ok(content) => match serde_json::from_str(&content) {
                    Ok(Value::Object(map)) => map,
                    _ => serde_json::Map::new(),
                },
                Err(_) => serde_json::Map::new(),
            }
        } else {
            serde_json::Map::new()
        };

        for (key, value) in entries {
            data.insert(key.clone(), Value::String(value.clone()));
            tracing::info!("[KiroConfigManager] 设置 {}", key);
        }

        // 按 key 排序
        let mut sorted = serde_json::Map::new();
        let mut keys: Vec<_> = data.keys().cloned().collect();
        keys.sort();
        for key in keys {
            if let Some(val) = data.remove(&key) {
                sorted.insert(key, val);
            }
        }

        match fs::write(&path, serde_json::to_string_pretty(&sorted).unwrap()) {
            Ok(_) => {
                tracing::info!("[KiroConfigManager] storage.json 已更新");
                true
            }
            Err(e) => {
                tracing::error!("[KiroConfigManager] 更新 storage.json 失败: {}", e);
                false
            }
        }
    }

    /// 更新 SQLite 数据库（state.vscdb）。
    pub fn update_sqlite_db(entries: &[(String, String)]) -> bool {
        let path = Self::sqlite_db_path();
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        if path.exists() {
            Self::backup_file(&path);
        }
        match rusqlite::Connection::open(&path) {
            Ok(conn) => {
                let _ = conn.execute(
                    "CREATE TABLE IF NOT EXISTS ItemTable (key TEXT PRIMARY KEY, value TEXT)",
                    [],
                );
                for (key, value) in entries {
                    let _ = conn.execute(
                        "INSERT OR REPLACE INTO ItemTable (key, value) VALUES (?1, ?2)",
                        rusqlite::params![key, value],
                    );
                    tracing::info!("[KiroConfigManager] 数据库设置 {}", key);
                }
                tracing::info!("[KiroConfigManager] SQLite 数据库已更新");
                true
            }
            Err(e) => {
                tracing::error!("[KiroConfigManager] 更新 SQLite 数据库失败: {}", e);
                false
            }
        }
    }

    /// 更新 machineId 文件。
    pub fn update_machine_id_file(id: &str) -> bool {
        let path = Self::machine_id_path();
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        match fs::write(&path, id) {
            Ok(_) => {
                tracing::info!("[KiroConfigManager] machineId 文件已更新");
                true
            }
            Err(e) => {
                tracing::error!("[KiroConfigManager] 更新 machineId 文件失败: {}", e);
                false
            }
        }
    }

    /// 更新 Kiro settings.json（7 字段对齐 CursorPro）。
    pub fn update_kiro_settings() {
        let config_path = kiro_config_path();
        let settings_path = config_path.join("User").join("settings.json");
        if let Some(parent) = settings_path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let mut settings: Value = if settings_path.exists() {
            fs::read_to_string(&settings_path)
                .ok()
                .and_then(|s| serde_json::from_str(&s).ok())
                .unwrap_or_else(|| serde_json::json!({}))
        } else {
            serde_json::json!({})
        };

        if let Some(obj) = settings.as_object_mut() {
            obj.insert("explorer.confirmDelete".into(), serde_json::json!(false));
            obj.insert(
                "kiroAgent.agentAutonomy".into(),
                serde_json::json!("Autopilot"),
            );
            obj.insert(
                "kiroAgent.enableTabAutocomplete".into(),
                serde_json::json!(true),
            );
            obj.insert(
                "kiroAgent.modelSelection".into(),
                serde_json::json!("claude-sonnet-4.5"),
            );
            obj.insert(
                "kiroAgent.trustedTools".into(),
                serde_json::json!(["webFetch", "remote_web_search"]),
            );
            obj.insert(
                "update.enableWindowsBackgroundUpdates".into(),
                serde_json::json!(false),
            );
            obj.insert("update.mode".into(), serde_json::json!("none"));
        }

        match fs::write(&settings_path, serde_json::to_string_pretty(&settings).unwrap()) {
            Ok(_) => {
                tracing::info!("[KiroConfigManager] settings.json 已更新（7 字段对齐 CursorPro）");
            }
            Err(e) => {
                tracing::warn!("[KiroConfigManager] 更新 settings.json 失败（不影响换号）: {}", e);
            }
        }
    }

    /// Patch Kiro main.js 绕过硬件 ID 检测。
    /// 将 `async getMachineId(){return 硬件ID??storageID}` 改为 `async getMachineId(){return storageID}`。
    pub fn patch_main_js() -> PatchResult {
        tracing::info!("[KiroConfigManager] 开始 Patch Kiro main.js...");

        // macOS 默认跳过（保护应用签名）
        if cfg!(target_os = "macos") {
            let allow = std::env::var("ALLOW_MAC_APP_PATCH")
                .or_else(|_| std::env::var("ALLOW_MAC_BUNDLE_PATCH"))
                .map(|v| v == "true")
                .unwrap_or(false);
            if !allow {
                return PatchResult {
                    success: true,
                    message: "macOS 默认跳过 Patch（避免应用已损坏）".into(),
                    patched: false,
                };
            }
        }

        let install = super::nirvana_common::detect_install_path(NirvanaIde::Kiro);
        let app_path = if install.success {
            install.path.unwrap_or_default()
        } else {
            return PatchResult {
                success: true,
                message: "Kiro 新版本无需 patch，配置文件已更新".into(),
                patched: false,
            };
        };

        let main_js = Path::new(&app_path).join("out").join("main.js");
        if !main_js.exists() {
            return PatchResult {
                success: true,
                message: "main.js 不存在，跳过 patch".into(),
                patched: false,
            };
        }

        let content = match fs::read_to_string(&main_js) {
            Ok(c) => c,
            Err(e) => {
                return PatchResult {
                    success: false,
                    message: format!("读取 main.js 失败: {}", e),
                    patched: false,
                };
            }
        };

        // 检查是否已经 patch 过
        let already_patched = {
            let re_ok = regex::Regex::new(
                r"async getMachineId\(\)\{return [a-zA-Z_$][a-zA-Z0-9_$]*\}",
            );
            let re_has_nullish = regex::Regex::new(
                r"async getMachineId\(\)\{return [^}]+\?\?",
            );
            match (re_ok, re_has_nullish) {
                (Ok(re1), Ok(re2)) => re1.is_match(&content) && !re2.is_match(&content),
                _ => false,
            }
        };
        if already_patched {
            return PatchResult {
                success: true,
                message: "main.js 已经 patch 过".into(),
                patched: false,
            };
        }

        Self::backup_file(&main_js);

        let mut new_content = content.clone();
        let mut patch_count = 0u32;

        // Pattern 1: getMachineId
        if let Ok(re) = regex::Regex::new(
            r"async\s+getMachineId\s*\(\s*\)\s*\{\s*return\s+[^?]+\?\?\s*([^}]+)\}",
        ) {
            let result = re.replace_all(&new_content, "async getMachineId(){return $1}");
            if result != new_content {
                patch_count += 1;
                new_content = result.to_string();
                tracing::info!("[KiroConfigManager] 已 patch: getMachineId");
            }
        }

        // Pattern 2: getMacMachineId
        if let Ok(re) = regex::Regex::new(
            r"async\s+getMacMachineId\s*\(\s*\)\s*\{\s*return\s+[^?]+\?\?\s*([^}]+)\}",
        ) {
            let result = re.replace_all(&new_content, "async getMacMachineId(){return $1}");
            if result != new_content {
                patch_count += 1;
                new_content = result.to_string();
                tracing::info!("[KiroConfigManager] 已 patch: getMacMachineId");
            }
        }

        if patch_count == 0 {
            return PatchResult {
                success: true,
                message: "Kiro 新版本无需 patch，配置文件已更新".into(),
                patched: false,
            };
        }

        match fs::write(&main_js, &new_content, ) {
            Ok(_) => PatchResult {
                success: true,
                message: format!("Patch 成功，修改了 {} 处", patch_count),
                patched: true,
            },
            Err(e) => PatchResult {
                success: false,
                message: format!("Patch 失败: {}", e),
                patched: false,
            },
        }
    }
}

// ──────────────────────────── KiroProcessManager ────────────────────────────

/// Kiro 进程管理器（移植自原版 `$e` 类）。
pub struct KiroProcessManager;

impl KiroProcessManager {
    /// 检测 Kiro 是否正在运行。
    pub async fn is_kiro_running() -> bool {
        let cmd = if cfg!(target_os = "windows") {
            r#"tasklist /FI "IMAGENAME eq Kiro.exe" /FO CSV | find /c "Kiro.exe""#.to_string()
        } else {
            r#"pgrep -f "Kiro" | wc -l"#.to_string()
        };
        match tokio::process::Command::new(if cfg!(target_os = "windows") { "cmd" } else { "sh" })
            .args(if cfg!(target_os = "windows") {
                vec!["/C".to_string(), cmd]
            } else {
                vec!["-c".to_string(), cmd]
            })
            .output()
            .await
        {
            Ok(output) => {
                let stdout = String::from_utf8_lossy(&output.stdout);
                stdout.trim().parse::<i32>().unwrap_or(0) > 0
            }
            Err(_) => false,
        }
    }

    /// 关闭所有 Kiro 进程。
    pub async fn close_kiro() -> Value {
        tracing::info!("[KiroProcessManager] 关闭 Kiro 进程...");
        let cmd = if cfg!(target_os = "windows") {
            "taskkill /F /IM Kiro.exe".to_string()
        } else if cfg!(target_os = "macos") {
            r#"osascript -e 'tell application "Kiro" to quit' 2>/dev/null || pkill -x "Kiro" 2>/dev/null || true"#.to_string()
        } else {
            r#"pkill -x "Kiro""#.to_string()
        };

        let shell = if cfg!(target_os = "windows") { "cmd" } else { "sh" };
        let shell_arg = if cfg!(target_os = "windows") { "/C" } else { "-c" };

        match tokio::process::Command::new(shell)
            .args([shell_arg, &cmd])
            .output()
            .await
        {
            Ok(_) => {
                tracing::info!("[KiroProcessManager] Kiro 进程已关闭");
                serde_json::json!({"success": true, "message": "Kiro 进程已成功关闭"})
            }
            Err(e) => {
                let msg = e.to_string();
                if msg.contains("not found") || msg.contains("No such process") {
                    serde_json::json!({"success": true, "message": "Kiro 进程已关闭或未运行"})
                } else {
                    serde_json::json!({"success": false, "message": format!("关闭 Kiro 失败: {}", msg)})
                }
            }
        }
    }

    /// 启动 Kiro。
    pub async fn start_kiro() -> Value {
        tracing::info!("[KiroProcessManager] 启动 Kiro...");

        if cfg!(target_os = "macos") {
            let install = super::nirvana_common::detect_install_path(NirvanaIde::Kiro);
            let kiro_path = if install.success {
                install.path.unwrap_or_else(|| "/Applications/Kiro.app".to_string())
            } else {
                "/Applications/Kiro.app".to_string()
            };
            match tokio::process::Command::new("open")
                .args(["-a", &kiro_path])
                .spawn()
            {
                Ok(_) => {
                    tracing::info!("[KiroProcessManager] Kiro 已启动 (via open -a)");
                    return serde_json::json!({"success": true, "message": "Kiro 已成功启动"});
                }
                Err(e) => {
                    return serde_json::json!({"success": false, "message": format!("启动 Kiro 失败: {}", e)});
                }
            }
        }

        // Windows / Linux
        let install = super::nirvana_common::detect_install_path(NirvanaIde::Kiro);
        let exe_path = if install.success { install.path } else { None };

        let exe_path = if let Some(p) = exe_path {
            if cfg!(target_os = "windows") && !p.ends_with(".exe") {
                PathBuf::from(&p).join("Kiro.exe")
            } else {
                PathBuf::from(&p)
            }
        } else if cfg!(target_os = "windows") {
            // 尝试默认路径
            let candidates = vec![
                PathBuf::from(std::env::var("LOCALAPPDATA").unwrap_or_default())
                    .join("Programs/Kiro/Kiro.exe"),
                PathBuf::from(std::env::var("PROGRAMFILES").unwrap_or_default())
                    .join("Kiro/Kiro.exe"),
            ];
            candidates.into_iter().find(|p| p.exists()).unwrap_or_default()
        } else {
            PathBuf::from("/usr/bin/kiro")
        };

        if !exe_path.exists() {
            return serde_json::json!({"success": false, "message": "未找到 Kiro 安装路径"});
        }

        let spawn_result = if cfg!(target_os = "windows") {
            tokio::process::Command::new("explorer.exe")
                .arg(exe_path.to_string_lossy().as_ref())
                .spawn()
        } else {
            tokio::process::Command::new(exe_path.to_string_lossy().as_ref()).spawn()
        };

        match spawn_result {
            Ok(_) => {
                tracing::info!("[KiroProcessManager] Kiro 已启动");
                serde_json::json!({"success": true, "message": "Kiro 已成功启动"})
            }
            Err(e) => serde_json::json!({"success": false, "message": format!("启动 Kiro 失败: {}", e)}),
        }
    }
}

// ──────────────────────────── Windows MachineGuid ────────────────────────────

/// 重置 Windows 注册表 MachineGuid（Kiro 专用，移植自原版 `va()`）。
pub fn reset_windows_machine_guid_kiro(email: Option<&str>) -> Value {
    if !cfg!(target_os = "windows") {
        return serde_json::json!({"success": false, "message": "仅支持 Windows 系统"});
    }

    let home = dirs::home_dir().unwrap_or_default();
    let backup_dir = home.join("MachineGuid_Backups");
    let _ = fs::create_dir_all(&backup_dir);

    let mut old_guid = String::new();
    let mut backup_file = String::new();

    // 读取当前 MachineGuid
    if let Ok(output) = std::process::Command::new("powershell")
        .args([
            "-Command",
            r#"Get-ItemProperty -Path 'HKLM:\SOFTWARE\Microsoft\Cryptography' -Name MachineGuid | Select-Object -ExpandProperty MachineGuid"#,
        ])
        .output()
    {
        old_guid = String::from_utf8_lossy(&output.stdout).trim().to_string();
        if !old_guid.is_empty() {
            // 备份（只保留第一个备份）
            let existing: Vec<_> = if backup_dir.exists() {
                fs::read_dir(&backup_dir)
                    .map(|entries| {
                        entries
                            .flatten()
                            .filter(|e| {
                                let name = e.file_name().to_string_lossy().to_string();
                                name.starts_with("MachineGuid_") && name.ends_with(".txt")
                            })
                            .collect()
                    })
                    .unwrap_or_default()
            } else {
                vec![]
            };

            if existing.is_empty() {
                let ts = chrono::Utc::now()
                    .format("%Y-%m-%dT%H-%M-%S")
                    .to_string();
                let path = backup_dir.join(format!("MachineGuid_{}.txt", ts));
                if fs::write(&path, &old_guid).is_ok() {
                    backup_file = path.to_string_lossy().to_string();
                }
            } else if let Some(first) = existing.first() {
                backup_file = first.path().to_string_lossy().to_string();
            }
        }
    }

    // 生成新 GUID
    let new_guid = if let Some(email) = email {
        // 确定性 GUID（HMAC-SHA256）
        let mut mac = HmacSha256::new_from_slice(FINGERPRINT_KEY.as_bytes())
            .expect("HMAC key error");
        mac.update(format!("{}:machine-guid", email).as_bytes());
        let hash = hex::encode(mac.finalize().into_bytes());
        format!(
            "{}-{}-{}-{}-{}",
            &hash[0..8],
            &hash[8..12],
            &hash[12..16],
            &hash[16..20],
            &hash[20..32]
        )
        .to_uppercase()
    } else {
        uuid::Uuid::new_v4().to_string().to_uppercase()
    };

    tracing::info!(
        "[KiroSilentAuth] 新的 MachineGuid: {} {}",
        new_guid,
        if email.is_some() { "(确定性)" } else { "(随机)" }
    );

    // 写入注册表
    let set_cmd = format!(
        r#"Set-ItemProperty -Path 'HKLM:\SOFTWARE\Microsoft\Cryptography' -Name MachineGuid -Value '{}'"#,
        new_guid
    );
    if let Err(e) = std::process::Command::new("powershell")
        .args(["-Command", &set_cmd])
        .output()
    {
        return serde_json::json!({
            "success": false,
            "message": format!("写入注册表失败: {}", e),
        });
    }

    // 验证
    let verify_cmd = r#"Get-ItemProperty -Path 'HKLM:\SOFTWARE\Microsoft\Cryptography' -Name MachineGuid | Select-Object -ExpandProperty MachineGuid"#;
    let current = std::process::Command::new("powershell")
        .args(["-Command", verify_cmd])
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_default();

    if current == new_guid {
        serde_json::json!({
            "success": true,
            "message": "注册表 MachineGuid 重置成功",
            "oldGuid": old_guid,
            "newGuid": new_guid,
            "backupFile": backup_file,
        })
    } else {
        serde_json::json!({
            "success": false,
            "message": format!("验证失败：当前值 {} 与预期 {} 不匹配", current, new_guid),
        })
    }
}

/// 恢复原始 MachineGuid（移植自原版 `cy()`）。
pub fn restore_original_machine_guid_kiro() -> Value {
    if !cfg!(target_os = "windows") {
        return serde_json::json!({"success": false, "message": "仅支持 Windows 系统"});
    }

    let home = dirs::home_dir().unwrap_or_default();
    let backup_dir = home.join("MachineGuid_Backups");
    if !backup_dir.exists() {
        return serde_json::json!({"success": false, "message": "未找到 MachineGuid 备份目录"});
    }

    let mut files: Vec<_> = fs::read_dir(&backup_dir)
        .map(|entries| {
            entries
                .flatten()
                .filter(|e| {
                    let name = e.file_name().to_string_lossy().to_string();
                    name.starts_with("MachineGuid_") && name.ends_with(".txt")
                })
                .collect()
        })
        .unwrap_or_default();
    files.sort_by_key(|e| e.file_name());

    if files.is_empty() {
        return serde_json::json!({"success": false, "message": "未找到任何 MachineGuid 备份文件"});
    }

    let original = match fs::read_to_string(files[0].path()) {
        Ok(s) => s.trim().to_string(),
        Err(_) => {
            return serde_json::json!({"success": false, "message": "MachineGuid 备份文件为空"});
        }
    };

    if original.is_empty() {
        return serde_json::json!({"success": false, "message": "MachineGuid 备份文件为空"});
    }

    let set_cmd = format!(
        r#"Set-ItemProperty -Path 'HKLM:\SOFTWARE\Microsoft\Cryptography' -Name MachineGuid -Value '{}'"#,
        original
    );
    let _ = std::process::Command::new("powershell")
        .args(["-Command", &set_cmd])
        .output();

    let verify_cmd = r#"Get-ItemProperty -Path 'HKLM:\SOFTWARE\Microsoft\Cryptography' -Name MachineGuid | Select-Object -ExpandProperty MachineGuid"#;
    let current = std::process::Command::new("powershell")
        .args(["-Command", verify_cmd])
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_default();

    if current == original {
        serde_json::json!({
            "success": true,
            "message": format!("MachineGuid 已恢复为原始值: {}", original),
            "restoredGuid": original,
        })
    } else {
        serde_json::json!({"success": false, "message": "恢复后验证失败"})
    }
}

// ──────────────────────────── KiroSilentAuth ────────────────────────────

/// Kiro 静默认证管理器（移植自原版 `_e` 类）。
/// 完整换号流程：关闭 → 重置 MachineGuid → 写入 SSO 缓存 → 启动。
pub struct KiroSilentAuth;

impl KiroSilentAuth {
    /// 切换到新 Kiro 账号（核心功能，移植自 `_e.switchToAccount()`）。
    pub async fn switch_to_account(account: &Value, skip_token_refresh: bool) -> Value {
        let email = account["email"].as_str().unwrap_or("").to_string();
        tracing::info!(
            "[KiroSilentAuth] 开始切换 Kiro 账号（精简流程）: {}",
            email
        );

        // [1/5] 关闭 Kiro
        tracing::info!("[KiroSilentAuth] [1/5] 关闭 Kiro 进程...");
        let _ = KiroProcessManager::close_kiro().await;
        tracing::info!("[KiroSilentAuth] [2/5] 等待进程关闭...");
        tokio::time::sleep(std::time::Duration::from_secs(2)).await;

        let mut machine_guid_logs: Vec<String> = vec![];

        // [3/6] 平台特定机器码操作
        if cfg!(target_os = "windows") {
            tracing::info!(
                "[KiroSilentAuth] [3/6] 重置 Windows 注册表 MachineGuid（确定性）..."
            );
            let result = reset_windows_machine_guid_kiro(Some(&email));
            if result["success"].as_bool().unwrap_or(false) {
                if let Some(old) = result["oldGuid"].as_str() {
                    machine_guid_logs.push(format!("旧值: {}", old));
                }
                if let Some(new) = result["newGuid"].as_str() {
                    machine_guid_logs.push(format!("新值: {}", new));
                }
            }
        } else if cfg!(target_os = "macos") {
            tracing::info!(
                "[KiroSilentAuth] [3/6] macOS: 更新 machineId 文件 + storage.json..."
            );
            let device_id = FingerprintGenerator::generate_device_id(&email);
            let _ = KiroConfigManager::update_machine_id_file(&device_id);
            let all_ids = FingerprintGenerator::generate_all_ids(&email);
            let storage_entries = vec![
                (
                    "telemetry.machineId".to_string(),
                    all_ids["telemetry.machineId"]
                        .as_str()
                        .unwrap_or("")
                        .to_string(),
                ),
                (
                    "telemetry.devDeviceId".to_string(),
                    all_ids["telemetry.devDeviceId"]
                        .as_str()
                        .unwrap_or("")
                        .to_string(),
                ),
                (
                    "telemetry.sqmId".to_string(),
                    all_ids["telemetry.sqmId"]
                        .as_str()
                        .unwrap_or("")
                        .to_string(),
                ),
            ];
            let _ = KiroConfigManager::update_storage_json(&storage_entries);
        }

        // [4/6] 写入 SSO 缓存
        tracing::info!(
            "[KiroSilentAuth] [4/6] 写入 SSO 缓存文件...{}",
            if skip_token_refresh {
                "（跳过刷新，token 是新鲜的）"
            } else {
                ""
            }
        );
        let sso_token = account["ssoToken"].as_str().unwrap_or("").to_string();
        let region = account["region"].as_str().unwrap_or("us-east-1").to_string();
        let refresh_token = account["refreshToken"].as_str().map(|s| s.to_string());
        let client_id = account["clientId"].as_str().map(|s| s.to_string());
        let client_secret = account["clientSecret"].as_str().map(|s| s.to_string());

        // 写入 kiro-auth-token.json
        let cache_dir = kiro_sso_cache_path();
        let _ = fs::create_dir_all(&cache_dir);
        let client_id_hash = compute_client_id_hash();
        let expires_at = account["expiresAt"]
            .as_str()
            .unwrap_or("")
            .to_string();

        let auth_data = serde_json::json!({
            "accessToken": sso_token,
            "refreshToken": refresh_token.as_deref().unwrap_or(&sso_token),
            "expiresAt": format_expires_at(Some(&expires_at)),
            "authMethod": "IdC",
            "provider": "BuilderId",
            "clientIdHash": client_id_hash,
            "region": region,
            "_email": email,
        });
        let auth_file = cache_dir.join("kiro-auth-token.json");
        let auth_tmp = cache_dir.join("kiro-auth-token.json.tmp");
        let write_ok = fs::write(&auth_tmp, serde_json::to_string_pretty(&auth_data).unwrap())
            .and_then(|_| fs::rename(&auth_tmp, &auth_file))
            .is_ok();

        if !write_ok {
            return serde_json::json!({
                "success": false,
                "message": "配置更新失败: AWS SSO缓存写入失败",
            });
        }

        // 写入 {clientIdHash}.json
        let hash_data = serde_json::json!({
            "clientId": client_id.unwrap_or_default(),
            "clientSecret": client_secret.unwrap_or_default(),
            "expiresAt": format_client_expires_at(None, None),
        });
        let hash_file = cache_dir.join(format!("{client_id_hash}.json"));
        let hash_tmp = cache_dir.join(format!("{client_id_hash}.json.tmp"));
        let _ = fs::write(&hash_tmp, serde_json::to_string_pretty(&hash_data).unwrap())
            .and_then(|_| fs::rename(&hash_tmp, &hash_file));

        // [5/6] 等待
        tracing::info!("[KiroSilentAuth] [5/6] 等待配置写入完成...");
        tokio::time::sleep(std::time::Duration::from_millis(500)).await;

        // [6/6] 启动 Kiro
        tracing::info!("[KiroSilentAuth] [6/6] 启动 Kiro...");
        let start_result = KiroProcessManager::start_kiro().await;
        if start_result["success"].as_bool().unwrap_or(false) {
            serde_json::json!({
                "success": true,
                "message": "Kiro 换号成功，正在重启 Kiro IDE",
                "machineGuidLogs": machine_guid_logs,
            })
        } else {
            serde_json::json!({
                "success": false,
                "message": format!("配置更新成功，但启动 Kiro 失败: {}。请手动启动 Kiro", start_result["message"].as_str().unwrap_or("未知")),
            })
        }
    }

    /// 恢复原始机器 ID（支持 Windows 和 Mac）。
    pub async fn restore_original_machine_id() -> Value {
        let backup_path = KiroConfigManager::original_machine_id_backup_path();
        let original_id = if backup_path.exists() {
            fs::read_to_string(&backup_path)
                .map(|s| s.trim().to_string())
                .ok()
        } else {
            None
        };

        let original_id = match original_id {
            Some(id) if !id.is_empty() => id,
            _ => {
                return serde_json::json!({
                    "success": false,
                    "message": "没有找到备份的原始机器ID，请先执行一次环境清理生成备份",
                });
            }
        };

        tracing::info!("[KiroSilentAuth] 关闭 Kiro 进程...");
        let _ = KiroProcessManager::close_kiro().await;
        tokio::time::sleep(std::time::Duration::from_secs(2)).await;

        let all_ids = FingerprintGenerator::generate_all_ids(&original_id);
        let entries = vec![
            (
                "telemetry.devDeviceId".to_string(),
                original_id.clone(),
            ),
            (
                "telemetry.macMachineId".to_string(),
                all_ids["telemetry.macMachineId"]
                    .as_str()
                    .unwrap_or("")
                    .to_string(),
            ),
            (
                "telemetry.machineId".to_string(),
                original_id.clone(),
            ),
            (
                "telemetry.sqmId".to_string(),
                all_ids["telemetry.sqmId"]
                    .as_str()
                    .unwrap_or("")
                    .to_string(),
            ),
            (
                "storage.serviceMachineId".to_string(),
                original_id.clone(),
            ),
        ];

        let storage_ok = KiroConfigManager::update_storage_json(&entries);
        let db_ok = KiroConfigManager::update_sqlite_db(&entries);
        let machine_ok = KiroConfigManager::update_machine_id_file(&original_id);

        // Windows: 恢复注册表
        if cfg!(target_os = "windows") {
            let _ = restore_original_machine_guid_kiro();
        }

        if storage_ok && db_ok && machine_ok {
            serde_json::json!({
                "success": true,
                "message": "Kiro 原始机器ID恢复成功，请重启 Kiro IDE 生效",
                "restoredId": original_id,
            })
        } else {
            serde_json::json!({"success": false, "message": "Kiro 原始机器ID恢复失败"})
        }
    }

    /// 环境清理（不写入账号信息，仅重置机器码）。
    pub async fn clean_environment(restart: bool) -> Value {
        tracing::info!("[KiroSilentAuth] 开始 Kiro 环境清理（对齐竞品流程）...");
        let _ = KiroProcessManager::close_kiro().await;
        tokio::time::sleep(std::time::Duration::from_secs(2)).await;

        // 生成随机 machineUUID
        let machine_uuid = uuid::Uuid::new_v4().to_string();
        let _ = KiroConfigManager::update_machine_id_file(&machine_uuid);

        // 写入 ~/.kiro/ 文件
        let dot_path = KiroConfigManager::kiro_dot_path();
        let _ = fs::create_dir_all(&dot_path);
        let _ = fs::write(dot_path.join("custom-machine-id-raw"), &machine_uuid);
        let hash = {
            let mut hasher = sha2::Sha256::new();
            hasher.update(machine_uuid.as_bytes());
            hex::encode(hasher.finalize())
        };
        let _ = fs::write(dot_path.join("custom-machine-id"), &hash);

        // 随机 ID 写入 storage.json
        let mut random_bytes_32 = [0u8; 32];
        rand::Rng::fill(&mut rand::thread_rng(), &mut random_bytes_32);
        let mut random_bytes_64 = [0u8; 64];
        rand::Rng::fill(&mut rand::thread_rng(), &mut random_bytes_64);

        let entries = vec![
            ("storage.serviceMachineId".to_string(), machine_uuid.clone()),
            ("telemetry.devDeviceId".to_string(), machine_uuid.clone()),
            ("telemetry.machineId".to_string(), hex::encode(random_bytes_32)),
            ("telemetry.macMachineId".to_string(), hex::encode(random_bytes_64)),
            (
                "telemetry.sqmId".to_string(),
                format!("{{{}}}", uuid::Uuid::new_v4().to_string().to_uppercase()),
            ),
        ];
        let storage_ok = KiroConfigManager::update_storage_json(&entries);
        KiroConfigManager::update_kiro_settings();

        // Windows: 重置 MachineGuid
        if cfg!(target_os = "windows") {
            let _ = reset_windows_machine_guid_kiro(None);
        }

        // 清理备份
        let backup = KiroConfigManager::original_machine_id_backup_path();
        if backup.exists() {
            let _ = fs::remove_file(&backup);
        }

        if !storage_ok {
            return serde_json::json!({
                "success": false,
                "message": "环境清理失败: storage.json",
            });
        }

        if restart {
            tokio::time::sleep(std::time::Duration::from_secs(1)).await;
            let start = KiroProcessManager::start_kiro().await;
            if !start["success"].as_bool().unwrap_or(false) {
                return serde_json::json!({
                    "success": true,
                    "message": format!("环境清理完成，但启动 Kiro 失败: {}。请手动启动 Kiro", start["message"].as_str().unwrap_or("未知")),
                });
            }
        }

        serde_json::json!({
            "success": true,
            "message": "Kiro 环境清理完成，机器码已重置。您可以使用自己的账号登录 Kiro IDE",
        })
    }

    /// 提取 Kiro token（从 AWS SSO cache 或配置文件）。
    pub async fn extract_kiro_token() -> Value {
        // 从 AWS SSO cache 提取
        if let Some(token) = Self::extract_from_aws_sso().await {
            return serde_json::json!({"success": true, "token": token});
        }
        // 从 Kiro 配置文件提取
        if let Some(token) = Self::extract_from_kiro_config().await {
            return serde_json::json!({"success": true, "token": token});
        }
        serde_json::json!({"success": false, "error": "未找到有效的 Kiro token"})
    }

    /// 从 AWS SSO cache 提取 token。
    async fn extract_from_aws_sso() -> Option<String> {
        let cache_dir = kiro_sso_cache_path();
        if !cache_dir.exists() {
            return None;
        }
        let mut files: Vec<_> = fs::read_dir(&cache_dir)
            .ok()?
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().ends_with(".json"))
            .filter_map(|e| {
                let mtime = e.metadata().ok()?.modified().ok()?;
                Some((e.path(), mtime))
            })
            .collect();
        files.sort_by(|a, b| b.1.cmp(&a.1));

        for (path, _) in files {
            if let Ok(content) = fs::read_to_string(&path) {
                if let Ok(json) = serde_json::from_str::<Value>(&content) {
                    if let Some(token) = json["accessToken"].as_str() {
                        // 检查过期时间
                        if let Some(expires) = json["expiresAt"].as_str() {
                            if let Ok(dt) = chrono::DateTime::parse_from_rfc3339(expires) {
                                if dt > chrono::Utc::now() {
                                    return Some(token.to_string());
                                }
                            }
                        } else {
                            return Some(token.to_string());
                        }
                    }
                }
            }
        }
        None
    }

    /// 从 Kiro 配置文件提取 token。
    async fn extract_from_kiro_config() -> Option<String> {
        let storage_path = KiroConfigManager::storage_json_path();
        if !storage_path.exists() {
            return None;
        }
        let content = fs::read_to_string(&storage_path).ok()?;
        let json: Value = serde_json::from_str(&content).ok()?;
        let token_keys = [
            "aws.credentials.sessionToken",
            "aws.sso.accessToken",
            "kiro.auth.token",
            "authentication.token",
        ];
        for key in &token_keys {
            if let Some(val) = get_nested_property(&json, key) {
                if let Some(s) = val.as_str() {
                    if !s.is_empty() {
                        return Some(s.to_string());
                    }
                }
            }
        }
        // 递归查找含 token 的字段
        find_token_fields(&json, "").into_iter().next()
    }

    /// 验证 Kiro token 是否有效。
    pub async fn verify_kiro_token(token: &str) -> Value {
        let endpoints = [
            "https://api.kiro.dev/auth/me",
            "https://kiro-api.amazonaws.com/auth/user",
            "https://api.kiro.ai/user/profile",
        ];
        for endpoint in &endpoints {
            let client = reqwest::Client::new();
            match client
                .get(*endpoint)
                .header("Authorization", format!("Bearer {}", token))
                .send()
                .await
            {
                Ok(resp) if resp.status().is_success() => {
                    if let Ok(json) = resp.json::<Value>().await {
                        return serde_json::json!({"valid": true, "userInfo": json});
                    }
                }
                Ok(resp) if resp.status() == 401 => {
                    return serde_json::json!({"valid": false, "error": "Token 已过期或无效"});
                }
                _ => continue,
            }
        }
        // 无法验证 API，但检查 token 格式
        if token.len() > 10 {
            serde_json::json!({
                "valid": true,
                "userInfo": {
                    "note": "Token 格式有效，但无法验证具体信息",
                    "tokenLength": token.len(),
                    "tokenPrefix": format!("{}...", &token[..10]),
                }
            })
        } else {
            serde_json::json!({"valid": false, "error": "Token 格式无效"})
        }
    }
}

// ──────────────────────────── 辅助函数 ────────────────────────────

/// 获取嵌套 JSON 属性（按 "." 分隔路径）。
fn get_nested_property(json: &Value, path: &str) -> Option<Value> {
    let parts: Vec<&str> = path.split('.').collect();
    let mut current = json;
    for part in parts {
        current = current.get(part)?;
    }
    Some(current.clone())
}

/// 递归查找所有包含 "token" 的字符串字段。
fn find_token_fields(json: &Value, prefix: &str) -> Vec<String> {
    let mut results = vec![];
    match json {
        Value::Object(map) => {
            for (key, value) in map {
                let full_key = if prefix.is_empty() {
                    key.clone()
                } else {
                    format!("{}.{}", prefix, key)
                };
                if key.to_lowercase().contains("token") {
                    if let Some(s) = value.as_str() {
                        results.push(s.to_string());
                    }
                }
                if value.is_object() || value.is_array() {
                    results.extend(find_token_fields(value, &full_key));
                }
            }
        }
        Value::Array(arr) => {
            for (i, value) in arr.iter().enumerate() {
                let full_key = format!("{}.{}", prefix, i);
                results.extend(find_token_fields(value, &full_key));
            }
        }
        _ => {}
    }
    results
}

/// 引用 nirvana_kiro.rs 中的路径函数。
fn kiro_config_path() -> PathBuf {
    super::nirvana_kiro::kiro_config_path_pub()
}

fn kiro_sso_cache_path() -> PathBuf {
    super::nirvana_kiro::kiro_sso_cache_path_pub()
}

fn compute_client_id_hash() -> String {
    super::nirvana_kiro::compute_client_id_hash_pub()
}

fn format_expires_at(expires_at: Option<&str>) -> String {
    super::nirvana_kiro::format_expires_at_pub(expires_at)
}

fn format_client_expires_at(
    client_expires_at: Option<u64>,
    client_secret_expires_at: Option<u64>,
) -> String {
    super::nirvana_kiro::format_client_expires_at_pub(client_expires_at, client_secret_expires_at)
}
