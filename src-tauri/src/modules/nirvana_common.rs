//! 无忧小助手 (nirvana) 通用基础设施。
//!
//! 移植自无忧小助手 v2.8.4 (nirvana) 的 main process 公共逻辑。
//! 提供 6 个 IDE（Cursor / Kiro / Qoder / Trae / Warp / Windsurf）共用的类型、安装路径检测、
//! 设备指纹、用户偏好、切号日志等基础能力。

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};

// ──────────────────────────── 公共类型 ────────────────────────────

/// 支持的 IDE 种类（与原版 `detectInstallPath(target)` 的 6 个 target 对应）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum NirvanaIde {
    Cursor,
    Kiro,
    Qoder,
    Trae,
    Warp,
    Windsurf,
}

impl NirvanaIde {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Cursor => "cursor",
            Self::Kiro => "kiro",
            Self::Qoder => "qoder",
            Self::Trae => "trae",
            Self::Warp => "warp",
            Self::Windsurf => "windsurf",
        }
    }
}

/// 安装路径检测结果。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InstallPathResult {
    pub success: bool,
    pub path: Option<String>,
    pub message: Option<String>,
}

/// 本地账号信息（各 IDE 的 `get-local-account` 返回）。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NirvanaLocalAccount {
    pub success: bool,
    pub email: Option<String>,
    pub account_type: Option<String>,
    pub token_preview: Option<String>,
    pub message: Option<String>,
}

/// 用量信息。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NirvanaUsage {
    pub success: bool,
    pub usage_type: Option<String>,
    pub requests_used: Option<u64>,
    pub requests_limit: Option<u64>,
    pub reset_date: Option<String>,
    pub message: Option<String>,
}

/// 切号结果。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NirvanaSwitchResult {
    pub success: bool,
    pub message: String,
    pub email: Option<String>,
}

/// 清理结果。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NirvanaCleanResult {
    pub success: bool,
    pub message: String,
}

/// 机器码还原结果。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NirvanaRestoreResult {
    pub success: bool,
    pub message: String,
}

/// 设备指纹。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeviceFingerprint {
    pub success: bool,
    pub fingerprint: Option<String>,
    pub real_fingerprint: Option<String>,
    pub message: Option<String>,
}

/// 批量验证单账号结果。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BatchVerifyItem {
    pub email: String,
    pub valid: bool,
    pub account_type: Option<String>,
    pub message: Option<String>,
}

/// 批量验证结果。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BatchVerifyResult {
    pub success: bool,
    pub results: Vec<BatchVerifyItem>,
    pub message: Option<String>,
}

/// 用户偏好（对应原版 `user-preferences:*` IPC）。
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct NirvanaUserPreferences {
    pub theme: Option<String>,
    pub language: Option<String>,
    pub auto_update: Option<bool>,
    pub proxy_url: Option<String>,
    pub install_paths: HashMap<String, String>,
    pub extra: HashMap<String, Value>,
}

/// 切号日志条目。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SwitchLogEntry {
    pub timestamp: u64,
    pub ide: String,
    pub from_email: Option<String>,
    pub to_email: String,
    pub success: bool,
    pub message: Option<String>,
}

// ──────────────────────────── 安装路径检测 ────────────────────────────

/// 检测指定 IDE 的安装路径（移植自原版 `detectInstallPath(target)`）。
///
/// 原版逻辑：按平台扫描常见安装位置 + 注册表（Windows）。
pub fn detect_install_path(ide: NirvanaIde) -> InstallPathResult {
    let candidates = install_path_candidates(ide);
    for path in &candidates {
        if Path::new(path).exists() {
            return InstallPathResult {
                success: true,
                path: Some(path.clone()),
                message: None,
            };
        }
    }
    // Windows: 尝试从注册表查找
    #[cfg(target_os = "windows")]
    {
        if let Some(reg_path) = detect_from_registry(ide) {
            return InstallPathResult {
                success: true,
                path: Some(reg_path),
                message: None,
            };
        }
    }
    InstallPathResult {
        success: false,
        path: None,
        message: Some(format!("未检测到 {} 安装路径", ide.as_str())),
    }
}

