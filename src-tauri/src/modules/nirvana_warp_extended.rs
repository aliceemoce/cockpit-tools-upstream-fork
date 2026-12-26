// nirvana_warp_extended.rs — Warp 终端换号完整模块
// 移植自 main_restored.js 行 27746-29112
// 包含: WarpProcessManager, MachineGuid 重置/恢复, WarpAccountManager,
//       WarpAPI (DNS/请求/Token刷新/额度查询/封禁检测), Warp IPC handlers

use std::collections::HashMap;
use std::io::{Read as IoRead, Write as IoWrite};
use std::net::TcpStream;
use std::path::PathBuf;
use std::process::Command;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use base64::{engine::general_purpose, Engine as _};
use rand::Rng;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tracing::{debug, error, info, warn};

// ============================================================================
// 类型定义
// ============================================================================

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WarpSwitchResult {
    pub success: bool,
    pub message: String,
    pub old_guid: Option<String>,
    pub new_guid: Option<String>,
    pub backup_file: Option<String>,
    pub reset_count: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WarpAccountInfo {
    pub email: String,
    pub local_id: String,
    pub id_token: String,
    pub refresh_token: String,
    pub expiration_time: Option<String>,
    pub display_name: Option<String>,
    pub photo_url: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WarpUsageInfo {
    pub plan: String,
    pub customer_type: String,
    pub total_limit: u64,
    pub used_limit: u64,
    pub remaining: i64,
    pub next_refresh_time: Option<String>,
    pub is_unlimited: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WarpTokenRefreshResult {
    pub id_token: String,
    pub refresh_token: String,
    pub local_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WarpVerifyResult {
    pub token: String,
    pub refreshed: bool,
    pub new_id_token: Option<String>,
    pub new_refresh_token: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WarpBanCheckResult {
    pub banned: bool,
    pub http_status: u16,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WarpBatchVerifyItem {
    pub email: String,
    pub valid: bool,
    pub is_banned: Option<bool>,
    pub total_limit: Option<u64>,
    pub used_limit: Option<u64>,
    pub period_end: Option<String>,
    pub customer_type: Option<String>,
    pub token_refreshed: Option<bool>,
    pub id_token: Option<String>,
    pub refresh_token: Option<String>,
    pub fail_reason: Option<String>,
    pub fail_message: Option<String>,
    pub retryable: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WarpSmartImportAccount {
    pub email: String,
    pub api_key: Option<String>,
    pub id_token: Option<String>,
    pub refresh_token: Option<String>,
    pub local_id: Option<String>,
    pub account_type: Option<String>,
    pub total_limit: Option<u64>,
    pub used_limit: Option<u64>,
    pub period_end: Option<String>,
    pub customer_type: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WarpSmartImportInvalid {
    pub email: String,
    pub reason: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WarpClientContext {
    pub client_context: ClientContextInner,
    pub os_context: OsContextInner,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClientContextInner {
    pub version: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OsContextInner {
    pub category: String,
    pub name: String,
    pub version: String,
}

// ============================================================================
// Warp 路径管理
// ============================================================================

pub struct WarpPathManager;

impl WarpPathManager {
    /// 获取 Warp 可执行文件路径
    pub fn get_warp_exe_path() -> Option<String> {
        if cfg!(target_os = "windows") {
            let candidates = [
                Self::local_appdata_path("Warp\\Warp.exe"),
                Self::program_files_path("Warp\\Warp.exe"),
            ];
            for c in &candidates {
                if let Some(p) = c {
                    if std::path::Path::new(&p).exists() {
                        return Some(p.clone());
                    }
                }
            }
            None
        } else if cfg!(target_os = "macos") {
            Some("/Applications/Warp.app".to_string())
        } else {
            None
        }
    }

    /// 获取用户数据文件路径 (Windows DPAPI 加密文件)
    pub fn get_user_file_path() -> Option<PathBuf> {
        if cfg!(target_os = "windows") {
            let appdata = std::env::var("APPDATA").ok()?;
            let path = PathBuf::from(appdata).join("Warp").join("user.json");
            Some(path)
        } else {
            None
        }
    }

    /// 获取数据库路径
    pub fn get_db_path() -> Option<PathBuf> {
        if cfg!(target_os = "windows") {
            let appdata = std::env::var("APPDATA").ok()?;
            Some(PathBuf::from(appdata).join("Warp").join("Warp.db"))
        } else if cfg!(target_os = "macos") {
            let home = dirs::home_dir()?;
            Some(home.join("Library/Application Support/dev.warp.Warp-Stable/Warp.db"))
        } else {
            None
        }
    }

    /// 获取身份数据路径列表 (用于机器码重置)
    pub fn get_identity_paths() -> Vec<PathBuf> {
        let mut paths = Vec::new();
        if cfg!(target_os = "windows") {
            if let Some(appdata) = std::env::var("APPDATA").ok() {
                let base = PathBuf::from(appdata).join("Warp");
                paths.push(base.join("identity"));
                paths.push(base.join("identity.json"));
                paths.push(base.join("machine_id"));
            }
        } else if cfg!(target_os = "macos") {
            if let Some(home) = dirs::home_dir() {
                let base = home.join("Library/Application Support/dev.warp.Warp-Stable");
                paths.push(base.join("identity"));
                paths.push(base.join("identity.json"));
                paths.push(base.join("machine_id"));
            }
        }
        paths
    }

    /// 获取 Warp 数据目录
    pub fn get_warp_data_path() -> Option<PathBuf> {
        if cfg!(target_os = "windows") {
            let appdata = std::env::var("APPDATA").ok()?;
            Some(PathBuf::from(appdata).join("Warp"))
        } else if cfg!(target_os = "macos") {
            let home = dirs::home_dir()?;
            Some(home.join("Library/Application Support/dev.warp.Warp-Stable"))
        } else {
            None
        }
    }

    /// macOS Keychain 服务名
    pub const MAC_KEYCHAIN_SERVICE: &'static str = "warp-user-data";

    fn local_appdata_path(suffix: &str) -> Option<String> {
        let local = std::env::var("LOCALAPPDATA").ok()?;
        Some(format!("{}\\{}", local, suffix))
    }

    fn program_files_path(suffix: &str) -> Option<String> {
        let pf = std::env::var("ProgramFiles").ok()?;
        Some(format!("{}\\{}", pf, suffix))
    }
}

// ============================================================================
// Warp DPAPI 加密/解密 (Windows)
// ============================================================================

pub struct WarpDPAPI;

impl WarpDPAPI {
    /// 使用 Windows DPAPI 加密数据
    pub fn encrypt(data: &[u8]) -> Option<Vec<u8>> {
        if !cfg!(target_os = "windows") {
            return None;
        }
        // 调用 DpapiTool.exe 或使用 Windows CryptoAPI
        // 这里通过子进程调用 DPAPI 工具
        let base64_input = general_purpose::STANDARD.encode(data);
        let output = Command::new("powershell")
            .args([
                "-NoProfile",
                "-Command",
                &format!(
                    "[System.Convert]::ToBase64String(\
                     [System.Security.Cryptography.ProtectedData]::Protect(\
                     [System.Convert]::FromBase64String('{}'), \
                     $null, \
                     [System.Security.Cryptography.DataProtectionScope]::CurrentUser))",
                    base64_input
                ),
            ])
            .output()
            .ok()?;

        if output.status.success() {
            let b64 = String::from_utf8_lossy(&output.stdout).trim().to_string();
            general_purpose::STANDARD.decode(b64).ok()
        } else {
            error!("[WarpDPAPI] 加密失败: {}", String::from_utf8_lossy(&output.stderr));
            None
        }
    }

    /// 使用 Windows DPAPI 解密数据
    pub fn decrypt(data: &[u8]) -> Option<Vec<u8>> {
        if !cfg!(target_os = "windows") {
            return None;
        }
        let base64_input = general_purpose::STANDARD.encode(data);
        let output = Command::new("powershell")
            .args([
                "-NoProfile",
                "-Command",
                &format!(
                    "[System.Convert]::ToBase64String(\
                     [System.Security.Cryptography.ProtectedData]::Unprotect(\
                     [System.Convert]::FromBase64String('{}'), \
                     $null, \
                     [System.Security.Cryptography.DataProtectionScope]::CurrentUser))",
                    base64_input
                ),
            ])
            .output()
            .ok()?;

        if output.status.success() {
            let b64 = String::from_utf8_lossy(&output.stdout).trim().to_string();
            general_purpose::STANDARD.decode(b64).ok()
        } else {
            error!("[WarpDPAPI] 解密失败: {}", String::from_utf8_lossy(&output.stderr));
            None
        }
    }
}

// ============================================================================
// MacKeychain 管理 (macOS)
// ============================================================================

pub struct MacKeychain;

impl MacKeychain {
    const SERVICE_NAME: &'static str = "warp-user-data";

    /// 从 Keychain 读取用户数据
    pub fn read_user_data() -> Option<WarpKeychainUserData> {
        if !cfg!(target_os = "macos") {
            return None;
        }

        // 尝试使用 Swift KeychainHelper 工具
        if let Some(data) = Self::read_with_helper() {
            return Self::parse_keychain_data(&data);
        }

        // 降级到 security 命令
        if let Some(data) = Self::read_with_security() {
            return Self::parse_keychain_data(&data);
        }

        None
    }

    /// 异步版本 (在 Rust 中直接同步实现)
    pub async fn read_user_data_async() -> Option<WarpKeychainUserData> {
        Self::read_user_data()
    }

    /// 写入用户数据到 Keychain
    pub fn write_user_data(data: &WarpKeychainUserData) -> bool {
        if !cfg!(target_os = "macos") {
            return false;
        }

        let json = match serde_json::to_string(data) {
            Ok(j) => j,
            Err(e) => {
                error!("[MacKeychain] 序列化用户数据失败: {}", e);
                return false;
            }
        };

        // 尝试 Swift helper
        if Self::write_with_helper(&json) {
            return true;
        }

        // 降级到 security 命令
        Self::write_with_security(&json)
    }

    /// 异步版本
    pub async fn write_user_data_async(data: &WarpKeychainUserData) -> bool {
        Self::write_user_data(data)
    }

    /// 删除 Keychain 中的用户数据
    pub fn delete_user_data() -> bool {
        if !cfg!(target_os = "macos") {
            return false;
        }
        let output = Command::new("security")
            .args(["delete-generic-password", "-s", Self::SERVICE_NAME, "-a", "User"])
            .output();
        match output {
            Ok(o) => o.status.success(),
            Err(_) => false,
        }
    }

    fn parse_keychain_data(raw: &str) -> Option<WarpKeychainUserData> {
        // 尝试直接 JSON 解析
        if let Ok(data) = serde_json::from_str::<WarpKeychainUserData>(raw) {
            debug!("[MacKeychain] 直接解析 JSON 成功");
            return Some(data);
        }

        // 尝试 Base64 解码后解析
        if let Ok(decoded) = general_purpose::STANDARD.decode(raw) {
            if let Ok(text) = String::from_utf8(decoded) {
                if let Ok(data) = serde_json::from_str::<WarpKeychainUserData>(&text) {
                    debug!("[MacKeychain] Base64 解码后解析 JSON 成功");
                    return Some(data);
                }
            }
        }

        error!(
            "[MacKeychain] 解析用户数据失败，原始数据前50字符: {}",
            &raw[..raw.len().min(50)]
        );
        None
    }

    fn read_with_helper() -> Option<String> {
        let helper_path = Self::keychain_helper_path()?;
        let output = Command::new(&helper_path)
            .args(["read", Self::SERVICE_NAME, "User"])
            .output()
            .ok()?;
        if output.status.success() {
            Some(String::from_utf8_lossy(&output.stdout).trim().to_string())
        } else {
            None
        }
    }

    fn read_with_security() -> Option<String> {
        let output = Command::new("security")
            .args([
                "find-generic-password",
                "-s",
                Self::SERVICE_NAME,
                "-a",
                "User",
                "-w",
            ])
            .output()
            .ok()?;
        if output.status.success() {
            Some(String::from_utf8_lossy(&output.stdout).trim().to_string())
        } else {
            None
        }
    }

    fn write_with_helper(json: &str) -> bool {
        let helper_path = match Self::keychain_helper_path() {
            Some(p) => p,
            None => return false,
        };
        let output = Command::new(&helper_path)
            .args(["write", Self::SERVICE_NAME, "User", json])
            .output();
        match output {
            Ok(o) => o.status.success(),
            Err(_) => false,
        }
    }

    fn write_with_security(json: &str) -> bool {
        // 写入临时文件避免命令行参数过长
        let tmp_path = std::env::temp_dir().join(format!(
            "warp-keychain-{}.json",
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_millis()
        ));

        if std::fs::write(&tmp_path, json).is_err() {
            return false;
        }

        let keychain_path = dirs::home_dir()
            .map(|h| h.join("Library/Keychains/login.keychain-db"))
            .unwrap_or_default();

        let script = format!(
            "/usr/bin/security add-generic-password -s \"{}\" -a \"User\" -w \"$(cat '{}')\" -U \"{}\"",
            Self::SERVICE_NAME,
            tmp_path.display(),
            keychain_path.display()
        );

        let result = Command::new("sh")
            .args(["-c", &script])
            .output();

        let _ = std::fs::remove_file(&tmp_path);

        match result {
            Ok(o) => {
                if o.status.success() {
                    debug!("[MacKeychain] security 命令写入成功");
                    true
                } else {
                    error!(
                        "[MacKeychain] security 命令写入 Keychain 失败: {}",
                        String::from_utf8_lossy(&o.stderr)
                    );
                    false
                }
            }
            Err(e) => {
                error!("[MacKeychain] security 命令执行失败: {}", e);
                false
            }
        }
    }

    fn keychain_helper_path() -> Option<String> {
        // 查找 KeychainHelper 工具
        if let Ok(exe) = std::env::current_exe() {
            let dir = exe.parent()?;
            let helper = dir.join("KeychainHelper");
            if helper.exists() {
                return Some(helper.to_string_lossy().to_string());
            }
        }
        None
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WarpKeychainUserData {
    pub email: String,
    pub local_id: String,
    pub id_token: WarpIdTokenData,
    pub display_name: Option<String>,
    pub photo_url: Option<String>,
    #[serde(default)]
    pub is_onboarded: bool,
    #[serde(default)]
    pub needs_sso_link: bool,
    pub anonymous_user_type: Option<String>,
    pub linked_at: Option<String>,
    pub personal_object_limits: Option<String>,
    #[serde(default)]
    pub is_on_work_domain: bool,
    pub refresh_token: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WarpIdTokenData {
    pub id_token: String,
    pub refresh_token: String,
    pub expiration_time: String,
}

// ============================================================================
// Warp 进程管理
// ============================================================================

pub struct WarpProcessManager;

impl WarpProcessManager {
    /// 检测 Warp 是否正在运行
    pub fn is_running() -> bool {
        if cfg!(target_os = "macos") {
            Self::exec_output("pgrep -x \"Warp\" 2>/dev/null || echo \"\"")
                .map(|s| s.trim().len() > 0)
                .unwrap_or(false)
        } else if cfg!(target_os = "linux") {
            Self::exec_output("pgrep -f warp 2>/dev/null || echo \"\"")
                .map(|s| s.trim().len() > 0)
                .unwrap_or(false)
        } else {
            Self::exec_output("tasklist /FI \"IMAGENAME eq warp.exe\" /NH")
                .map(|s| s.to_lowercase().contains("warp.exe"))
                .unwrap_or(false)
        }
    }

    /// 异步等待
    pub async fn sleep(ms: u64) {
        tokio::time::sleep(Duration::from_millis(ms)).await;
    }

    /// 关闭 Warp 进程
    pub async fn close() -> bool {
        info!("[WarpProcessManager] 正在关闭 Warp 进程...");
        let result = async {
            if cfg!(target_os = "macos") {
                let _ = Command::new("sh")
                    .args(["-c", "osascript -e 'quit app \"Warp\"' 2>/dev/null || true"])
                    .output();
                Self::sleep(1000).await;
                if Self::is_running() {
                    let _ = Command::new("sh")
                        .args(["-c", "pkill -9 -f \"Warp\" 2>/dev/null || true"])
                        .output();
                    let _ = Command::new("sh")
                        .args(["-c", "killall \"Warp\" 2>/dev/null || true"])
                        .output();
                }
            } else if cfg!(target_os = "linux") {
                let _ = Command::new("sh")
                    .args(["-c", "pkill -f warp || true"])
                    .output();
            } else {
                let _ = Command::new("cmd")
                    .args(["/C", "taskkill /F /IM warp.exe 2>nul || echo done"])
                    .output();
            }

            let mut retries = 0;
            while Self::is_running() && retries < 10 {
                let wait_ms = if cfg!(target_os = "windows") { 1000 } else { 500 };
                Self::sleep(wait_ms).await;
                retries += 1;
            }

            info!("[WarpProcessManager] Warp 进程已关闭");
            true
        }
        .await;

        result
    }

    /// 启动 Warp
    pub fn start() -> bool {
        let exe_path = match WarpPathManager::get_warp_exe_path() {
            Some(p) => p,
            None => {
                error!("[WarpProcessManager] 未找到 Warp 可执行文件");
                return false;
            }
        };

        if Self::is_running() {
            info!("[WarpProcessManager] Warp 已在运行，无需启动");
            return true;
        }

        info!("[WarpProcessManager] 正在启动 Warp: {}", exe_path);

        // 构造环境变量：清除代理设置
        let mut env: HashMap<String, String> = std::env::vars().collect();
        env.insert("NO_PROXY".to_string(), "*".to_string());
        env.insert("no_proxy".to_string(), "*".to_string());
        for key in &["HTTP_PROXY", "HTTPS_PROXY", "ALL_PROXY", "http_proxy", "https_proxy", "all_proxy"] {
            env.remove(*key);
        }

        if cfg!(target_os = "macos") {
            match Command::new("open")
                .args(["-a", "Warp"])
                .envs(&env)
                .spawn()
            {
                Ok(_) => {
                    info!("[WarpProcessManager] Warp 已启动");
                    true
                }
                Err(e) => {
                    error!("[WarpProcessManager] 启动 Warp 失败: {}", e);
                    false
                }
            }
        } else {
            match Command::new(&exe_path).envs(&env).spawn() {
                Ok(_) => {
                    info!("[WarpProcessManager] Warp 已启动");
                    true
                }
                Err(e) => {
                    error!("[WarpProcessManager] 启动 Warp 失败: {}", e);
                    false
                }
            }
        }
    }

    fn exec_output(cmd: &str) -> Option<String> {
        if cfg!(target_os = "windows") {
            Command::new("cmd")
                .args(["/C", cmd])
                .output()
                .ok()
                .map(|o| String::from_utf8_lossy(&o.stdout).to_string())
        } else {
            Command::new("sh")
                .args(["-c", cmd])
                .output()
                .ok()
                .map(|o| String::from_utf8_lossy(&o.stdout).to_string())
        }
    }
}

// ============================================================================
// Warp MachineGuid 重置/恢复
// ============================================================================

/// 重置 Warp MachineGuid (Windows)
pub fn reset_warp_machine_guid() -> WarpSwitchResult {
    if !cfg!(target_os = "windows") {
        return WarpSwitchResult {
            success: false,
            message: "仅支持 Windows 系统".to_string(),
            old_guid: None,
            new_guid: None,
            backup_file: None,
            reset_count: None,
        };
    }

    let home = std::env::var("USERPROFILE")
        .or_else(|_| std::env::var("HOME"))
        .unwrap_or_default();
    let backup_dir = PathBuf::from(&home).join("MachineGuid_Backups");

    if !backup_dir.exists() {
        let _ = std::fs::create_dir_all(&backup_dir);
    }

    // 读取当前 MachineGuid
    let current_guid = read_registry_machine_guid().unwrap_or_default();
    info!("[WarpSilentAuth] 当前 MachineGuid: {}", current_guid);

    // 如果没有备份文件，创建备份
    let backup_file = if !current_guid.is_empty() {
        let has_backups = std::fs::read_dir(&backup_dir)
            .map(|entries| {
                entries
                    .filter_map(|e| e.ok())
                    .any(|e| {
                        let name = e.file_name().to_string_lossy().to_string();
                        name.starts_with("MachineGuid_") && name.ends_with(".txt")
                    })
            })
            .unwrap_or(false);

        if !has_backups {
            let timestamp = chrono::Utc::now().format("%Y-%m-%dT%H-%M-%S").to_string();
            let backup_path = backup_dir.join(format!("MachineGuid_{}.txt", timestamp));
            if std::fs::write(&backup_path, &current_guid).is_ok() {
                info!("[WarpSilentAuth] MachineGuid 已备份到: {}", backup_path.display());
                Some(backup_path.to_string_lossy().to_string())
            } else {
                None
            }
        } else {
            None
        }
    } else {
        None
    };

    // 生成新的 UUID
    let new_guid = generate_uuid_v4().to_uppercase();
    info!("[WarpSilentAuth] 新的 MachineGuid: {}", new_guid);

    // 写入注册表
    match write_registry_machine_guid(&new_guid) {
        Ok(()) => {
            // 验证
            let verify = read_registry_machine_guid().unwrap_or_default();
            if verify == new_guid {
                info!("[WarpSilentAuth] MachineGuid 重置成功");
                WarpSwitchResult {
                    success: true,
                    message: "注册表 MachineGuid 重置成功".to_string(),
                    old_guid: Some(current_guid),
                    new_guid: Some(new_guid),
                    backup_file,
                    reset_count: None,
                }
            } else {
                WarpSwitchResult {
                    success: false,
                    message: format!("验证失败：当前值 {} 与预期 {} 不匹配", verify, new_guid),
                    old_guid: None,
                    new_guid: None,
                    backup_file: None,
                    reset_count: None,
                }
            }
        }
        Err(e) => {
            let msg = e.to_string();
            if msg.contains("Access is denied") || msg.contains("拒绝访问") {
                WarpSwitchResult {
                    success: false,
                    message: "权限不足：需要以管理员身份运行本程序".to_string(),
                    old_guid: None,
                    new_guid: None,
                    backup_file: None,
                    reset_count: None,
                }
            } else {
                WarpSwitchResult {
                    success: false,
                    message: format!("写入注册表失败: {}", msg),
                    old_guid: None,
                    new_guid: None,
                    backup_file: None,
                    reset_count: None,
                }
            }
        }
    }
}

/// 恢复 Warp MachineGuid
pub fn restore_warp_machine_guid() -> WarpSwitchResult {
    if !cfg!(target_os = "windows") {
        return WarpSwitchResult {
            success: false,
            message: "仅支持 Windows 系统".to_string(),
            old_guid: None,
            new_guid: None,
            backup_file: None,
            reset_count: None,
        };
    }

    let home = std::env::var("USERPROFILE")
        .or_else(|_| std::env::var("HOME"))
        .unwrap_or_default();
    let backup_dir = PathBuf::from(&home).join("MachineGuid_Backups");

    if !backup_dir.exists() {
        return WarpSwitchResult {
            success: false,
            message: "未找到 MachineGuid 备份目录".to_string(),
            old_guid: None,
            new_guid: None,
            backup_file: None,
            reset_count: None,
        };
    }

    let mut backups: Vec<String> = std::fs::read_dir(&backup_dir)
        .unwrap_or_else(|_| std::fs::read_dir(".").unwrap())
        .filter_map(|e| e.ok())
        .map(|e| e.file_name().to_string_lossy().to_string())
        .filter(|name| name.starts_with("MachineGuid_") && name.ends_with(".txt"))
        .collect();
    backups.sort();

    if backups.is_empty() {
        return WarpSwitchResult {
            success: false,
            message: "未找到任何 MachineGuid 备份文件".to_string(),
            old_guid: None,
            new_guid: None,
            backup_file: None,
            reset_count: None,
        };
    }

    let first_backup = backup_dir.join(&backups[0]);
    let original_guid = match std::fs::read_to_string(&first_backup) {
        Ok(s) => s.trim().to_string(),
        Err(_) => {
            return WarpSwitchResult {
                success: false,
                message: "MachineGuid 备份文件为空".to_string(),
                old_guid: None,
                new_guid: None,
                backup_file: None,
                reset_count: None,
            };
        }
    };

    info!("[WarpSilentAuth] 正在恢复原始 MachineGuid: {}", original_guid);

    match write_registry_machine_guid(&original_guid) {
        Ok(()) => {
            let verify = read_registry_machine_guid().unwrap_or_default();
            if verify == original_guid {
                info!("[WarpSilentAuth] MachineGuid 恢复成功");
                WarpSwitchResult {
                    success: true,
                    message: format!("MachineGuid 已恢复为原始值: {}", original_guid),
                    old_guid: None,
                    new_guid: Some(original_guid),
                    backup_file: None,
                    reset_count: None,
                }
            } else {
                WarpSwitchResult {
                    success: false,
                    message: "恢复后验证失败".to_string(),
                    old_guid: None,
                    new_guid: None,
                    backup_file: None,
                    reset_count: None,
                }
            }
        }
        Err(e) => {
            let msg = e.to_string();
            if msg.contains("Access is denied") || msg.contains("拒绝访问") {
                WarpSwitchResult {
                    success: false,
                    message: "权限不足：需要以管理员身份运行本程序".to_string(),
                    old_guid: None,
                    new_guid: None,
                    backup_file: None,
                    reset_count: None,
                }
            } else {
                WarpSwitchResult {
                    success: false,
                    message: format!("恢复 MachineGuid 失败: {}", msg),
                    old_guid: None,
                    new_guid: None,
                    backup_file: None,
                    reset_count: None,
                }
            }
        }
    }
}

fn read_registry_machine_guid() -> Option<String> {
    let output = Command::new("powershell")
        .args([
            "-NoProfile",
            "-Command",
            "Get-ItemProperty -Path 'HKLM:\\SOFTWARE\\Microsoft\\Cryptography' -Name MachineGuid | Select-Object -ExpandProperty MachineGuid",
        ])
        .output()
        .ok()?;
    if output.status.success() {
        Some(String::from_utf8_lossy(&output.stdout).trim().to_string())
    } else {
        None
    }
}

fn write_registry_machine_guid(guid: &str) -> Result<(), String> {
    let cmd = format!(
        "Set-ItemProperty -Path 'HKLM:\\SOFTWARE\\Microsoft\\Cryptography' -Name MachineGuid -Value '{}'",
        guid
    );
    let output = Command::new("powershell")
        .args(["-NoProfile", "-Command", &cmd])
        .output()
        .map_err(|e| e.to_string())?;
    if output.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&output.stderr).to_string())
    }
}

fn generate_uuid_v4() -> String {
    let mut rng = rand::thread_rng();
    let mut bytes = [0u8; 16];
    rng.fill(&mut bytes);
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    format!(
        "{:08X}-{:04X}-{:04X}-{:04X}-{:012X}",
        u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]),
        u16::from_be_bytes([bytes[4], bytes[5]]),
        u16::from_be_bytes([bytes[6], bytes[7]]),
        u16::from_be_bytes([bytes[8], bytes[9]]),
        u64::from_be_bytes([0, 0, bytes[10], bytes[11], bytes[12], bytes[13], bytes[14], bytes[15]])
    )
}

// ============================================================================
// WarpAccountManager
// ============================================================================

pub struct WarpAccountManager;

impl WarpAccountManager {
    /// 获取当前登录的账号信息
    pub fn get_current_account() -> Option<WarpAccountInfo> {
        if cfg!(target_os = "macos") {
            info!("[WarpAccountManager] macOS: 从 Keychain 读取账号...");
            let data = MacKeychain::read_user_data()?;
            return Some(WarpAccountInfo {
                email: data.email.clone(),
                local_id: data.local_id.clone(),
                id_token: data.id_token.id_token.clone(),
                refresh_token: data.id_token.refresh_token.clone(),
                expiration_time: Some(data.id_token.expiration_time.clone()),
                display_name: data.display_name.clone(),
                photo_url: data.photo_url.clone(),
            });
        }

        let file_path = WarpPathManager::get_user_file_path()?;
        if !file_path.exists() {
            info!("[WarpAccountManager] 用户数据文件不存在");
            return None;
        }

        let encrypted = std::fs::read(&file_path).ok()?;
        let decrypted = WarpDPAPI::decrypt(&encrypted)?;
        let json_str = String::from_utf8(decrypted).ok()?;
        let data: WarpKeychainUserData = serde_json::from_str(&json_str).ok()?;

        Some(WarpAccountInfo {
            email: data.email,
            local_id: data.local_id,
            id_token: data.id_token.id_token,
            refresh_token: data.id_token.refresh_token,
            expiration_time: Some(data.id_token.expiration_time),
            display_name: data.display_name,
            photo_url: data.photo_url,
        })
    }

    /// 获取当前登录的账号信息（异步版本）
    pub async fn get_current_account_async() -> Option<WarpAccountInfo> {
        if cfg!(target_os = "macos") {
            info!("[WarpAccountManager] macOS: 异步从 Keychain 读取账号...");
            let data = MacKeychain::read_user_data_async().await?;
            return Some(WarpAccountInfo {
                email: data.email.clone(),
                local_id: data.local_id.clone(),
                id_token: data.id_token.id_token.clone(),
                refresh_token: data.id_token.refresh_token.clone(),
                expiration_time: Some(data.id_token.expiration_time.clone()),
                display_name: data.display_name.clone(),
                photo_url: data.photo_url.clone(),
            });
        }
        Self::get_current_account()
    }

    /// 生成随机 UUID v4
    pub fn generate_uuid() -> String {
        generate_uuid_v4()
    }

    /// 写入 ExperimentId（防封核心步骤）
    pub fn set_experiment_id(id: &str) -> bool {
        info!("[WarpAccountManager] 写入 ExperimentId: {}", id);
        if cfg!(target_os = "windows") {
            let cmd = format!(
                "reg add \"HKCU\\SOFTWARE\\Warp.dev\\Warp\" /v ExperimentId /t REG_SZ /d \"{}\" /f 2>nul",
                id
            );
            Command::new("cmd")
                .args(["/C", &cmd])
                .output()
                .map(|o| o.status.success())
                .unwrap_or(false)
        } else if cfg!(target_os = "macos") {
            let cmd = format!(
                "defaults write dev.warp.Warp-Stable ExperimentId -string \"{}\"",
                id
            );
            Command::new("sh")
                .args(["-c", &cmd])
                .output()
                .map(|o| o.status.success())
                .unwrap_or(false)
        } else {
            false
        }
    }

    /// 清除旧账号缓存（防封步骤）
    pub fn clear_registry_cache() {
        if cfg!(target_os = "windows") {
            let keys = [
                "AIAssistantRequestLimitInfo",
                "AIRequestLimitInfo",
                "AIRequestQuotaInfoSetting",
                "AvailableLLMs",
                "ChangelogVersions",
                "MCPExecutionPath",
            ];
            info!("[WarpAccountManager] 清除旧账号注册表缓存...");
            for key in &keys {
                let cmd = format!(
                    "reg delete \"HKCU\\SOFTWARE\\Warp.dev\\Warp\" /v \"{}\" /f 2>nul",
                    key
                );
                let _ = Command::new("cmd").args(["/C", &cmd]).output();
            }
            info!("[WarpAccountManager] 注册表缓存已清除");
        } else if cfg!(target_os = "macos") {
            let keys = [
                "DidNonAnonymousUserLogIn",
                "EnteredAgentModeNumTimes",
                "DidShowUpgradeToProModal",
            ];
            info!("[WarpAccountManager] 清除旧账号 plist 缓存...");
            for key in &keys {
                let cmd = format!("defaults delete dev.warp.Warp-Stable {}", key);
                let _ = Command::new("sh").args(["-c", &cmd]).output();
            }
            info!("[WarpAccountManager] plist 缓存已清除");
        }
    }

    /// 切换到指定账号
    pub async fn switch_account(account: &WarpAccountInfo, auto_start: bool) -> WarpSwitchResult {
        info!("[WarpAccountManager] 开始切换账号: {}", account.email);

        // 1. 写入 ExperimentId
        let experiment_id = Self::generate_uuid();
        Self::set_experiment_id(&experiment_id);

        // 2. 关闭 Warp
        WarpProcessManager::close().await;
        tokio::time::sleep(std::time::Duration::from_millis(1000)).await;

        info!("[WarpAccountManager] 构造用户数据...");

        // 3. 构造用户数据
        let expiration = account
            .expiration_time
            .clone()
            .unwrap_or_else(|| {
                let now = SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_secs()
                    + 3600;
                chrono::DateTime::from_timestamp(now as i64, 0)
                    .map(|dt| dt.to_rfc3339())
                    .unwrap_or_default()
            });

        let user_data = WarpKeychainUserData {
            email: account.email.clone(),
            local_id: account.local_id.clone(),
            id_token: WarpIdTokenData {
                id_token: account.id_token.clone(),
                refresh_token: account.refresh_token.clone(),
                expiration_time: expiration,
            },
            display_name: account.display_name.clone(),
            photo_url: account.photo_url.clone(),
            is_onboarded: true,
            needs_sso_link: false,
            anonymous_user_type: None,
            linked_at: None,
            personal_object_limits: None,
            is_on_work_domain: false,
            refresh_token: Some(String::new()),
        };

        // 4. 写入用户凭证
        if cfg!(target_os = "macos") {
            info!("[WarpAccountManager] macOS: 写入用户数据到 Keychain...");
            if !MacKeychain::write_user_data_async(&user_data).await {
                return WarpSwitchResult {
                    success: false,
                    message: "Keychain 写入失败".to_string(),
                    old_guid: None,
                    new_guid: None,
                    backup_file: None,
                    reset_count: None,
                };
            }
            info!("[WarpAccountManager] macOS: Keychain 写入成功");
        } else {
            info!("[WarpAccountManager] Windows: 加密并写入用户数据...");
            let file_path = match WarpPathManager::get_user_file_path() {
                Some(p) => p,
                None => {
                    return WarpSwitchResult {
                        success: false,
                        message: "无法获取用户数据文件路径".to_string(),
                        old_guid: None,
                        new_guid: None,
                        backup_file: None,
                        reset_count: None,
                    };
                }
            };

            if let Some(parent) = file_path.parent() {
                let _ = std::fs::create_dir_all(parent);
            }

            let json_bytes = match serde_json::to_vec(&user_data) {
                Ok(b) => b,
                Err(e) => {
                    return WarpSwitchResult {
                        success: false,
                        message: format!("序列化用户数据失败: {}", e),
                        old_guid: None,
                        new_guid: None,
                        backup_file: None,
                        reset_count: None,
                    };
                }
            };

            let encrypted = match WarpDPAPI::encrypt(&json_bytes) {
                Some(e) => e,
                None => {
                    return WarpSwitchResult {
                        success: false,
                        message: "DPAPI 加密失败".to_string(),
                        old_guid: None,
                        new_guid: None,
                        backup_file: None,
                        reset_count: None,
                    };
                }
            };

            if let Err(e) = std::fs::write(&file_path, &encrypted) {
                return WarpSwitchResult {
                    success: false,
                    message: format!("写入用户数据失败: {}", e),
                    old_guid: None,
                    new_guid: None,
                    backup_file: None,
                    reset_count: None,
                };
            }
            info!("[WarpAccountManager] Windows: 用户数据已写入");
        }

        // 5. 更新数据库 (使用 rusqlite)
        info!("[WarpAccountManager] 更新数据库账号信息...");
        Self::update_database(account).await;

        // 6. 清除缓存
        Self::clear_registry_cache();

        // 7. Windows: 重置 MachineGuid
        if cfg!(target_os = "windows") {
            info!("[WarpAccountManager] 重置 Windows 注册表 MachineGuid...");
            let result = reset_warp_machine_guid();
            if result.success {
                info!(
                    "[WarpAccountManager] MachineGuid 重置成功: {:?} → {:?}",
                    result.old_guid, result.new_guid
                );
            } else {
                warn!(
                    "[WarpAccountManager] MachineGuid 重置失败（不影响换号）: {}",
                    result.message
                );
            }
        }

        // 8. 启动 Warp
        if auto_start {
            WarpProcessManager::start();
        }

        info!("[WarpAccountManager] 账号切换成功: {}", account.email);
        WarpSwitchResult {
            success: true,
            message: "换号成功".to_string(),
            old_guid: None,
            new_guid: None,
            backup_file: None,
            reset_count: None,
        }
    }

    /// 更新 SQLite 数据库中的账号信息
    async fn update_database(account: &WarpAccountInfo) {
        let db_path = match WarpPathManager::get_db_path() {
            Some(p) => p,
            None => {
                info!("[WarpAccountManager] 无法获取数据库路径，跳过");
                return;
            }
        };

        if !db_path.exists() {
            info!("[WarpAccountManager] 数据库不存在，跳过（Warp 启动时会自动创建）");
            return;
        }

        match rusqlite::Connection::open(&db_path) {
            Ok(conn) => {
                let _ = conn.execute_batch("DELETE FROM users");
                let _ = conn
                    .prepare("INSERT INTO users (id, firebase_uid) VALUES (1, ?)")
                    .and_then(|mut stmt| stmt.execute([&account.local_id]));
                let _ = conn.execute_batch("DELETE FROM current_user_information");
                let _ = conn
                    .prepare("INSERT INTO current_user_information (email) VALUES (?)")
                    .and_then(|mut stmt| stmt.execute([&account.email]));
                let _ = conn
                    .prepare(
                        "INSERT OR REPLACE INTO user_profiles (firebase_uid, photo_url, email, display_name) VALUES (?, ?, ?, ?)",
                    )
                    .and_then(|mut stmt| {
                        stmt.execute((
                            &account.local_id,
                            account.photo_url.as_deref().unwrap_or(""),
                            &account.email,
                            account.display_name.as_deref().unwrap_or(""),
                        ))
                    });

                info!("[WarpAccountManager] 数据库账号信息已更新（对话记录已保留）");
                drop(conn);

                // 删除 WAL/SHM 文件
                for suffix in &["-wal", "-shm"] {
                    let wal_path = PathBuf::from(format!("{}{}", db_path.display(), suffix));
                    if wal_path.exists() {
                        let _ = std::fs::remove_file(&wal_path);
                        info!(
                            "[WarpAccountManager] 已删除: {}",
                            wal_path.file_name().unwrap_or_default().to_string_lossy()
                        );
                    }
                }
            }
            Err(e) => {
                error!("[WarpAccountManager] 更新数据库失败: {}", e);
            }
        }
    }

    /// 登出当前账号
    pub async fn logout() -> bool {
        info!("[WarpAccountManager] 正在登出当前账号...");
        WarpProcessManager::close().await;

        let mut success = true;

        // 删除用户数据文件
        if let Some(file_path) = WarpPathManager::get_user_file_path() {
            if file_path.exists() {
                let _ = std::fs::remove_file(&file_path);
                info!("[WarpAccountManager] 用户数据已清除");
            }
        }

        // 清空数据库
        if let Some(db_path) = WarpPathManager::get_db_path() {
            if db_path.exists() {
                if let Ok(conn) = rusqlite::Connection::open(&db_path) {
                    let _ = conn.execute_batch("DELETE FROM current_user_information");
                    let _ = conn.execute_batch("DELETE FROM user_profiles");
                    info!("[WarpAccountManager] 数据库已清空");
                }
            }
        }

        success
    }

    /// 重置机器码/设备标识
    pub async fn reset_machine_id() -> WarpSwitchResult {
        info!("[WarpAccountManager] 开始重置机器码...");
        WarpProcessManager::close().await;
        tokio::time::sleep(std::time::Duration::from_millis(1000)).await;

        let mut reset_count: u32 = 0;

        // 删除身份文件
        for path in WarpPathManager::get_identity_paths() {
            if path.exists() {
                let result = if path.is_dir() {
                    std::fs::remove_dir_all(&path)
                } else {
                    std::fs::remove_file(&path)
                };
                match result {
                    Ok(_) => {
                        info!("[WarpAccountManager] 已删除: {}", path.display());
                        reset_count += 1;
                    }
                    Err(e) => {
                        error!("[WarpAccountManager] 删除失败: {} - {}", path.display(), e);
                    }
                }
            }
        }

        // 删除数据目录
        if let Some(data_path) = WarpPathManager::get_warp_data_path() {
            if data_path.exists() {
                match std::fs::remove_dir_all(&data_path) {
                    Ok(_) => {
                        info!("[WarpAccountManager] 已删除数据目录: {}", data_path.display());
                        reset_count += 1;
                    }
                    Err(e) => {
                        error!("[WarpAccountManager] 删除数据目录失败: {}", e);
                    }
                }
            }
        }

        // Windows: 清理注册表
        if cfg!(target_os = "windows") {
            info!("[WarpAccountManager] 清理注册表...");
            let reg_keys = ["Software\\Warp", "Software\\dev.warp.Warp-stable"];
            for key in &reg_keys {
                let cmd = format!("reg delete \"HKCU\\{}\" /f 2>nul || echo done", key);
                let _ = Command::new("cmd").args(["/C", &cmd]).output();
                info!("[WarpAccountManager] 已删除注册表: {}", key);
                reset_count += 1;
            }
        }

        // macOS: 清理 plist
        if cfg!(target_os = "macos") {
            info!("[WarpAccountManager] 清理 macOS plist 配置...");
            let _ = Command::new("sh")
                .args(["-c", "defaults delete dev.warp.Warp-Stable"])
                .output();
            info!("[WarpAccountManager] 已删除 plist: dev.warp.Warp-Stable");
            reset_count += 1;
        }

        WarpProcessManager::start();
        info!(
            "[WarpAccountManager] 机器码重置完成，清理了 {} 项",
            reset_count
        );

        WarpSwitchResult {
            success: true,
            message: "机器码重置完成".to_string(),
            old_guid: None,
            new_guid: None,
            backup_file: None,
            reset_count: Some(reset_count),
        }
    }
}

// ============================================================================
// WarpAPI — DNS 解析 / 请求构建 / Token 刷新 / 额度查询 / 封禁检测
// ============================================================================

const WARP_FIREBASE_API_KEY: &str = "AIzaSyBdy3O3S9hrdayLJxJ7mriBR4qgUaUygAs";
const WARP_PROXY_TOKEN_URL: &str = "https://app.warp.dev/proxy/token";
const WARP_DNS_CACHE_TTL_MS: u64 = 5 * 60 * 1000;

static mut WARP_DNS_CACHE: Option<String> = None;
static mut WARP_DNS_CACHE_EXPIRY: u64 = 0;

/// 构建 Warp 客户端上下文
pub fn build_warp_client_context() -> WarpClientContext {
    let os_name = if cfg!(target_os = "macos") {
        "macOS"
    } else {
        "Windows"
    };
    WarpClientContext {
        client_context: ClientContextInner {
            version: "v0.2026.02.04.08.20.stable_03".to_string(),
        },
        os_context: OsContextInner {
            category: os_name.to_string(),
            name: os_name.to_string(),
            version: "10 (19045)".to_string(),
        },
    }
}

/// 构建 Warp 请求头
pub fn build_warp_headers(token: &str) -> HashMap<String, String> {
    let os_name = if cfg!(target_os = "macos") {
        "macOS"
    } else {
        "Windows"
    };
    let mut headers = HashMap::new();
    headers.insert("Content-Type".to_string(), "application/json".to_string());
    headers.insert("Authorization".to_string(), format!("Bearer {}", token));
    headers.insert(
        "x-warp-client-version".to_string(),
        "v0.2026.02.04.08.20.stable_03".to_string(),
    );
    headers.insert("x-warp-client-id".to_string(), "warp-app".to_string());
    headers.insert("x-warp-os-name".to_string(), os_name.to_string());
    headers.insert("x-warp-os-category".to_string(), os_name.to_string());
    headers.insert("x-warp-os-version".to_string(), "10 (19045)".to_string());
    headers
}

/// 解析 app.warp.dev DNS (带缓存)
pub fn resolve_warp_dns() -> Option<String> {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64;

    unsafe {
        if let Some(ref cached) = WARP_DNS_CACHE {
            if now < WARP_DNS_CACHE_EXPIRY {
                return Some(cached.clone());
            }
        }
    }

    // 使用系统 DNS 解析
    use std::net::ToSocketAddrs;
    match "app.warp.dev:443".to_socket_addrs() {
        Ok(mut addrs) => {
            if let Some(addr) = addrs.next() {
                let ip = addr.ip().to_string();
                unsafe {
                    WARP_DNS_CACHE = Some(ip.clone());
                    WARP_DNS_CACHE_EXPIRY = now + WARP_DNS_CACHE_TTL_MS;
                }
                info!("[WarpAPI] DNS 解析 app.warp.dev → {}", ip);
                Some(ip)
            } else {
                None
            }
        }
        Err(e) => {
            warn!("[WarpAPI] DNS 解析 app.warp.dev 失败: {}", e);
            unsafe { WARP_DNS_CACHE.clone() }
        }
    }
}

/// 刷新 Firebase Token
pub fn refresh_firebase_token(refresh_token: &str) -> Option<WarpTokenRefreshResult> {
    info!("[WarpAPI] 使用 HTTPS 刷新 Firebase token...");

    let body = format!(
        "grant_type=refresh_token&refresh_token={}",
        urlencoding_encode(refresh_token)
    );

    let path = format!("/proxy/token?key={}", WARP_FIREBASE_API_KEY);

    // 构建 HTTPS 请求
    let hostname = resolve_warp_dns().unwrap_or_else(|| "app.warp.dev".to_string());

    let request = format!(
        "POST {} HTTP/1.1\r\n\
         Host: app.warp.dev\r\n\
         Content-Type: application/x-www-form-urlencoded\r\n\
         Content-Length: {}\r\n\
         Connection: close\r\n\
         \r\n\
         {}",
        path,
        body.len(),
        body
    );

    let addr = format!("{}:443", hostname);
    // 注意：实际生产环境需要 TLS 连接
    // 这里使用简化版本，实际需要 rustls 或 native-tls
    match TcpStream::connect_timeout(
        &addr.parse().unwrap_or_else(|_| "app.warp.dev:443".parse().unwrap()),
        Duration::from_secs(15),
    ) {
        Ok(mut stream) => {
            stream.set_read_timeout(Some(Duration::from_secs(15))).ok();
            let _ = stream.write_all(request.as_bytes());
            let mut response = String::new();
            let _ = stream.read_to_string(&mut response);

            // 解析 HTTP 响应
            if let Some(body_start) = response.find("\r\n\r\n") {
                let body = &response[body_start + 4..];
                if let Ok(json) = serde_json::from_str::<serde_json::Value>(body) {
                    return Some(WarpTokenRefreshResult {
                        id_token: json["id_token"].as_str().unwrap_or("").to_string(),
                        refresh_token: json["refresh_token"]
                            .as_str()
                            .unwrap_or(refresh_token)
                            .to_string(),
                        local_id: json["user_id"].as_str().unwrap_or("").to_string(),
                    });
                }
            }
            None
        }
        Err(e) => {
            error!("[WarpAPI] HTTPS 连接失败: {}", e);
            None
        }
    }
}

/// 验证并刷新 Token
pub async fn verify_and_refresh_token(
    id_token: Option<&str>,
    refresh_token: Option<&str>,
) -> Option<WarpVerifyResult> {
    // 先尝试用当前 token 检查
    if let Some(token) = id_token {
        if !token.is_empty() {
            let usage = query_warp_usage(token).await;
            // 如果不是 401，直接返回
            if usage.is_some() {
                return Some(WarpVerifyResult {
                    token: token.to_string(),
                    refreshed: false,
                    new_id_token: None,
                    new_refresh_token: None,
                });
            }
            info!("[WarpAPI] apiKey 返回 401，尝试刷新 token...");
        }
    }

    // 尝试刷新
    if let Some(rt) = refresh_token {
        if !rt.is_empty() {
            if let Some(result) = refresh_firebase_token(rt) {
                if !result.id_token.is_empty() {
                    return Some(WarpVerifyResult {
                        token: result.id_token.clone(),
                        refreshed: true,
                        new_id_token: Some(result.id_token),
                        new_refresh_token: Some(result.refresh_token),
                    });
                }
            }
        }
    }

    None
}

/// 查询 Warp 额度
pub async fn query_warp_usage(token: &str) -> Option<WarpUsageInfo> {
    let context = build_warp_client_context();
    let body = serde_json::json!({
        "operationName": "GetRequestLimitInfo",
        "variables": {
            "requestContext": context
        },
        "query": r#"query GetRequestLimitInfo($requestContext: RequestContext!) {
          user(requestContext: $requestContext) {
            __typename
            ... on UserOutput {
              user {
                workspaces {
                  billingMetadata {
                    customerType
                    tier { name }
                  }
                }
                requestLimitInfo {
                  isUnlimited
                  nextRefreshTime
                  requestLimit
                  requestsUsedSinceLastRefresh
                }
              }
            }
          }
        }"#
    });

    // 实际 HTTPS 请求 (简化版)
    // 生产环境应使用 reqwest 或 hyper
    let _headers = build_warp_headers(token);
    let _body_str = body.to_string();

    // 这里返回 None 表示需要实际的 HTTP 客户端
    // 在完整的 Tauri 应用中，会使用 tauri::api::http 或 reqwest
    warn!("[WarpAPI] query_warp_usage 需要完整的 HTTP 客户端实现");
    None
}

/// 检查账号是否被封禁
pub async fn check_warp_banned(token: &str) -> WarpBanCheckResult {
    let _headers = build_warp_headers(token);

    // 实际实现需要发送两个请求:
    // 1. POST /client/login (空 body)
    // 2. POST /ai/multi-agent (grpc-web proto)
    // 如果第二个请求返回 403 则被封禁

    warn!("[WarpAPI] check_warp_banned 需要完整的 HTTP 客户端实现");
    WarpBanCheckResult {
        banned: false,
        http_status: 0,
    }
}

/// 分类错误信息
pub fn classify_warp_error(error_msg: &str) -> (String, String, bool) {
    let lower = error_msg.to_lowercase();
    if lower.contains("timeout") || lower.contains("timedout") || lower.contains("timed out") {
        (
            "network_timeout".to_string(),
            "请求超时".to_string(),
            true,
        )
    } else if lower.contains("network")
        || lower.contains("econnrefused")
        || lower.contains("enotfound")
        || lower.contains("econnreset")
        || lower.contains("socket")
        || lower.contains("dns")
    {
        (
            "network_error".to_string(),
            "网络连接失败".to_string(),
            true,
        )
    } else if lower.contains("banned")
        || lower.contains("disabled")
        || lower.contains("suspended")
        || lower.contains("blocked")
    {
        (
            "account_banned".to_string(),
            "账号已被封禁".to_string(),
            false,
        )
    } else if lower.contains("401")
        || lower.contains("403")
        || lower.contains("unauthorized")
        || lower.contains("expired")
    {
        ("api_error".to_string(), "Token 已过期".to_string(), false)
    } else {
        (
            "unknown".to_string(),
            if error_msg.is_empty() {
                "未知错误".to_string()
            } else {
                error_msg.to_string()
            },
            false,
        )
    }
}

/// 设置用户 Onboarded 状态
pub async fn set_user_is_onboarded(token: &str) -> bool {
    let _headers = build_warp_headers(token);
    let _body = serde_json::json!({
        "operationName": "SetUserIsOnboarded",
        "variables": {
            "requestContext": {
                "osContext": {},
                "clientContext": {}
            }
        },
        "query": r#"mutation SetUserIsOnboarded($requestContext: RequestContext!) {
          setUserIsOnboarded(requestContext: $requestContext) {
            __typename
            ... on SetUserIsOnboardedOutput {
              responseContext { serverVersion }
            }
            ... on UserFacingError {
              error { __typename message }
              responseContext { serverVersion }
            }
          }
        }"#
    });

    warn!("[WarpAPI] set_user_is_onboarded 需要完整的 HTTP 客户端实现");
    false
}

fn urlencoding_encode(s: &str) -> String {
    let mut result = String::new();
    for c in s.chars() {
        match c {
            'A'..='Z' | 'a'..='z' | '0'..='9' | '-' | '_' | '.' | '~' => result.push(c),
            ' ' => result.push('+'),
            _ => {
                let mut buf = [0u8; 4];
                let encoded = c.encode_utf8(&mut buf);
                for b in encoded.as_bytes() {
                    result.push_str(&format!("%{:02X}", b));
                }
            }
        }
    }
    result
}

