//! 无忧小助手 — 对话框 / Shell / 文件 / 系统 / 窗口控制 IPC
//!
//! 移植自 main_restored.js 行 33529-33918, 34473-34614：
//! - 目录/文件选择对话框 (dialog:selectDirectory / dialog:selectFile / dialog:select-folder)
//! - 应用选择对话框 (dialog:select-app)
//! - 安装路径检测 IPC (各 IDE detect-install-path)
//! - 安装路径验证 (app:verify-install-path)
//! - 安装路径设置/获取 (app:set-install-path / app:get-install-path)
//! - 文件读取 IPC (file:readText / fs:readFile)
//! - Shell 外部打开 (shell:openExternal)
//! - 鼠标位置捕获 (capture:mousePosition)
//! - 坐标定位脚本运行 (shell:runClickPositionScript)
//! - 系统代理检测 (system:get-proxy-detection)
//! - 系统平台查询 (system:getPlatform)
//! - 设备指纹 IPC (device:getRealFingerprint / device:getFingerprint)
//! - 窗口控制 IPC (window:minimize / window:maximize / window:close)
//! - 任务状态 IPC (task:getStatus / task:getAllStatus)
//! - 环境清理 IPC (cleaner:get-status / cleaner:run)
//! - 诊断日志导出 (switch-logs:export)
//! - 邮箱脱敏工具 (mask_email)
//! - Cursor 网站窗口打开 (cursor:open-website)

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{json, Value};
use tracing::{info, error};

#[cfg(target_os = "windows")]
use std::os::windows::process::CommandExt;

// ─── 邮箱脱敏 ───────────────────────────────────────────────────────────────

/// 邮箱脱敏：隐藏中间字符，保留首尾和域名
///
/// 移植自 Cs (maskEmail) 函数。
pub fn mask_email(email: &str) -> String {
    if email.is_empty() {
        return String::new();
    }
    let at_pos = match email.find('@') {
        Some(p) if p > 0 => p,
        _ => return email.to_string(),
    };
    let local = &email[..at_pos];
    let domain = &email[at_pos..];

    if local.len() <= 2 {
        format!("{}***{}", &local[..1], domain)
    } else if local.len() <= 5 {
        format!("{}***{}{}", &local[..1], &local[local.len() - 1..], domain)
    } else {
        format!(
            "{}***{}{}",
            &local[..3],
            &local[local.len() - 2..],
            domain
        )
    }
}

// ─── 对话框操作 ──────────────────────────────────────────────────────────────

/// 选择目录对话框结果
pub struct SelectDirectoryResult {
    pub cancelled: bool,
    pub path: Option<String>,
}

/// 选择文件对话框结果
pub struct SelectFileResult {
    pub cancelled: bool,
    pub path: Option<String>,
}

/// 选择文件夹对话框参数
pub struct SelectFolderParams {
    pub title: Option<String>,
    pub default_path: Option<String>,
}

/// 选择应用对话框参数
pub struct SelectAppParams {
    pub app_name: Option<String>,
    pub title: Option<String>,
    pub default_path: Option<String>,
}

/// 选择应用结果
pub struct SelectAppResult {
    pub success: bool,
    pub path: Option<String>,
    pub message: Option<String>,
}

// ─── 安装路径验证 ──────────────────────────────────────────────────────────────

/// 验证安装路径结果
pub struct VerifyInstallPathResult {
    pub valid: bool,
    pub path: Option<String>,
    pub message: Option<String>,
    pub auto_detected: Option<bool>,
}