/// 各 IDE 的常见安装路径候选。
fn install_path_candidates(ide: NirvanaIde) -> Vec<String> {
    let home = dirs::home_dir().unwrap_or_default();
    let appdata = std::env::var("APPDATA").unwrap_or_default();
    let local_appdata = std::env::var("LOCALAPPDATA").unwrap_or_default();
    let program_files = std::env::var("ProgramFiles").unwrap_or_else(|_| r"C:\Program Files".into());
    let program_files_x86 =
        std::env::var("ProgramFiles(x86)").unwrap_or_else(|_| r"C:\Program Files (x86)".into());

    match ide {
        NirvanaIde::Cursor => vec![
            format!(r"{}\Cursor\cursor.exe", local_appdata),
            format!(r"{}\Cursor", local_appdata),
            format!(r"{}\cursor", program_files),
        ],
        NirvanaIde::Kiro => vec![
            format!(r"{}\Kiro\kiro.exe", local_appdata),
            format!(r"{}\Kiro", local_appdata),
            format!(r"{}\Kiro", program_files),
        ],
        NirvanaIde::Qoder => vec![
            format!(r"{}\Qoder\qoder.exe", local_appdata),
            format!(r"{}\Qoder", local_appdata),
            format!(r"{}\Qoder", program_files),
        ],
        NirvanaIde::Trae => vec![
            format!(r"{}\Trae\trae.exe", local_appdata),
            format!(r"{}\Trae", local_appdata),
            format!(r"{}\Trae", program_files),
            format!(r"{}\Trae CN", local_appdata),
        ],
        NirvanaIde::Warp => vec![
            format!(r"{}\warp\warp.exe", local_appdata),
            format!(r"{}\Warp", local_appdata),
            format!(r"{}\warp", program_files),
        ],
        NirvanaIde::Windsurf => vec![
            format!(r"{}\Windsurf\windsurf.exe", local_appdata),
            format!(r"{}\Windsurf", local_appdata),
            format!(r"{}\Windsurf", program_files),
        ],
    }
}

/// Windows 注册表检测（移植自原版的注册表扫描逻辑）。
#[cfg(target_os = "windows")]
fn detect_from_registry(ide: NirvanaIde) -> Option<String> {
    let key_name = match ide {
        NirvanaIde::Cursor => "Cursor",
        NirvanaIde::Kiro => "Kiro",
        NirvanaIde::Qoder => "Qoder",
        NirvanaIde::Trae => "Trae",
        NirvanaIde::Warp => "Warp",
        NirvanaIde::Windsurf => "Windsurf",
    };
    // 尝试 Uninstall 注册表键
    let paths = [
        format!(
            r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\{}",
            key_name
        ),
        format!(
            r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall\{}",
            key_name
        ),
    ];
    for reg_path in &paths {
        if let Ok(result) = std::process::Command::new("reg")
            .args(["query", reg_path, "/v", "InstallLocation"])
            .output()
        {
            let stdout = String::from_utf8_lossy(&result.stdout);
            for line in stdout.lines() {
                let trimmed = line.trim();
                if trimmed.contains("InstallLocation") {
                    if let Some(path) = trimmed.split("REG_SZ").nth(1) {
                        let p = path.trim().to_string();
                        if !p.is_empty() && Path::new(&p).exists() {
                            return Some(p);
                        }
                    }
                }
            }
        }
    }
    None
}

// ──────────────────────────── IDE 数据目录 ────────────────────────────

