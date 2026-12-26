// ============================================================================
// nirvana_cursor_core_ops.rs — Cursor 核心操作模块
// 移植自 main_restored.js 行 20891~23319 (Cursor 核心函数群)
//
// 功能:
//   - Python 环境检测 (get_python_path, get_python_env)
//   - 数据库路径管理 (get_cursor_db_path, get_cursor_storage_json_path 等)
//   - ID 生成 (generate_machine_id, generate_mac_machine_id, generate_device_id 等)
//   - Token 管理 (write_token_to_db, write_tokens_to_db, switch_tokens_in_db)
//   - 进程控制 (close_cursor, start_cursor)
//   - 机器码重置 (reset_windows_machine_guid, reset_mac_cursor_detection 等)
//   - 环境清理 (clean_cursor_environment)
//   - 本地账号读取 (get_local_cursor_account, fetch_cursor_usage)
//   - 备份恢复 (restore_original_machine_guid, get_machine_guid_backup_info)
// ============================================================================

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;
use std::process::Command;

// ============================================================================
// 数据结构
// ============================================================================

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CursorAccountInfo {
    pub email: String,
    pub access_token: String,
    pub refresh_token: String,
    pub sign_up_type: Option<String>,
    pub membership_type: Option<String>,
    pub onboarding_date: Option<String>,
    pub user_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UsageInfo {
    pub plan: String,
    pub usage_limit: f64,
    pub usage_count: f64,
    pub remaining_credits: f64,
    pub plan_expiry: Option<String>,
    pub billing_cycle_start: Option<String>,
    pub billing_cycle_end: Option<String>,
    pub is_unlimited: bool,
    pub auto_percent_used: f64,
    pub api_percent_used: f64,
    pub total_percent_used: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OperationResult {
    pub success: bool,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub old_guid: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub new_guid: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub backup_file: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub storage_json_status: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub storage_json_path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub registry_clean_success: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mac_hardware_reset_success: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub modified_items: Option<Vec<String>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PatchResult {
    pub success: bool,
    pub message: String,
    pub patched: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BackupInfo {
    pub file: String,
    pub timestamp: String,
    pub guid: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MachineGuidBackupInfo {
    pub success: bool,
    pub backups: Vec<BackupInfo>,
    pub has_mac_backup: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SeamlessSetupInfo {
    pub extension_installed: bool,
    pub product_json_patched: bool,
    pub workbench_patched: bool,
    pub version_match: bool,
    pub all_ready: bool,
    pub cursor_app_path: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SeamlessResult {
    pub success: bool,
    pub message: String,
    pub needs_restart: bool,
    pub details: SeamlessDetails,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SeamlessDetails {
    pub extension: bool,
    pub product_json: bool,
    pub workbench: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TokenInfo {
    pub session_token: String,
    pub email: String,
    pub user_id: Option<String>,
    pub usage_info: Option<UsageInfo>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LoginResult {
    pub success: bool,
    pub token: Option<TokenInfo>,
    pub error: Option<String>,
}

// ============================================================================
// Python 环境检测
// 移植自 getPythonPath / getPythonEnv
// ============================================================================

static mut CACHED_PYTHON_PATH: Option<String> = None;

/// macOS Python 路径搜索列表 (按优先级)
const MACOS_PYTHON_PATHS: &[&str] = &[
    "/Library/Frameworks/Python.framework/Versions/3.13/bin/python3",
    "/Library/Frameworks/Python.framework/Versions/3.12/bin/python3",
    "/Library/Frameworks/Python.framework/Versions/3.11/bin/python3",
    "/Library/Frameworks/Python.framework/Versions/Current/bin/python3",
    "/opt/homebrew/bin/python3",
    "/usr/local/bin/python3",
    "python3",
];

/// 获取可用的 Python 解释器路径
pub fn get_python_path() -> String {
    unsafe {
        if let Some(ref p) = CACHED_PYTHON_PATH {
            return p.clone();
        }
    }

    if cfg!(target_os = "windows") {
        let path = "python".to_string();
        unsafe { CACHED_PYTHON_PATH = Some(path.clone()); }
        return path;
    }

    if cfg!(target_os = "macos") {
        let env = get_python_env();
        for p in MACOS_PYTHON_PATHS {
            if let Ok(output) = Command::new(p)
                .arg("--version")
                .envs(&env)
                .output()
            {
                let ver = String::from_utf8_lossy(&output.stdout).trim().to_string();
                if ver.contains("Python") {
                    let path = p.to_string();
                    unsafe { CACHED_PYTHON_PATH = Some(path.clone()); }
                    return path;
                }
            }
        }
    }

    let path = "python3".to_string();
    unsafe { CACHED_PYTHON_PATH = Some(path.clone()); }
    path
}

/// 获取 Python 环境变量配置
pub fn get_python_env() -> HashMap<String, String> {
    let mut env: HashMap<String, String> = std::env::vars().collect();
    env.insert("PYTHONDONTWRITEBYTECODE".into(), "1".into());
    env.insert("PYTHONIOENCODING".into(), "utf-8".into());
    env.insert("PYTHONUNBUFFERED".into(), "1".into());

    if cfg!(target_os = "macos") {
        let extra_paths = vec![
            "/Library/Frameworks/Python.framework/Versions/Current/bin",
            "/Library/Frameworks/Python.framework/Versions/3.13/bin",
            "/Library/Frameworks/Python.framework/Versions/3.12/bin",
            "/Library/Frameworks/Python.framework/Versions/3.11/bin",
            "/opt/homebrew/bin",
            "/opt/homebrew/sbin",
            "/usr/local/bin",
            "/usr/local/sbin",
        ];
        let current_path = env.get("PATH").cloned().unwrap_or_else(|| "/usr/bin:/bin:/usr/sbin:/sbin".into());
        let new_path = format!("{}:{}", extra_paths.join(":"), current_path);
        env.insert("PATH".into(), new_path);
    }
    env
}

// ============================================================================
// 数据库路径管理
// 移植自 rs (getCursorDbPath), Co (getCursorStorageJsonPath),
//           Sl (getCursorMachineIdPath)
// ============================================================================

/// 获取 Cursor state.vscdb 数据库路径
pub fn get_cursor_db_path() -> PathBuf {
    if cfg!(target_os = "macos") {
        let home = std::env::var("HOME").unwrap_or_default();
        PathBuf::from(&home).join("Library/Application Support/Cursor/User/globalStorage/state.vscdb")
    } else if cfg!(target_os = "windows") {
        let appdata = std::env::var("APPDATA").unwrap_or_default();
        PathBuf::from(&appdata).join("Cursor/User/globalStorage/state.vscdb")
    } else {
        let home = std::env::var("HOME").unwrap_or_default();
        PathBuf::from(&home).join(".config/Cursor/User/globalStorage/state.vscdb")
    }
}

/// 获取 Cursor storage.json 路径
pub fn get_cursor_storage_json_path() -> PathBuf {
    if cfg!(target_os = "macos") {
        let home = std::env::var("HOME").unwrap_or_default();
        PathBuf::from(&home).join("Library/Application Support/Cursor/User/globalStorage/storage.json")
    } else if cfg!(target_os = "windows") {
        let appdata = std::env::var("APPDATA").unwrap_or_default();
        PathBuf::from(&appdata).join("Cursor/User/globalStorage/storage.json")
    } else {
        let home = std::env::var("HOME").unwrap_or_default();
        PathBuf::from(&home).join(".config/Cursor/User/globalStorage/storage.json")
    }
}

/// 获取 Cursor machineId 文件路径
pub fn get_cursor_machine_id_path() -> PathBuf {
    if cfg!(target_os = "macos") {
        let home = std::env::var("HOME").unwrap_or_default();
        PathBuf::from(&home).join("Library/Application Support/Cursor/machineId")
    } else if cfg!(target_os = "windows") {
        let appdata = std::env::var("APPDATA").unwrap_or_default();
        PathBuf::from(&appdata).join("Cursor/machineId")
    } else {
        let home = std::env::var("HOME").unwrap_or_default();
        PathBuf::from(&home).join(".config/cursor/machineid")
    }
}

/// 获取 Cursor main.js 路径
pub fn get_cursor_main_js_path() -> Option<PathBuf> {
    // 先检查用户自定义路径 (通过配置文件)
    if let Some(configured) = get_configured_cursor_path() {
        let main_js = if cfg!(target_os = "windows") {
            if configured.to_string_lossy().ends_with(".exe") {
                configured.parent()?.join("resources/app/out/main.js")
            } else {
                configured.join("resources/app/out/main.js")
            }
        } else if cfg!(target_os = "macos") {
            configured.join("Contents/Resources/app/out/main.js")
        } else {
            configured.join("resources/app/out/main.js")
        };
        if main_js.exists() {
            return Some(main_js);
        }
    }

    // 默认路径搜索
    let candidates: Vec<PathBuf> = if cfg!(target_os = "macos") {
        vec![PathBuf::from("/Applications/Cursor.app/Contents/Resources/app/out/main.js")]
    } else if cfg!(target_os = "windows") {
        let localappdata = std::env::var("LOCALAPPDATA").unwrap_or_default();
        let programfiles = std::env::var("PROGRAMFILES").unwrap_or_default();
        let programfiles_x86 = std::env::var("PROGRAMFILES(X86)").unwrap_or_default();
        vec![
            PathBuf::from(&localappdata).join("Programs/Cursor/resources/app/out/main.js"),
            PathBuf::from(&localappdata).join("Cursor/resources/app/out/main.js"),
            PathBuf::from(&programfiles).join("Cursor/resources/app/out/main.js"),
            PathBuf::from(&programfiles_x86).join("Cursor/resources/app/out/main.js"),
        ]
    } else {
        vec![
            PathBuf::from("/opt/Cursor/resources/app/out/main.js"),
            PathBuf::from("/usr/share/cursor/resources/app/out/main.js"),
        ]
    };

    for c in candidates {
        if c.exists() {
            return Some(c);
        }
    }
    None
}

/// 获取 Cursor workbench.desktop.main.js 路径
pub fn get_cursor_workbench_path() -> Option<PathBuf> {
    let main_js = get_cursor_main_js_path()?;
    let workbench = main_js
        .parent()?
        .join("vs")
        .join("workbench")
        .join("workbench.desktop.main.js");
    if workbench.exists() {
        Some(workbench)
    } else {
        None
    }
}

/// 获取用户配置的 Cursor 路径
fn get_configured_cursor_path() -> Option<PathBuf> {
    // 从配置文件读取用户设置的 Cursor 路径
    let home = dirs::home_dir()?;
    let config_path = home.join(".antigravity_cockpit").join("cursor_path.json");
    if config_path.exists() {
        if let Ok(content) = std::fs::read_to_string(&config_path) {
            if let Ok(config) = serde_json::from_str::<serde_json::Value>(&content) {
                if let Some(path_str) = config.get("path").and_then(|v| v.as_str()) {
                    return Some(PathBuf::from(path_str));
                }
            }
        }
    }
    None
}

// ============================================================================
// ID 生成函数
// 移植自 os (generateMachineId), is (generateMacMachineId),
//           be (generateDeviceId), as (generateSqmId),
//           El (generateMacAddress)
// ============================================================================

/// 生成 machineId (64字符十六进制, SHA-256)
pub fn generate_machine_id() -> String {
    use sha2::{Digest, Sha256};
    let random_bytes: [u8; 32] = rand::random();
    let mut hasher = Sha256::new();
    hasher.update(random_bytes);
    format!("{:x}", hasher.finalize())
}

/// 生成 Mac machineId (SHA-512, 128字符十六进制)
pub fn generate_mac_machine_id() -> String {
    use sha2::{Digest, Sha512};
    let mut random_bytes = [0u8; 64];
    rand::Rng::fill(&mut rand::thread_rng(), &mut random_bytes);
    let mut hasher = Sha512::new();
    hasher.update(random_bytes);
    format!("{:x}", hasher.finalize())
}

/// 生成 device_id (UUID v4 格式)
pub fn generate_device_id() -> String {
    uuid::Uuid::new_v4().to_string()
}

/// 生成 SQM ID (大写 UUID 带花括号)
pub fn generate_sqm_id() -> String {
    format!("{{{}}}", generate_device_id().to_uppercase())
}

/// 生成 MAC 地址格式字符串
pub fn generate_mac_address() -> String {
    let hex_chars = "0123456789ABCDEF";
    let chars_vec: Vec<char> = hex_chars.chars().collect();
    let mut result = String::new();
    for i in 0..6 {
        if i > 0 {
            result.push(':');
        }
        result.push(chars_vec[rand::random::<usize>() % 16]);
        result.push(chars_vec[rand::random::<usize>() % 16]);
    }
    if result == "00:00:00:00:00:00" || result == "FF:FF:FF:FF:FF:FF" {
        return generate_mac_address();
    }
    result
}

// ============================================================================
// Token 管理
// 移植自 Al (writeTokenToDb), Rg (writeTokensToDb), Og (switchTokensInDb)
// ============================================================================

/// 将登录 Token 写入 Cursor 数据库
pub fn write_token_to_db(token_info: &TokenInfo) -> bool {
    let db_path = get_cursor_db_path();
    if !db_path.exists() {
        return false;
    }

    let session_token = &token_info.session_token;
    let decoded = percent_encoding_decode(session_token);
    let access_token = if decoded.contains("::") {
        decoded.split("::").nth(1).unwrap_or(&decoded).to_string()
    } else {
        decoded.clone()
    };

    let pairs = vec![
        ("cursorAuth/accessToken".to_string(), access_token),
        ("cursorAuth/refreshToken".to_string(), session_token.clone()),
        ("cursorAuth/cachedEmail".to_string(), token_info.email.clone()),
        ("cursorAuth/cachedSignUpType".to_string(), "Auth_0".to_string()),
    ];

    write_pairs_to_db(&db_path, &pairs)
}

/// 写入多个 Token 到数据库 (含 refreshToken 分离)
pub fn write_tokens_to_db(email: &str, access_token: &str, refresh_token: &str) -> bool {
    let db_path = get_cursor_db_path();
    if !db_path.exists() {
        return false;
    }

    let pairs = vec![
        ("cursorAuth/accessToken".to_string(), access_token.to_string()),
        ("cursorAuth/refreshToken".to_string(), refresh_token.to_string()),
        ("cursorAuth/cachedEmail".to_string(), email.to_string()),
        ("cursorAuth/cachedSignUpType".to_string(), "Auth_0".to_string()),
    ];

    write_pairs_to_db(&db_path, &pairs)
}

/// 在数据库中切换 Token — 核心换号函数
/// 1. 清理 WAL/SHM 文件
/// 2. 删除旧的认证数据
/// 3. 重置设备指纹 (telemetry IDs)
/// 4. 写入新的 Token
pub fn switch_tokens_in_db(email: &str, access_token: &str, refresh_token: &str) -> bool {
    let db_path = get_cursor_db_path();
    if !db_path.exists() {
        return false;
    }

    // 清理 WAL/SHM 文件
    let wal_path = format!("{}-wal", db_path.display());
    let shm_path = format!("{}-shm", db_path.display());
    let _ = std::fs::remove_file(&wal_path);
    let _ = std::fs::remove_file(&shm_path);

    // 使用 rusqlite 操作数据库
    match rusqlite::Connection::open(&db_path) {
        Ok(conn) => {
            // 删除旧认证数据
            let auth_keys = [
                "cursorAuth/accessToken",
                "cursorAuth/refreshToken",
                "cursorAuth/cachedEmail",
                "cursorAuth/cachedSignUpType",
                "cursorAuth/stripeMembershipType",
            ];
            for key in &auth_keys {
                let _ = conn.execute(
                    "DELETE FROM ItemTable WHERE key = ?1",
                    rusqlite::params![key],
                );
            }

            // 重置 telemetry IDs
            let service_machine_id = uuid::Uuid::new_v4().to_string();
            let pairs = vec![
                ("storage.serviceMachineId", service_machine_id),
                ("telemetry.machineId", generate_machine_id()),
                ("telemetry.macMachineId", generate_mac_machine_id()),
                ("telemetry.devDeviceId", generate_device_id()),
                ("telemetry.sqmId", generate_sqm_id()),
                // 写入新 Token
                ("cursorAuth/accessToken", access_token.to_string()),
                ("cursorAuth/refreshToken", refresh_token.to_string()),
                ("cursorAuth/cachedEmail", email.to_string()),
                ("cursorAuth/cachedSignUpType", "Auth_0".to_string()),
            ];

            for (key, value) in &pairs {
                let _ = conn.execute(
                    "INSERT OR REPLACE INTO ItemTable (key, value) VALUES (?1, ?2)",
                    rusqlite::params![key, value],
                );
            }

            true
        }
        Err(_) => false,
    }
}

/// 辅助: 写入键值对到数据库
fn write_pairs_to_db(db_path: &PathBuf, pairs: &[(String, String)]) -> bool {
    match rusqlite::Connection::open(db_path) {
        Ok(conn) => {
            for (key, value) in pairs {
                let _ = conn.execute(
                    "INSERT OR REPLACE INTO ItemTable (key, value) VALUES (?1, ?2)",
                    rusqlite::params![key, value],
                );
            }
            true
        }
        Err(_) => false,
    }
}

// ============================================================================
// 进程控制
// 移植自 $o (closeCursor), Io (startCursor)
// ============================================================================

/// 关闭 Cursor 进程
pub async fn close_cursor() {
    if cfg!(target_os = "macos") {
        let _ = Command::new("pkill").arg("-x").arg("Cursor").output();
        let wait_ms = 5000;
        let poll_ms = 200;
        let mut waited = 0;
        while waited < wait_ms {
            if Command::new("pgrep").arg("-x").arg("Cursor").output().is_err() {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(poll_ms)).await;
            waited += poll_ms;
        }
        if waited >= wait_ms {
            let _ = Command::new("pkill").arg("-9").arg("-x").arg("Cursor").output();
            tokio::time::sleep(std::time::Duration::from_millis(500)).await;
        }
    } else if cfg!(target_os = "windows") {
        let _ = Command::new("taskkill")
            .args(["/IM", "Cursor.exe"])
            .output();

        let wait_ms = 5000u64;
        let poll_ms = 500u64;
        let mut waited = 0u64;
        while waited < wait_ms {
            tokio::time::sleep(std::time::Duration::from_millis(poll_ms)).await;
            waited += poll_ms;
            if let Ok(output) = Command::new("tasklist")
                .args(["/FI", "IMAGENAME eq Cursor.exe", "/FO", "CSV", "/NH"])
                .output()
            {
                let stdout = String::from_utf8_lossy(&output.stdout).to_lowercase();
                if !stdout.contains("cursor.exe") {
                    break;
                }
            } else {
                break;
            }
        }
        if waited >= wait_ms {
            let _ = Command::new("taskkill")
                .args(["/F", "/IM", "Cursor.exe", "/T"])
                .output();
            tokio::time::sleep(std::time::Duration::from_millis(500)).await;
        }
    }
}

/// 启动 Cursor 进程
pub fn start_cursor() {
    if cfg!(target_os = "macos") {
        // 清理 Saved Application State
        let home = std::env::var("HOME").unwrap_or_default();
        let saved_state_dir = PathBuf::from(&home).join("Library/Saved Application State");
        if saved_state_dir.exists() {
            if let Ok(entries) = std::fs::read_dir(&saved_state_dir) {
                for entry in entries.flatten() {
                    let name = entry.file_name().to_string_lossy().to_lowercase();
                    if name.contains("cursor") && name.ends_with(".savedstate") {
                        let _ = std::fs::remove_dir_all(entry.path());
                    }
                }
            }
        }

        let cursor_path = get_configured_cursor_path();
        let mut cmd = Command::new("open");
        cmd.args(["-n", "-a"]);
        if let Some(ref p) = cursor_path {
            cmd.arg(p);
        } else {
            cmd.arg("Cursor");
        }
        let _ = cmd.spawn();
    } else if cfg!(target_os = "windows") {
        let cursor_path = find_cursor_exe();
        if let Some(path) = cursor_path {
            let _ = Command::new("explorer.exe")
                .arg(&path)
                .spawn();
        }
    }
}

/// 搜索 Cursor 可执行文件路径
fn find_cursor_exe() -> Option<PathBuf> {
    // 先检查用户配置
    if let Some(configured) = get_configured_cursor_path() {
        if configured.exists() {
            return Some(configured);
        }
    }

    let candidates: Vec<PathBuf> = if cfg!(target_os = "windows") {
        let localappdata = std::env::var("LOCALAPPDATA").unwrap_or_default();
        let programfiles = std::env::var("PROGRAMFILES").unwrap_or_default();
        let programfiles_x86 = std::env::var("PROGRAMFILES(X86)").unwrap_or_default();
        vec![
            PathBuf::from(&localappdata).join("Programs/Cursor/Cursor.exe"),
            PathBuf::from(&localappdata).join("Cursor/Cursor.exe"),
            PathBuf::from(&programfiles).join("Cursor/Cursor.exe"),
            PathBuf::from(&programfiles_x86).join("Cursor/Cursor.exe"),
        ]
    } else {
        vec![]
    };

    for c in candidates {
        if c.exists() {
            return Some(c);
        }
    }
    None
}

// ============================================================================
// 机器码重置
// 移植自 Cl (resetWindowsMachineGuid), Lg (resetStorageJsonIds),
//           Ng (resetMachineIdFile), Dg (resetMacCursorDetection),
//           Fg (cleanMacCursorDirectories)
// ============================================================================

/// 重置 Windows 注册表 MachineGuid
pub fn reset_windows_machine_guid() -> OperationResult {
    if !cfg!(target_os = "windows") {
        return OperationResult {
            success: false,
            message: "仅支持 Windows 系统".into(),
            old_guid: None, new_guid: None, backup_file: None,
            storage_json_status: None, storage_json_path: None,
            registry_clean_success: None, mac_hardware_reset_success: None,
            modified_items: None,
        };
    }

    let home = std::env::var("USERPROFILE")
        .or_else(|_| std::env::var("HOME"))
        .unwrap_or_else(|_| dirs::home_dir().map(|p| p.to_string_lossy().to_string()).unwrap_or_default());
    let backup_dir = PathBuf::from(&home).join("MachineGuid_Backups");
    let _ = std::fs::create_dir_all(&backup_dir);

    // 读取当前 MachineGuid
    let old_guid = Command::new("powershell")
        .args(["-Command", "Get-ItemProperty -Path 'HKLM:\\SOFTWARE\\Microsoft\\Cryptography' -Name MachineGuid | Select-Object -ExpandProperty MachineGuid"])
        .output()
        .ok()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_default();

    // 备份原始值
    let mut backup_file = None;
    if !old_guid.is_empty() {
        let existing_backups: Vec<_> = std::fs::read_dir(&backup_dir)
            .map(|rd| rd.flatten()
                .filter(|e| {
                    let name = e.file_name().to_string_lossy().to_string();
                    name.starts_with("MachineGuid_") && name.ends_with(".txt")
                })
                .collect())
            .unwrap_or_default();

        if existing_backups.is_empty() {
            let timestamp = chrono::Utc::now().format("%Y-%m-%dT%H-%M-%S").to_string();
            let bf = backup_dir.join(format!("MachineGuid_{}.txt", timestamp));
            let _ = std::fs::write(&bf, &old_guid);
            backup_file = Some(bf.to_string_lossy().to_string());
        } else if let Some(first) = existing_backups.first() {
            backup_file = Some(first.path().to_string_lossy().to_string());
        }
    }

    // 生成新 GUID
    let new_guid = generate_device_id().to_uppercase();

    // 写入注册表
    let write_cmd = format!(
        "Set-ItemProperty -Path 'HKLM:\\SOFTWARE\\Microsoft\\Cryptography' -Name MachineGuid -Value '{}'",
        new_guid
    );
    match Command::new("powershell")
        .args(["-Command", &write_cmd])
        .output()
    {
        Ok(_) => {
            // 验证
            let verify_cmd = "Get-ItemProperty -Path 'HKLM:\\SOFTWARE\\Microsoft\\Cryptography' -Name MachineGuid | Select-Object -ExpandProperty MachineGuid";
            let verified = Command::new("powershell")
                .args(["-Command", verify_cmd])
                .output()
                .ok()
                .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
                .unwrap_or_default();

            if verified == new_guid {
                OperationResult {
                    success: true,
                    message: "注册表 MachineGuid 重置成功".into(),
                    old_guid: Some(old_guid),
                    new_guid: Some(new_guid),
                    backup_file,
                    storage_json_status: None, storage_json_path: None,
                    registry_clean_success: None, mac_hardware_reset_success: None,
                    modified_items: None,
                }
            } else {
                OperationResult {
                    success: false,
                    message: format!("验证失败：当前值 {} 与预期 {} 不匹配", verified, new_guid),
                    old_guid: None, new_guid: None, backup_file: None,
                    storage_json_status: None, storage_json_path: None,
                    registry_clean_success: None, mac_hardware_reset_success: None,
                    modified_items: None,
                }
            }
        }
        Err(e) => {
            let msg = e.to_string();
            if msg.contains("Access is denied") || msg.contains("拒绝访问") {
                OperationResult {
                    success: false,
                    message: "权限不足：需要以管理员身份运行本程序".into(),
                    old_guid: None, new_guid: None, backup_file: None,
                    storage_json_status: None, storage_json_path: None,
                    registry_clean_success: None, mac_hardware_reset_success: None,
                    modified_items: None,
                }
            } else {
                OperationResult {
                    success: false,
                    message: format!("写入注册表失败: {}", msg),
                    old_guid: None, new_guid: None, backup_file: None,
                    storage_json_status: None, storage_json_path: None,
                    registry_clean_success: None, mac_hardware_reset_success: None,
                    modified_items: None,
                }
            }
        }
    }
}

/// 重置 storage.json 中的 telemetry IDs
pub fn reset_storage_json_ids() -> OperationResult {
    let path = get_cursor_storage_json_path();
    let dir = path.parent().unwrap_or_else(|| std::path::Path::new("."));
    let _ = std::fs::create_dir_all(dir);

    let mut data: serde_json::Value = if path.exists() {
        std::fs::read_to_string(&path)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_else(|| serde_json::json!({}))
    } else {
        serde_json::json!({})
    };

    data["telemetry.machineId"] = serde_json::Value::String(generate_machine_id());
    data["telemetry.macMachineId"] = serde_json::Value::String(generate_mac_machine_id());
    data["telemetry.devDeviceId"] = serde_json::Value::String(generate_device_id());
    data["telemetry.sqmId"] = serde_json::Value::String(generate_sqm_id());

    match std::fs::write(&path, serde_json::to_string_pretty(&data).unwrap_or_default()) {
        Ok(_) => OperationResult {
            success: true,
            message: "storage.json telemetry IDs 已重置".into(),
            old_guid: None, new_guid: None, backup_file: None,
            storage_json_status: None, storage_json_path: None,
            registry_clean_success: None, mac_hardware_reset_success: None,
            modified_items: None,
        },
        Err(e) => OperationResult {
            success: false,
            message: format!("重置 storage.json 失败: {}", e),
            old_guid: None, new_guid: None, backup_file: None,
            storage_json_status: None, storage_json_path: None,
            registry_clean_success: None, mac_hardware_reset_success: None,
            modified_items: None,
        },
    }
}

/// 重置 machineId 文件
pub fn reset_machine_id_file() -> OperationResult {
    let path = get_cursor_machine_id_path();
    let dir = path.parent().unwrap_or_else(|| std::path::Path::new("."));
    let _ = std::fs::create_dir_all(dir);

    let new_id = generate_device_id();
    match std::fs::write(&path, &new_id) {
        Ok(_) => OperationResult {
            success: true,
            message: format!("machineId 文件已重置: {}...", &new_id[..8.min(new_id.len())]),
            old_guid: None, new_guid: None, backup_file: None,
            storage_json_status: None, storage_json_path: None,
            registry_clean_success: None, mac_hardware_reset_success: None,
            modified_items: None,
        },
        Err(e) => OperationResult {
            success: false,
            message: format!("重置 machineId 文件失败: {}", e),
            old_guid: None, new_guid: None, backup_file: None,
            storage_json_status: None, storage_json_path: None,
            registry_clean_success: None, mac_hardware_reset_success: None,
            modified_items: None,
        },
    }
}

// ============================================================================
// 环境清理
// 移植自 Wg (cleanCursorEnvironment)
// ============================================================================

/// 清理 Cursor 环境 (全面清理)
pub fn clean_cursor_environment() -> OperationResult {
    let storage_json_path = get_cursor_storage_json_path();
    let storage_json_path_str = storage_json_path.to_string_lossy().to_string();

    // 1. 重置 storage.json
    let storage_result = reset_storage_json_ids();
    let storage_json_status = if storage_result.success { "updated" } else { "failed" };

    // 2. 清理 state.vscdb
    let db_path = get_cursor_db_path();
    if db_path.exists() {
        let wal_path = format!("{}-wal", db_path.display());
        let shm_path = format!("{}-shm", db_path.display());
        let _ = std::fs::remove_file(&wal_path);
        let _ = std::fs::remove_file(&shm_path);

        if let Ok(conn) = rusqlite::Connection::open(&db_path) {
            let auth_keys = [
                "cursorAuth/accessToken",
                "cursorAuth/refreshToken",
                "cursorAuth/cachedEmail",
                "cursorAuth/cachedSignUpType",
                "cursorAuth/stripeMembershipType",
                "cursorAuth/onboardingDate",
            ];
            for key in &auth_keys {
                let _ = conn.execute("DELETE FROM ItemTable WHERE key = ?1", rusqlite::params![key]);
            }

            // 重置 serviceMachineId
            let service_id = uuid::Uuid::new_v4().to_string();
            let _ = conn.execute(
                "INSERT OR REPLACE INTO ItemTable (key, value) VALUES (?1, ?2)",
                rusqlite::params!["storage.serviceMachineId", service_id],
            );

            // 清理 telemetry 日期
            let date_keys = [
                "telemetry.firstSessionDate",
                "telemetry.lastSessionDate",
                "telemetry.currentSessionDate",
            ];
            for key in &date_keys {
                let _ = conn.execute("DELETE FROM ItemTable WHERE key = ?1", rusqlite::params![key]);
            }

            // 清理 composer chat 历史
            let _ = conn.execute(
                "DELETE FROM ItemTable WHERE key LIKE 'workbench.panel.composerChatViewPane.%'",
                [],
            );

            // 清理 editor override cache
            let _ = conn.execute(
                "DELETE FROM ItemTable WHERE key = 'editorOverrideService.cache'",
                [],
            );
        }
    }

    // 3. 重置 machineId 文件
    let machine_id_path = get_cursor_machine_id_path();
    if machine_id_path.exists() {
        let _ = std::fs::write(&machine_id_path, generate_device_id());
    }

    // 4. 平台特定操作
    let mut old_guid = None;
    let mut new_guid = None;
    let mut registry_clean_success = false;

    if cfg!(target_os = "windows") {
        let result = reset_windows_machine_guid();
        old_guid = result.old_guid;
        new_guid = result.new_guid;
        registry_clean_success = result.success;
    }

    OperationResult {
        success: true,
        message: "环境清理完成".into(),
        old_guid,
        new_guid,
        backup_file: None,
        storage_json_status: Some(storage_json_status.to_string()),
        storage_json_path: Some(storage_json_path_str),
        registry_clean_success: Some(registry_clean_success),
        mac_hardware_reset_success: None,
        modified_items: None,
    }
}

// ============================================================================
// 本地账号读取
// 移植自 kl (getLocalCursorAccount), _l (fetchCursorUsageDetailed),
//           Eo (fetchCursorUsage), jg (fetchCursorUserInfo),
//           Ig (buildSessionToken)
// ============================================================================

/// 从本地 Cursor 数据库读取账号信息
pub fn get_local_cursor_account() -> Option<CursorAccountInfo> {
    let db_path = get_cursor_db_path();
    if !db_path.exists() {
        return None;
    }

    let conn = rusqlite::Connection::open(&db_path).ok()?;
    let mut stmt = conn
        .prepare("SELECT key, value FROM ItemTable WHERE key LIKE 'cursorAuth%'")
        .ok()?;

    let rows = stmt
        .query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })
        .ok()?;

    let mut map: HashMap<String, String> = HashMap::new();
    for row in rows.flatten() {
        let key = row.0.replace("cursorAuth/", "");
        map.insert(key, row.1);
    }

    let email = map.get("cachedEmail")?.clone();
    let access_token = map.get("accessToken")?.clone();

    // 从 JWT 提取 user_id
    let user_id = access_token
        .split('.')
        .nth(1)
        .and_then(|payload| {
            let decoded = base64_decode(payload);
            serde_json::from_str::<serde_json::Value>(&decoded)
                .ok()
                .and_then(|v| v.get("sub").and_then(|s| s.as_str().map(|s| s.to_string())))
        });

    Some(CursorAccountInfo {
        email,
        access_token,
        refresh_token: map.get("refreshToken").cloned().unwrap_or_default(),
        sign_up_type: map.get("cachedSignUpType").cloned(),
        membership_type: map.get("stripeMembershipType").cloned(),
        onboarding_date: map.get("onboardingDate").cloned(),
        user_id,
    })
}

/// 构建 Session Token (user_id::token 格式)
pub fn build_session_token(token: &str) -> String {
    if token.contains("::") {
        return token.to_string();
    }
    if token.starts_with("eyJ") {
        if let Some(payload) = token.split('.').nth(1) {
            let decoded = base64_decode(payload);
            if let Ok(json) = serde_json::from_str::<serde_json::Value>(&decoded) {
                if let Some(sub) = json.get("sub").and_then(|s| s.as_str()) {
                    return format!("{}::{}", sub, token);
                }
            }
        }
    }
    token.to_string()
}

/// 获取 Cursor 使用信息 (额度)
pub async fn fetch_cursor_usage(token: &str) -> Result<UsageInfo, String> {
    if token.is_empty() {
        return Err("未提供 Token".into());
    }

    let session_token = build_session_token(token);
    let encoded = percent_encoding_encode(&session_token);

    let client = reqwest::Client::new();

    // 先尝试 Cookie 方式
    let resp = client
        .get("https://cursor.com/api/usage-summary")
        .header("Cookie", format!("WorkosCursorSessionToken={}", encoded))
        .header("User-Agent", "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36")
        .header("Accept", "*/*")
        .header("Referer", "https://cursor.com/cn/dashboard")
        .send()
        .await
        .map_err(|e| format!("请求失败: {}", e))?;

    let status = resp.status().as_u16();
    if !resp.status().is_success() {
        // 尝试 Bearer Token 方式
        if status == 401 {
            let resp2 = client
                .get("https://cursor.com/api/usage-summary")
                .header("Authorization", format!("Bearer {}", token))
                .header("User-Agent", "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36")
                .header("Accept", "*/*")
                .header("Referer", "https://cursor.com/cn/dashboard")
                .send()
                .await
                .map_err(|e| format!("请求失败: {}", e))?;

            if !resp2.status().is_success() {
                return Err(format!("API 错误: {}", resp2.status()));
            }

            return parse_usage_response(resp2).await;
        }
        return Err(format!("API 错误: {}", status));
    }

    parse_usage_response(resp).await
}

async fn parse_usage_response(resp: reqwest::Response) -> Result<UsageInfo, String> {
    let json: serde_json::Value = resp
        .json()
        .await
        .map_err(|e| format!("解析 JSON 失败: {}", e))?;

    let plan = json
        .get("membershipType")
        .and_then(|v| v.as_str())
        .unwrap_or("free")
        .to_string();

    let individual = json
        .get("individualUsage")
        .and_then(|v| v.as_object())
        .cloned()
        .unwrap_or_default();

    let auto_percent = individual
        .get("autoPercentUsed")
        .and_then(|v| v.as_f64())
        .unwrap_or(0.0);
    let api_percent = individual
        .get("apiPercentUsed")
        .and_then(|v| v.as_f64())
        .unwrap_or(0.0);
    let total_percent = individual
        .get("totalPercentUsed")
        .and_then(|v| v.as_f64())
        .unwrap_or(0.0);

    let used = individual.get("used").and_then(|v| v.as_f64()).unwrap_or(0.0);
    let limit = individual.get("limit").and_then(|v| v.as_f64());

    let (usage_limit, usage_count) = if let Some(lim) = limit {
        if lim > 0.0 {
            (lim / 100.0, used / 100.0)
        } else {
            (0.0, used / 100.0)
        }
    } else {
        // 反推额度
        let breakdown_total = individual
            .get("breakdown")
            .and_then(|b| b.get("total"))
            .and_then(|v| v.as_f64())
            .unwrap_or(0.0);

        if total_percent > 0.0 && breakdown_total > 0.0 {
            let estimated = breakdown_total / (total_percent / 100.0);
            let candidates = [100.0, 200.0, 500.0, 1000.0, 2000.0, 5000.0];
            let closest = candidates
                .iter()
                .min_by(|a, b| {
                    let da = (**a - estimated).abs();
                    let db = (**b - estimated).abs();
                    da.partial_cmp(&db).unwrap()
                })
                .copied()
                .unwrap_or(0.0);
            (closest / 100.0, breakdown_total / 100.0)
        } else {
            (0.0, breakdown_total / 100.0)
        }
    };

    Ok(UsageInfo {
        plan,
        usage_limit,
        usage_count,
        remaining_credits: (usage_limit - usage_count).max(0.0),
        plan_expiry: json
            .get("billingCycleEnd")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string()),
        billing_cycle_start: json
            .get("billingCycleStart")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string()),
        billing_cycle_end: json
            .get("billingCycleEnd")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string()),
        is_unlimited: json
            .get("isUnlimited")
            .and_then(|v| v.as_bool())
            .unwrap_or(false),
        auto_percent_used: auto_percent,
        api_percent_used: api_percent,
        total_percent_used: total_percent,
    })
}

/// 获取 Cursor 用户信息
pub async fn fetch_cursor_user_info(token: &str) -> Option<(String, String)> {
    if token.is_empty() {
        return None;
    }

    let encoded = percent_encoding_encode(token);
    let client = reqwest::Client::new();

    let resp = client
        .get("https://cursor.com/api/auth/me")
        .header("Cookie", format!("WorkosCursorSessionToken={}", encoded))
        .header("User-Agent", "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36")
        .header("Accept", "*/*")
        .send()
        .await
        .ok()?;

    if !resp.status().is_success() {
        return None;
    }

    let json: serde_json::Value = resp.json().await.ok()?;
    let email = json
        .get("email")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let name = json
        .get("name")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();

    Some((email, name))
}

// ============================================================================
// 备份恢复
// 移植自 Jg (restoreOriginalMachineGuid), Vg (restoreOriginalMachineGuidWin),
//           Xg (getMachineGuidBackupInfo)
// ============================================================================

/// 恢复原始 MachineGuid
pub fn restore_original_machine_guid() -> OperationResult {
    if cfg!(target_os = "windows") {
        restore_original_machine_guid_win()
    } else {
        OperationResult {
            success: false,
            message: "仅支持 Windows 和 macOS 系统".into(),
            old_guid: None, new_guid: None, backup_file: None,
            storage_json_status: None, storage_json_path: None,
            registry_clean_success: None, mac_hardware_reset_success: None,
            modified_items: None,
        }
    }
}

fn restore_original_machine_guid_win() -> OperationResult {
    let home = std::env::var("USERPROFILE")
        .or_else(|_| std::env::var("HOME"))
        .unwrap_or_default();
    let backup_dir = PathBuf::from(&home).join("MachineGuid_Backups");

    if !backup_dir.exists() {
        return OperationResult {
            success: false,
            message: "未找到备份目录，无法恢复原始机器码".into(),
            old_guid: None, new_guid: None, backup_file: None,
            storage_json_status: None, storage_json_path: None,
            registry_clean_success: None, mac_hardware_reset_success: None,
            modified_items: None,
        };
    }

    let mut backups: Vec<_> = std::fs::read_dir(&backup_dir)
        .map(|rd| {
            rd.flatten()
                .filter(|e| {
                    let name = e.file_name().to_string_lossy().to_string();
                    name.starts_with("MachineGuid_") && name.ends_with(".txt")
                })
                .collect()
        })
        .unwrap_or_default();

    backups.sort_by_key(|e| e.file_name());

    if backups.is_empty() {
        return OperationResult {
            success: false,
            message: "未找到任何机器码备份文件".into(),
            old_guid: None, new_guid: None, backup_file: None,
            storage_json_status: None, storage_json_path: None,
            registry_clean_success: None, mac_hardware_reset_success: None,
            modified_items: None,
        };
    }

    let backup_path = backups[0].path();
    let guid = std::fs::read_to_string(&backup_path)
        .unwrap_or_default()
        .trim()
        .to_string();

    if guid.is_empty() {
        return OperationResult {
            success: false,
            message: "备份文件为空，无法恢复".into(),
            old_guid: None, new_guid: None, backup_file: None,
            storage_json_status: None, storage_json_path: None,
            registry_clean_success: None, mac_hardware_reset_success: None,
            modified_items: None,
        };
    }

    let write_cmd = format!(
        "Set-ItemProperty -Path 'HKLM:\\SOFTWARE\\Microsoft\\Cryptography' -Name MachineGuid -Value '{}'",
        guid
    );
    match Command::new("powershell")
        .args(["-Command", &write_cmd])
        .output()
    {
        Ok(_) => {
            let verify_cmd = "Get-ItemProperty -Path 'HKLM:\\SOFTWARE\\Microsoft\\Cryptography' -Name MachineGuid | Select-Object -ExpandProperty MachineGuid";
            let verified = Command::new("powershell")
                .args(["-Command", verify_cmd])
                .output()
                .ok()
                .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
                .unwrap_or_default();

            if verified == guid {
                OperationResult {
                    success: true,
                    message: format!("已成功恢复原始机器码: {}", guid),
                    old_guid: None,
                    new_guid: Some(guid),
                    backup_file: Some(backup_path.to_string_lossy().to_string()),
                    storage_json_status: None, storage_json_path: None,
                    registry_clean_success: None, mac_hardware_reset_success: None,
                    modified_items: None,
                }
            } else {
                OperationResult {
                    success: false,
                    message: "恢复后验证失败，机器码未正确设置".into(),
                    old_guid: None, new_guid: None, backup_file: None,
                    storage_json_status: None, storage_json_path: None,
                    registry_clean_success: None, mac_hardware_reset_success: None,
                    modified_items: None,
                }
            }
        }
        Err(e) => {
            let msg = e.to_string();
            if msg.contains("权限") || msg.contains("拒绝访问") || msg.contains("Access is denied") {
                OperationResult {
                    success: false,
                    message: "权限不足，请以管理员身份运行程序".into(),
                    old_guid: None, new_guid: None, backup_file: None,
                    storage_json_status: None, storage_json_path: None,
                    registry_clean_success: None, mac_hardware_reset_success: None,
                    modified_items: None,
                }
            } else {
                OperationResult {
                    success: false,
                    message: format!("恢复失败: {}", msg),
                    old_guid: None, new_guid: None, backup_file: None,
                    storage_json_status: None, storage_json_path: None,
                    registry_clean_success: None, mac_hardware_reset_success: None,
                    modified_items: None,
                }
            }
        }
    }
}

/// 获取 MachineGuid 备份信息
pub fn get_machine_guid_backup_info() -> MachineGuidBackupInfo {
    let mut result = MachineGuidBackupInfo {
        success: true,
        backups: Vec::new(),
        has_mac_backup: false,
    };

    if cfg!(target_os = "windows") {
        let home = std::env::var("USERPROFILE")
            .or_else(|_| std::env::var("HOME"))
            .unwrap_or_default();
        let backup_dir = PathBuf::from(&home).join("MachineGuid_Backups");

        if backup_dir.exists() {
            let mut entries: Vec<_> = std::fs::read_dir(&backup_dir)
                .map(|rd| {
                    rd.flatten()
                        .filter(|e| {
                            let name = e.file_name().to_string_lossy().to_string();
                            name.starts_with("MachineGuid_") && name.ends_with(".txt")
                        })
                        .collect()
                })
                .unwrap_or_default();
            entries.sort_by_key(|e| e.file_name());

            for entry in entries {
                let path = entry.path();
                let name = entry.file_name().to_string_lossy().to_string();
                let guid = std::fs::read_to_string(&path)
                    .unwrap_or_default()
                    .trim()
                    .to_string();
                let timestamp = name
                    .replace("MachineGuid_", "")
                    .replace(".txt", "");
                result.backups.push(BackupInfo {
                    file: name,
                    timestamp,
                    guid,
                });
            }
        }
    }

    if cfg!(target_os = "macos") {
        let home = std::env::var("HOME").unwrap_or_default();
        let cursor_backup_app = PathBuf::from("/Applications/Cursor.backup.app");
        let main_js_bak = PathBuf::from("/Applications/Cursor.app/Contents/Resources/app/out/main.js.bak");
        let safe_backup = PathBuf::from(&home).join(".cursor-backups/main.js.bak");

        result.has_mac_backup =
            cursor_backup_app.exists() || main_js_bak.exists() || safe_backup.exists();

        if cursor_backup_app.exists() {
            result.backups.push(BackupInfo {
                file: "Cursor.backup.app".into(),
                timestamp: "app-backup".into(),
                guid: "完整应用备份".into(),
            });
        }
        if main_js_bak.exists() {
            result.backups.push(BackupInfo {
                file: "main.js.bak".into(),
                timestamp: "file-backup".into(),
                guid: "应用内文件备份".into(),
            });
        }
        if safe_backup.exists() {
            result.backups.push(BackupInfo {
                file: "~/.cursor-backups/main.js.bak".into(),
                timestamp: "safe-backup".into(),
                guid: "安全备份位置".into(),
            });
        }
    }

    result
}

// ============================================================================
// 无感换号环境检测
// 移植自 Tl (checkSeamlessSetup), Jr (getSeamlessSetupInfoPath)
// ============================================================================

/// 获取无感换号 setup 信息路径
fn get_seamless_setup_info_path() -> PathBuf {
    let home = dirs::home_dir().unwrap_or_else(|| PathBuf::from("."));
    home.join(".jzzcg-bridge/cursor-setup-info.json")
}

/// 检查无感换号环境配置状态
pub fn check_seamless_setup() -> SeamlessSetupInfo {
    let main_js_path = get_cursor_main_js_path();
    let app_dir = main_js_path
        .as_ref()
        .and_then(|p| p.parent().and_then(|pp| pp.parent()));

    let mut extension_installed = false;
    let mut product_json_patched = false;
    let mut workbench_patched = false;
    let mut version_match = false;
    let mut cursor_app_path = None;

    if let Some(dir) = app_dir {
        cursor_app_path = Some(dir.to_string_lossy().to_string());

        // 检查扩展
        let ext_dir = dir.join("extensions/jzzcg-ide-bridge");
        extension_installed = ext_dir.join("out/extension.js").exists();

        // 检查 product.json
        let product_json_path = dir.join("product.json");
        if product_json_path.exists() {
            if let Ok(content) = std::fs::read_to_string(&product_json_path) {
                if let Ok(json) = serde_json::from_str::<serde_json::Value>(&content) {
                    if let Some(proposals) = json
                        .get("extensionEnabledApiProposals")
                        .and_then(|v| v.as_object())
                    {
                        if let Some(cursor_prop) = proposals.get("jzzcg.jzzcg-ide-bridge") {
                            if let Some(arr) = cursor_prop.as_array() {
                                product_json_patched =
                                    arr.iter().any(|v| v.as_str() == Some("cursor"));
                            }
                        }
                    }

                    // 检查版本匹配
                    let setup_info_path = get_seamless_setup_info_path();
                    if setup_info_path.exists() {
                        if let Ok(setup_content) = std::fs::read_to_string(&setup_info_path) {
                            if let Ok(setup_json) =
                                serde_json::from_str::<serde_json::Value>(&setup_content)
                            {
                                if let (Some(setup_commit), Some(json_commit)) = (
                                    setup_json.get("commit").and_then(|v| v.as_str()),
                                    json.get("commit").and_then(|v| v.as_str()),
                                ) {
                                    version_match =
                                        !setup_commit.is_empty() && setup_commit == json_commit;
                                }
                            }
                        }
                    }
                }
            }
        }

        // 检查 workbench patch
        if let Some(workbench_path) = get_cursor_workbench_path() {
            if workbench_path.exists() {
                if let Ok(content) = std::fs::read_to_string(&workbench_path) {
                    workbench_patched = content.contains("jzzcg-v");
                }
            }
        }
    }

    SeamlessSetupInfo {
        extension_installed,
        product_json_patched,
        workbench_patched,
        version_match,
        all_ready: extension_installed
            && product_json_patched
            && workbench_patched
            && version_match,
        cursor_app_path,
    }
}

// ============================================================================
// 辅助函数
// ============================================================================

/// URL percent-encoding 解码
fn percent_encoding_decode(s: &str) -> String {
    let mut result = String::new();
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c == '%' {
            let hex: String = chars.by_ref().take(2).collect();
            if hex.len() == 2 {
                if let Ok(byte) = u8::from_str_radix(&hex, 16) {
                    result.push(byte as char);
                    continue;
                }
            }
            result.push('%');
            result.push_str(&hex);
        } else if c == '+' {
            result.push(' ');
        } else {
            result.push(c);
        }
    }
    result
}

/// URL percent-encoding 编码
fn percent_encoding_encode(s: &str) -> String {
    let mut result = String::new();
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                result.push(b as char);
            }
            _ => {
                result.push_str(&format!("%{:02X}", b));
            }
        }
    }
    result
}

/// Base64 解码 (URL-safe 兼容)
fn base64_decode(s: &str) -> String {
    // 添加 padding
    let mut padded = s.to_string();
    while padded.len() % 4 != 0 {
        padded.push('=');
    }
    // URL-safe base64 替换
    let standard = padded.replace('-', "+").replace('_', "/");

    // 简单 base64 解码
    use base64::{Engine as _, engine::general_purpose::STANDARD};
    match STANDARD.decode(&standard) {
        Ok(bytes) => String::from_utf8_lossy(&bytes).to_string(),
        Err(_) => String::new(),
    }
}