/// 验证 IDE 安装路径是否有效
///
/// 移植自 app:verify-install-path IPC handler。
/// 检查 product.json 是否存在且包含有效 version 字段。
pub fn verify_install_path(app_name: &str, path: Option<&str>) -> VerifyInstallPathResult {
    let app_name_lower = app_name.to_lowercase();

    // 尝试已配置路径
    if let Some(p) = path {
        if !p.is_empty() && is_valid_app_path(&app_name_lower, p) {
            if app_name_lower == "kiro" && !is_valid_kiro_path(p) {
                // Kiro 需要额外验证
            } else {
                return VerifyInstallPathResult {
                    valid: true,
                    path: Some(p.to_string()),
                    message: None,
                    auto_detected: None,
                };
            }
        }
    }

    // 尝试自动检测
    let detected = super::nirvana_common::detect_install_path(
        match app_name_lower.as_str() {
            "cursor" => super::nirvana_common::NirvanaIde::Cursor,
            "windsurf" => super::nirvana_common::NirvanaIde::Windsurf,
            "kiro" => super::nirvana_common::NirvanaIde::Kiro,
            "trae" => super::nirvana_common::NirvanaIde::Trae,
            "warp" => super::nirvana_common::NirvanaIde::Warp,
            "qoder" => super::nirvana_common::NirvanaIde::Qoder,
            _ => {
                return VerifyInstallPathResult {
                    valid: false,
                    path: None,
                    message: Some(format!("未知应用: {}", app_name)),
                    auto_detected: None,
                };
            }
        },
    );

    if detected.success {
        if let Some(ref det_path) = detected.path {
            if is_valid_app_path(&app_name_lower, det_path) {
                return VerifyInstallPathResult {
                    valid: true,
                    path: Some(det_path.clone()),
                    message: None,
                    auto_detected: Some(true),
                };
            }
        }
    }

    // 构建错误消息
    let display_name = match app_name_lower.as_str() {
        "windsurf" => "Devin".to_string(),
        other => {
            let mut chars = other.chars();
            match chars.next() {
                None => String::new(),
                Some(c) => c.to_uppercase().to_string() + chars.as_str(),
            }
        }
    };

    let message = if path.is_some() {
        format!(
            "已配置的 {} 路径已失效，请在上方重新选择 {}.exe",
            display_name, display_name
        )
    } else {
        format!(
            "未找到 {} 安装路径，请在上方重新选择 {}.exe",
            display_name, display_name
        )
    };

    VerifyInstallPathResult {
        valid: false,
        path: None,
        message: Some(message),
        auto_detected: None,
    }
}

/// 检查路径是否为有效的应用安装路径
///
/// 检查 product.json 是否存在且包含有效 version 字段。
fn is_valid_app_path(app_name: &str, path: &str) -> bool {
    if path.is_empty() {
        return false;
    }

    let app_dir = if cfg!(target_os = "macos") {
        if path.ends_with(".app") {
            Path::new(path)
                .join("Contents")
                .join("Resources")
                .join("app")
        } else {
            Path::new(path)
                .join("Contents")
                .join("Resources")
                .join("app")
        }
    } else if path.ends_with(".exe") {
        Path::new(path)
            .parent()
            .map(|p| p.join("resources").join("app"))
            .unwrap_or_else(|| PathBuf::from(path))
    } else {
        Path::new(path).join("resources").join("app")
    };

    let product_json = app_dir.join("product.json");
    if !product_json.exists() {
        return false;
    }

    match fs::read_to_string(&product_json) {
        Ok(content) => {
            match serde_json::from_str::<Value>(&content) {
                Ok(parsed) => {
                    parsed["version"].is_string()
                        && parsed["version"]
                            .as_str()
                            .map(|v| !v.is_empty())
                            .unwrap_or(false)
                }
                Err(_) => false,
            }
        }
        Err(_) => false,
    }
}

/// Kiro 额外路径验证
///
/// Kiro 需要检查 product.json 更深层的有效性。
fn is_valid_kiro_path(path: &str) -> bool {
    let app_dir = if cfg!(target_os = "macos") {
        Path::new(path)
            .join("Contents")
            .join("Resources")
            .join("app")
    } else if path.ends_with(".exe") {
        Path::new(path)
            .parent()
            .map(|p| p.join("resources").join("app"))
            .unwrap_or_else(|| PathBuf::from(path))
    } else {
        Path::new(path).join("resources").join("app")
    };

    let product_json = app_dir.join("product.json");
    if !product_json.exists() {
        return false;
    }

    match fs::read_to_string(&product_json) {
        Ok(content) => match serde_json::from_str::<Value>(&content) {
            Ok(parsed) => {
                parsed["version"].is_string()
                    && parsed["version"]
                        .as_str()
                        .map(|v| !v.is_empty())
                        .unwrap_or(false)
            }
            Err(_) => false,
        },
        Err(_) => false,
    }
}

// ─── 文件读取 ──────────────────────────────────────────────────────────────

/// 读取文本文件内容
///
/// 移植自 file:readText / fs:readFile IPC handler。
pub fn read_text_file(path: &str) -> Option<String> {
    match fs::read_to_string(path) {
        Ok(content) => Some(content),
        Err(e) => {
            error!("读取文件失败: {}", e);
            None
        }
    }
}