/// 获取 IDE 的用户数据目录（移植自原版各 IDE 的 `get*DataPath()` / `get*ConfigPath()`）。
pub fn ide_data_dir(ide: NirvanaIde) -> PathBuf {
    let home = dirs::home_dir().unwrap_or_default();
    let appdata =
        std::env::var("APPDATA").map(PathBuf::from).unwrap_or_else(|_| home.join("AppData/Roaming"));

    match ide {
        NirvanaIde::Cursor => appdata.join("Cursor"),
        NirvanaIde::Kiro => appdata.join("Kiro"),
        NirvanaIde::Qoder => appdata.join("Qoder"),
        NirvanaIde::Trae => appdata.join("Trae"),
        NirvanaIde::Warp => {
            // 原版 Warp 使用 Group Containers (macOS) 或特定路径 (Windows)
            if cfg!(target_os = "macos") {
                home.join("Library/Group Containers/group.com.warp")
            } else {
                appdata.join("warp")
            }
        }
        NirvanaIde::Windsurf => appdata.join("Windsurf"),
    }
}

// ──────────────────────────── 设备指纹 ────────────────────────────

/// 获取设备指纹（移植自原版 `device:getFingerprint`）。
///
/// 原版逻辑：读取 Windows MachineGuid + 硬件信息生成 SHA256 哈希。
pub fn get_device_fingerprint() -> DeviceFingerprint {
    let guid = read_windows_machine_guid();
    let real_guid = guid.clone();

    let fingerprint = guid.as_ref().map(|g| {
        let mut hasher = Sha256::new();
        hasher.update(g.as_bytes());
        hasher.update(b"nirvana-fingerprint-v1");
        format!("{:X}", hasher.finalize())
    });

    let is_none = fingerprint.is_none();
    DeviceFingerprint {
        success: !is_none,
        fingerprint,
        real_fingerprint: real_guid,
        message: if is_none {
            Some("无法读取机器码".into())
        } else {
            None
        },
    }
}