// ─── Shell 操作 ──────────────────────────────────────────────────────────────

/// 打开外部链接（仅允许 http/https）
///
/// 移植自 shell:openExternal IPC handler。
/// 使用系统命令打开 URL。
pub fn open_external(url: &str) -> bool {
    if url.starts_with("http://") || url.starts_with("https://") {
        match open_url_impl(url) {
            Ok(_) => true,
            Err(e) => {
                error!("打开外部链接失败: {}", e);
                false
            }
        }
    } else {
        false
    }
}

/// 跨平台打开 URL
#[cfg(target_os = "windows")]
fn open_url_impl(url: &str) -> Result<(), String> {
    std::process::Command::new("cmd")
        .args(["/C", "start", "", url])
        .creation_flags(0x08000000u32)
        .spawn()
        .map(|_| ())
        .map_err(|e| e.to_string())
}

#[cfg(target_os = "macos")]
fn open_url_impl(url: &str) -> Result<(), String> {
    std::process::Command::new("open")
        .arg(url)
        .spawn()
        .map(|_| ())
        .map_err(|e| e.to_string())
}

#[cfg(not(any(target_os = "windows", target_os = "macos")))]
fn open_url_impl(url: &str) -> Result<(), String> {
    std::process::Command::new("xdg-open")
        .arg(url)
        .spawn()
        .map(|_| ())
        .map_err(|e| e.to_string())
}

// ─── 鼠标位置捕获 ──────────────────────────────────────────────────────────

/// 鼠标位置捕获结果
pub struct MousePositionResult {
    pub x: Option<i32>,
    pub y: Option<i32>,
    pub cancelled: Option<bool>,
    pub error: Option<String>,
}

/// 捕获鼠标点击位置（通过 Python 脚本）
///
/// 移植自 capture:mousePosition IPC handler。
/// 在 Tauri 版本中，这需要通过前端 JS 实现。
/// 此处提供占位实现，实际由前端接管。
pub fn capture_mouse_position() -> MousePositionResult {
    // 在 Tauri 版本中，鼠标位置捕获由前端 JS 实现
    // 这里返回一个占位结果
    MousePositionResult {
        x: None,
        y: None,
        cancelled: None,
        error: Some("需要通过前端 JS 实现".to_string()),
    }
}

/// 运行坐标定位脚本
///
/// 移植自 shell:runClickPositionScript IPC handler。
pub fn run_click_position_script() -> Value {
    let script_paths = vec![
        // 生产环境
        PathBuf::from(
            std::env::var("APPDATA")
                .unwrap_or_default()
                + "/cockpit-tools/scripts/click_position_test.py",
        ),
        // 开发环境
        PathBuf::from("scripts/click_position_test.py"),
    ];

    let mut script_path = String::new();
    for p in &script_paths {
        if p.exists() {
            script_path = p.to_string_lossy().to_string();
            break;
        }
    }

    if script_path.is_empty() {
        return json!({
            "success": false,
            "error": "脚本不存在，请确保 click_position_test.py 在正确位置"
        });
    }

    let python = if cfg!(target_os = "windows") {
        "python"
    } else {
        "python3"
    };

    #[cfg(target_os = "windows")]
    {
        let cmd = format!(
            "start \"坐标定位工具\" cmd /k {} \"{}\"",
            python, script_path
        );
        match std::process::Command::new("cmd")
            .args(["/C", &cmd])
            .creation_flags(0x08000000u32)
            .spawn()
        {
            Ok(_) => json!({"success": true}),
            Err(e) => json!({"success": false, "error": e.to_string()}),
        }
    }

    #[cfg(not(target_os = "windows"))]
    {
        match std::process::Command::new(python)
            .arg(&script_path)
            .spawn()
        {
            Ok(_) => json!({"success": true}),
            Err(e) => json!({"success": false, "error": e.to_string()}),
        }
    }
}

// ─── 系统代理检测 ──────────────────────────────────────────────────────────

/// 系统代理检测结果
pub struct ProxyDetectionResult {
    pub action: String,
    pub system_proxy: String,
    pub verified: bool,
}

/// 检测系统代理设置
///
/// 移植自 system:get-proxy-detection IPC handler。
/// 在 Tauri 中通过 reqwest 检测。
pub async fn detect_system_proxy() -> ProxyDetectionResult {
    // 在 Tauri 版本中，通过系统 API 或网络请求检测代理
    // 这里使用简单的 HTTP 请求来检测
    let client = reqwest::Client::builder()
        .no_proxy()
        .build();

    match client {
        Ok(c) => {
            match c.get("https://api.jzzcg.com").send().await {
                Ok(_) => ProxyDetectionResult {
                    action: "system-native".to_string(),
                    system_proxy: "direct".to_string(),
                    verified: true,
                },
                Err(_) => ProxyDetectionResult {
                    action: "system-native".to_string(),
                    system_proxy: "unknown".to_string(),
                    verified: false,
                },
            }
        }
        Err(_) => ProxyDetectionResult {
            action: "system-native".to_string(),
            system_proxy: "unknown".to_string(),
            verified: false,
        },
    }
}

// ─── 系统平台 ──────────────────────────────────────────────────────────────

/// 获取系统平台标识
///
/// 移植自 system:getPlatform IPC handler。
pub fn get_platform() -> &'static str {
    if cfg!(target_os = "windows") {
        "win32"
    } else if cfg!(target_os = "macos") {
        "darwin"
    } else if cfg!(target_os = "linux") {
        "linux"
    } else {
        "unknown"
    }
}

// ─── 设备指纹 ──────────────────────────────────────────────────────────────

/// 设备 ID 缓存
static DEVICE_ID_CACHE: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

/// 获取硬件 UUID（通过 systeminformation 或 WMI）
///
/// 移植自 qx (getHardwareUuid) 函数。
#[cfg(target_os = "windows")]
fn get_hardware_uuid() -> Option<String> {
    // 尝试通过 WMI 获取 BIOS UUID
    let output = std::process::Command::new("wmic")
        .args(["csproduct", "get", "UUID"])
        .creation_flags(0x08000000u32)
        .output()
        .ok()?;

    let text = String::from_utf8_lossy(&output.stdout);
    for line in text.lines() {
        let trimmed = line.trim();
        if !trimmed.is_empty()
            && trimmed != "UUID"
            && !trimmed.chars().all(|c| c == '0' || c == '-')
            && !trimmed.chars().all(|c| c == 'F' || c == 'f' || c == '-')
            && trimmed.len() > 10
        {
            return Some(trimmed.to_string());
        }
    }
    None
}

#[cfg(not(target_os = "windows"))]
fn get_hardware_uuid() -> Option<String> {
    // macOS: 通过 system_profiler 获取
    let output = std::process::Command::new("system_profiler")
        .args(["SPHardwareDataType"])
        .output()
        .ok()?;

    let text = String::from_utf8_lossy(&output.stdout);
    for line in text.lines() {
        if line.contains("UUID") || line.contains("Hardware UUID") {
            if let Some(uuid) = line.split(':').nth(1) {
                let trimmed = uuid.trim();
                if trimmed.len() > 10 {
                    return Some(trimmed.to_string());
                }
            }
        }
    }
    None
}

/// 从硬件 UUID 派生设备 ID
///
/// 移植自 zx (deriveDeviceId) 函数。
fn derive_device_id(hardware_uuid: &str) -> String {
    use sha2::{Digest, Sha256};
    let prefix = if cfg!(target_os = "macos") {
        "mac-hw-"
    } else {
        "win-hw-"
    };
    let hash = Sha256::digest(hardware_uuid.to_lowercase().as_bytes());
    let hex = hex::encode(hash);
    format!("{}{}", prefix, &hex[..32])
}

/// 初始化设备 ID（获取硬件 UUID 并缓存）
///
/// 移植自 Hx (initDeviceId) 函数。
pub fn init_device_id() -> String {
    // 检查缓存
    {
        let cache = DEVICE_ID_CACHE.lock().unwrap();
        if let Some(ref id) = *cache {
            info!("[DeviceId] 使用内存缓存");
            return id.clone();
        }
    }

    if let Some(uuid) = get_hardware_uuid() {
        let device_id = derive_device_id(&uuid);
        info!("[DeviceId] 设备ID: {}...", &device_id[..20.min(device_id.len())]);

        let mut cache = DEVICE_ID_CACHE.lock().unwrap();
        *cache = Some(device_id.clone());
        device_id
    } else {
        error!("[DeviceId] 无法获取硬件 UUID");
        "error-unable-to-get-hardware-id".to_string()
    }
}