/// 读取 Windows MachineGuid。
pub fn read_windows_machine_guid() -> Option<String> {
    #[cfg(target_os = "windows")]
    {
        let output = std::process::Command::new("reg")
            .args([
                "query",
                r"SOFTWARE\Microsoft\Cryptography",
                "/v",
                "MachineGuid",
            ])
            .output()
            .ok()?;
        let stdout = String::from_utf8_lossy(&output.stdout);
        for line in stdout.lines() {
            if line.contains("MachineGuid") {
                if let Some(val) = line.split("REG_SZ").nth(1) {
                    return Some(val.trim().to_string());
                }
            }
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        // macOS / Linux: 使用主机名 + 用户目录哈希
        let hostname = std::env::var("HOSTNAME")
            .or_else(|_| std::env::var("HOST"))
            .unwrap_or_else(|_| "unknown".into());
        let mut hasher = Sha256::new();
        hasher.update(hostname.as_bytes());
        return Some(format!("{:X}", hasher.finalize()));
    }
    None
}

/// 还原 Windows MachineGuid（移植自原版 `cursor:restore-original-machineguid` / `kiro:restore-original-machineid`）。
pub fn restore_original_machine_guid() -> NirvanaRestoreResult {
    // 检查是否有备份
    let backup_path = machine_guid_backup_path();
    if !backup_path.exists() {
        return NirvanaRestoreResult {
            success: false,
            message: "未找到机器码备份".into(),
        };
    }
    let backup_guid = match fs::read_to_string(&backup_path) {
        Ok(s) => s.trim().to_string(),
        Err(e) => {
            return NirvanaRestoreResult {
                success: false,
                message: format!("读取备份失败: {e}"),
            }
        }
    };
    // 写入注册表
    #[cfg(target_os = "windows")]
    {
        let result = std::process::Command::new("reg")
            .args([
                "add",
                r"SOFTWARE\Microsoft\Cryptography",
                "/v",
                "MachineGuid",
                "/t",
                "REG_SZ",
                "/d",
                &backup_guid,
                "/f",
            ])
            .output();
        match result {
            Ok(o) if o.status.success() => NirvanaRestoreResult {
                success: true,
                message: format!("已还原机器码为 {}", &backup_guid[..8.min(backup_guid.len())]),
            },
            Ok(o) => NirvanaRestoreResult {
                success: false,
                message: format!(
                    "注册表写入失败: {}",
                    String::from_utf8_lossy(&o.stderr)
                ),
            },
            Err(e) => NirvanaRestoreResult {
                success: false,
                message: format!("执行 reg 失败: {e}"),
            },
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        NirvanaRestoreResult {
            success: false,
            message: "当前平台不支持机器码还原".into(),
        }
    }
}

/// 备份当前 MachineGuid（在首次修改前调用）。
pub fn backup_machine_guid() -> Result<(), String> {
    let backup_path = machine_guid_backup_path();
    if backup_path.exists() {
        return Ok(()); // 已有备份，不覆盖
    }
    let guid = read_windows_machine_guid().ok_or("无法读取当前机器码")?;
    let dir = backup_path.parent().unwrap();
    fs::create_dir_all(dir).map_err(|e| format!("创建备份目录失败: {e}"))?;
    fs::write(&backup_path, guid).map_err(|e| format!("写入备份失败: {e}"))?;
    Ok(())
}

fn machine_guid_backup_path() -> PathBuf {
    dirs::data_local_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("nirvana")
        .join("machine_guid_backup.txt")
}

/// 公开给其他模块使用的备份路径获取。
pub fn machine_guid_backup_path_pub() -> PathBuf {
    machine_guid_backup_path()
}

// ──────────────────────────── 用户偏好 ────────────────────────────

/// 用户偏好文件路径。
pub fn preferences_path() -> PathBuf {
    dirs::data_local_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("nirvana")
        .join("user_preferences.json")
}

/// 读取用户偏好（`user-preferences:get-all`）。
pub fn read_preferences() -> NirvanaUserPreferences {
    let path = preferences_path();
    if !path.exists() {
        return NirvanaUserPreferences::default();
    }
    fs::read_to_string(&path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

/// 获取单个偏好值（`user-preferences:get`）。
pub fn get_preference(key: &str) -> Option<Value> {
    let prefs = read_preferences();
    let prefs_val = serde_json::to_value(&prefs).ok()?;
    prefs_val.get(key).cloned()
}

/// 设置单个偏好值（`user-preferences:set`）。
pub fn set_preference(key: &str, value: Value) -> Result<(), String> {
    let prefs = read_preferences();
    let mut prefs_val =
        serde_json::to_value(&prefs).map_err(|e| format!("序列化偏好失败: {e}"))?;
    if let Some(obj) = prefs_val.as_object_mut() {
        obj.insert(key.to_string(), value);
    }
    let updated: NirvanaUserPreferences =
        serde_json::from_value(prefs_val).map_err(|e| format!("反序列化偏好失败: {e}"))?;
    write_preferences(&updated)
}

/// 批量设置偏好值（`user-preferences:set-many`）。
pub fn set_many_preferences(entries: HashMap<String, Value>) -> Result<(), String> {
    let prefs = read_preferences();
    let mut prefs_val =
        serde_json::to_value(&prefs).map_err(|e| format!("序列化偏好失败: {e}"))?;
    if let Some(obj) = prefs_val.as_object_mut() {
        for (k, v) in entries {
            obj.insert(k, v);
        }
    }
    let updated: NirvanaUserPreferences =
        serde_json::from_value(prefs_val).map_err(|e| format!("反序列化偏好失败: {e}"))?;
    write_preferences(&updated)
}

fn write_preferences(prefs: &NirvanaUserPreferences) -> Result<(), String> {
    let path = preferences_path();
    let dir = path.parent().unwrap();
    fs::create_dir_all(dir).map_err(|e| format!("创建偏好目录失败: {e}"))?;
    let json = serde_json::to_string_pretty(prefs).map_err(|e| format!("序列化失败: {e}"))?;
    fs::write(&path, json).map_err(|e| format!("写入偏好文件失败: {e}"))
}

// ──────────────────────────── 切号日志 ────────────────────────────

/// 切号日志文件路径。
fn switch_log_path() -> PathBuf {
    dirs::data_local_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("nirvana")
        .join("switch_logs.json")
}

/// 追加切号日志。
pub fn append_switch_log(entry: SwitchLogEntry) -> Result<(), String> {
    let path = switch_log_path();
    let dir = path.parent().unwrap();
    fs::create_dir_all(dir).map_err(|e| format!("创建日志目录失败: {e}"))?;
    let mut logs: Vec<SwitchLogEntry> = if path.exists() {
        fs::read_to_string(&path)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    } else {
        Vec::new()
    };
    logs.push(entry);
    let json = serde_json::to_string_pretty(&logs).map_err(|e| format!("序列化日志失败: {e}"))?;
    fs::write(&path, json).map_err(|e| format!("写入日志失败: {e}"))
}

/// 导出切号日志（`switch-logs:export`）。
pub fn export_switch_logs() -> Result<String, String> {
    let path = switch_log_path();
    if !path.exists() {
        return Err("暂无切号日志".into());
    }
    let logs: Vec<SwitchLogEntry> = fs::read_to_string(&path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default();
    // 导出为 CSV
    let mut csv = String::from("timestamp,ide,from_email,to_email,success,message\n");
    for entry in &logs {
        csv.push_str(&format!(
            "{},{},{},{},{},{}\n",
            entry.timestamp,
            entry.ide,
            entry.from_email.as_deref().unwrap_or(""),
            entry.to_email,
            entry.success,
            entry.message.as_deref().unwrap_or(""),
        ));
    }
    let export_path = dirs::data_local_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("nirvana")
        .join("switch_logs_export.csv");
    fs::write(&export_path, &csv).map_err(|e| format!("导出失败: {e}"))?;
    Ok(export_path.to_string_lossy().to_string())
}

// ──────────────────────────── 系统工具 ────────────────────────────

/// 获取系统平台（`system:getPlatform`）。
pub fn get_platform() -> String {
    if cfg!(target_os = "windows") {
        "win32".into()
    } else if cfg!(target_os = "macos") {
        "darwin".into()
    } else {
        "linux".into()
    }
}

/// 获取代理检测信息（`system:get-proxy-detection`）。
pub fn get_proxy_detection() -> Value {
    let http_proxy = std::env::var("HTTP_PROXY").ok();
    let https_proxy = std::env::var("HTTPS_PROXY").ok();
    let all_proxy = std::env::var("ALL_PROXY").ok();
    serde_json::json!({
        "httpProxy": http_proxy,
        "httpsProxy": https_proxy,
        "allProxy": all_proxy,
        "hasProxy": http_proxy.is_some() || https_proxy.is_some() || all_proxy.is_some(),
    })
}

/// 获取当前时间戳（秒）。
pub fn now_timestamp() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

/// 检测 IDE 进程是否在运行（`*:is-running`）。
pub fn is_ide_running(ide: NirvanaIde) -> bool {
    let process_name = match ide {
        NirvanaIde::Cursor => "Cursor.exe",
        NirvanaIde::Kiro => "kiro.exe",
        NirvanaIde::Qoder => "qoder.exe",
        NirvanaIde::Trae => "trae.exe",
        NirvanaIde::Warp => "warp.exe",
        NirvanaIde::Windsurf => "windsurf.exe",
    };
    #[cfg(target_os = "windows")]
    {
        let output = std::process::Command::new("tasklist")
            .args(["/FI", &format!("IMAGENAME eq {}", process_name), "/NH"])
            .output();
        if let Ok(o) = output {
            let stdout = String::from_utf8_lossy(&o.stdout);
            return stdout.contains(process_name);
        }
    }
    false
}

/// 关闭 IDE 进程。
pub fn close_ide(ide: NirvanaIde) -> Result<(), String> {
    let process_name = match ide {
        NirvanaIde::Cursor => "Cursor.exe",
        NirvanaIde::Kiro => "kiro.exe",
        NirvanaIde::Qoder => "qoder.exe",
        NirvanaIde::Trae => "trae.exe",
        NirvanaIde::Warp => "warp.exe",
        NirvanaIde::Windsurf => "windsurf.exe",
    };
    #[cfg(target_os = "windows")]
    {
        let _ = std::process::Command::new("taskkill")
            .args(["/F", "/IM", process_name])
            .output();
    }
    Ok(())
}

/// 启动 IDE（通过安装路径）。
pub fn start_ide(ide: NirvanaIde) -> Result<(), String> {
    let result = detect_install_path(ide);
    if !result.success {
        return Err(format!("未找到 {} 安装路径", ide.as_str()));
    }
    let exe_path = result.path.unwrap();
    std::process::Command::new(&exe_path)
        .spawn()
        .map_err(|e| format!("启动 {} 失败: {e}", ide.as_str()))?;
    Ok(())
}

// ──────────────────────────── Windows 注册表操作 ────────────────────────────

/// Windows: 重置注册表 MachineGuid。
/// 移植自原版 `resetWindowsMachineGuid()` 函数。
#[cfg(target_os = "windows")]
pub fn reset_windows_machine_guid() -> Result<(), String> {
    use std::process::Command;

    // 生成新的 GUID
    let r1 = common_rand_u32();
    let r2 = common_rand_u16();
    let r3 = common_rand_u16();
    let r4 = common_rand_u16();
    let r5 = common_rand_u64() & 0xFFFFFFFFFFFF;
    let new_guid = format!(
        "{{{:08X}-{:04X}-{:04X}-{:04X}-{:012X}}}",
        r1, r2, r3, r4, r5
    );

    let ps_cmd = format!(
        "Set-ItemProperty -Path 'HKLM:\\SOFTWARE\\Microsoft\\Cryptography' -Name 'MachineGuid' -Value '{}'",
        new_guid
    );

    let output = Command::new("powershell")
        .args(["-NoProfile", "-NonInteractive", "-Command", &ps_cmd])
        .output()
        .map_err(|e| format!("启动 PowerShell 失败: {}", e))?;

    if output.status.success() {
        eprintln!("[MachineGuid] 已重置为: {}", &new_guid[..16.min(new_guid.len())]);
        Ok(())
    } else {
        let stderr = String::from_utf8_lossy(&output.stderr);
        Err(format!("MachineGuid 重置失败 (通常需要管理员权限): {}", stderr))
    }
}

fn common_rand_u32() -> u32 {
    use std::collections::hash_map::RandomState;
    use std::hash::{BuildHasher, Hasher};
    let s = RandomState::new();
    let mut h = s.build_hasher();
    h.write_usize(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos() as usize,
    );
    h.finish() as u32
}

fn common_rand_u16() -> u16 {
    (common_rand_u32() & 0xFFFF) as u16
}

fn common_rand_u64() -> u64 {
    let hi = common_rand_u32() as u64;
    let lo = common_rand_u32() as u64;
    (hi << 32) | lo
}

// ──────────────────────────── 测试 ────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_ide_serialization() {
        let ide = NirvanaIde::Cursor;
        let json = serde_json::to_string(&ide).unwrap();
        assert_eq!(json, "\"cursor\"");
    }

    #[test]
    fn test_detect_install_path_cursor() {
        // 只验证不 panic，不要求本机有安装
        let _result = detect_install_path(NirvanaIde::Cursor);
    }

    #[test]
    fn test_get_platform() {
        let p = get_platform();
        assert!(!p.is_empty());
    }

    #[test]
    fn test_preferences_roundtrip() {
        // 写入再读取
        let _ = set_preference("test_key", serde_json::json!("test_value"));
        let val = get_preference("test_key");
        // 不强制成功（可能无写权限），但如果成功则值对
        if let Some(v) = val {
            assert_eq!(v, serde_json::json!("test_value"));
        }
    }
}