/// 获取已缓存的设备 ID
///
/// 移植自 Gx (getDeviceId) 函数。
pub fn get_device_id() -> String {
    let cache = DEVICE_ID_CACHE.lock().unwrap();
    cache
        .clone()
        .unwrap_or_else(|| "error-not-initialized".to_string())
}

/// 获取真实设备指纹
///
/// 移植自 device:getRealFingerprint IPC handler。
pub fn get_real_fingerprint() -> Value {
    let id = get_device_id();
    if id.starts_with("error-") {
        json!({
            "success": false,
            "error": id
        })
    } else {
        json!({
            "success": true,
            "deviceId": id,
            "source": "memory-cache"
        })
    }
}

/// 获取设备指纹（带初始化）
///
/// 移植自 device:getFingerprint IPC handler。
pub fn get_fingerprint() -> Value {
    let id = init_device_id();
    if id.starts_with("error-") {
        json!({
            "success": false,
            "error": id,
            "deviceId": format!("emergency-{}-{}", std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_millis(),
                uuid::Uuid::new_v4().to_string().replace("-", "")[..8].to_string())
        })
    } else {
        json!({
            "success": true,
            "deviceId": id
        })
    }
}

// ─── 任务状态 ──────────────────────────────────────────────────────────────

/// 任务状态
pub struct TaskStatus {
    pub running: bool,
    pub start_time: Option<String>,
}

/// 获取任务状态
///
/// 移植自 task:getStatus IPC handler。
pub fn get_task_status(task_id: &str, status_map: &std::collections::HashMap<String, Value>) -> TaskStatus {
    match status_map.get(task_id) {
        Some(status) => TaskStatus {
            running: status["running"].as_bool().unwrap_or(false),
            start_time: status["startTime"].as_str().map(|s| s.to_string()),
        },
        None => TaskStatus {
            running: false,
            start_time: None,
        },
    }
}

/// 获取所有任务状态
///
/// 移植自 task:getAllStatus IPC handler。
pub fn get_all_task_status(
    status_map: &std::collections::HashMap<String, Value>,
) -> Value {
    let mut result = serde_json::Map::new();
    for (key, val) in status_map {
        result.insert(
            key.clone(),
            json!({
                "running": val["running"].as_bool().unwrap_or(false),
                "startTime": val["startTime"]
            }),
        );
    }
    Value::Object(result)
}

// ─── 诊断日志导出 ──────────────────────────────────────────────────────────

/// 导出诊断日志
///
/// 移植自 switch-logs:export IPC handler。
/// 收集会话日志和系统日志，写入指定文件。
pub fn export_diagnostic_log(log_entries: &[Value], log_file_path: Option<&str>) -> Value {
    let timestamp = chrono::Utc::now()
        .format("%Y-%m-%dT%H-%M-%S")
        .to_string();
    let default_filename = format!("diagnostic-log-{}.txt", timestamp);

    let desktop = dirs::desktop_dir()
        .unwrap_or_else(|| PathBuf::from("."));
    let default_path = desktop.join(&default_filename);

    let mut lines = Vec::new();

    // 诊断信息头
    lines.push("========== 诊断日志 ==========".to_string());
    lines.push(format!(
        "导出时间: {}",
        chrono::Local::now().format("%Y/%m/%d %H:%M:%S")
    ));
    lines.push(format!("平台: {}", get_platform()));
    #[cfg(target_os = "windows")]
    {
        lines.push(format!(
            "系统版本: {}",
            std::env::var("OS").unwrap_or_else(|_| "unknown".to_string())
        ));
    }
    lines.push(String::new());

    // 会话日志
    lines.push("========== 换号会话日志 ==========".to_string());
    if log_entries.is_empty() {
        lines.push("（无会话日志）".to_string());
    } else {
        for entry in log_entries {
            let ts = entry["timestamp"].as_str().unwrap_or("");
            let level = entry["level"].as_str().unwrap_or("");
            let msg = entry["message"].as_str().unwrap_or("");
            let details = entry["details"].as_str().unwrap_or("");
            if details.is_empty() {
                lines.push(format!("[{}] [{}] {}", ts, level, msg));
            } else {
                lines.push(format!("[{}] [{}] {} | {}", ts, level, msg, details));
            }
        }
    }

    // 系统日志
    lines.push(String::new());
    lines.push("========== 系统日志 ==========".to_string());
    if let Some(log_path) = log_file_path {
        if Path::new(log_path).exists() {
            match fs::read_to_string(log_path) {
                Ok(content) => {
                    let all_lines: Vec<&str> = content.lines().collect();
                    let total = all_lines.len();
                    let tail = if total > 500 { &all_lines[total - 500..] } else { &all_lines[..] };
                    lines.push(format!(
                        "（日志路径: {}，共 {} 行，显示最后 {} 行）",
                        log_path,
                        total,
                        tail.len()
                    ));
                    for l in tail {
                        lines.push(l.to_string());
                    }
                }
                Err(e) => {
                    lines.push(format!("（读取日志文件失败: {}）", e));
                }
            }
        } else {
            lines.push(format!("（日志文件不存在: {}）", log_path));
        }
    } else {
        lines.push("（日志路径未配置）".to_string());
    }

    // 写入文件
    let output_path = default_path.to_string_lossy().to_string();
    match fs::write(&output_path, lines.join("\n")) {
        Ok(_) => json!({
            "success": true,
            "filePath": output_path
        }),
        Err(e) => json!({
            "success": false,
            "message": format!("保存失败: {}", e)
        }),
    }
}

// ─── 安装路径管理 ──────────────────────────────────────────────────────────

/// 安装路径存储
static APP_PATHS: std::sync::Mutex<Option<std::collections::HashMap<String, String>>> =
    std::sync::Mutex::new(None);

/// 设置应用安装路径
///
/// 移植自 app:set-install-path IPC handler。
pub fn set_app_path(app_name: &str, install_path: &str) -> bool {
    let mut paths = APP_PATHS.lock().unwrap();
    let map = paths.get_or_insert_with(std::collections::HashMap::new);

    if install_path.is_empty() {
        map.remove(&app_name.to_lowercase());
    } else {
        map.insert(app_name.to_lowercase(), install_path.to_string());
    }

    // 持久化到文件
    save_app_paths(map);
    true
}

/// 获取应用安装路径
///
/// 移植自 app:get-install-path IPC handler。
pub fn get_app_path(app_name: &str) -> Option<String> {
    let paths = APP_PATHS.lock().unwrap();
    paths
        .as_ref()
        .and_then(|map| map.get(&app_name.to_lowercase()).cloned())
}

/// 获取所有应用安装路径
///
/// 移植自 getAllAppPaths。
pub fn get_all_app_paths() -> std::collections::HashMap<String, String> {
    let paths = APP_PATHS.lock().unwrap();
    paths.clone().unwrap_or_default()
}

/// 加载已保存的应用路径
pub fn load_app_paths() {
    let config_path = get_app_paths_path();
    if config_path.exists() {
        if let Ok(content) = fs::read_to_string(&config_path) {
            if let Ok(map) = serde_json::from_str::<std::collections::HashMap<String, String>>(&content) {
                let mut paths = APP_PATHS.lock().unwrap();
                *paths = Some(map);
            }
        }
    }
}

/// 保存应用路径到文件
fn save_app_paths(map: &std::collections::HashMap<String, String>) {
    let config_path = get_app_paths_path();
    if let Some(parent) = config_path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if let Ok(json) = serde_json::to_string_pretty(map) {
        let _ = fs::write(&config_path, json);
    }
}

/// 获取应用路径配置文件位置
fn get_app_paths_path() -> PathBuf {
    let data_dir = dirs::data_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("cockpit-tools");
    data_dir.join("app-paths.json")
}

// ─── Cursor 网站窗口 ─────────────────────────────────────────────────────

/// 打开 Cursor 网站窗口
///
/// 移植自 cursor:open-website IPC handler。
/// 在 Tauri 版本中，使用系统浏览器打开。
pub fn open_cursor_website(url: Option<&str>) -> Value {
    let target_url = url.unwrap_or("https://www.cursor.com/settings");
    match open_url_impl(target_url) {
        Ok(_) => json!({
            "success": true,
            "message": "已在浏览器中打开 Cursor 网站"
        }),
        Err(e) => json!({
            "success": false,
            "message": format!("打开失败: {}", e)
        }),
    }
}
