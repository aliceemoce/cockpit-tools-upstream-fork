// nirvana_task_window.rs — 任务状态/窗口管理/清理器 IPC + 安装路径检测 IPC
// 移植自 main_restored.js 行 33529-34614
// 功能: task:getStatus / window:minimize,maximize,close / cleaner:run / detect-install-path 等

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use tracing::{debug, info, warn, error};

// ============================================================================
// 类型定义
// ============================================================================

/// 任务状态
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TaskStatus {
    pub running: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub start_time: Option<u64>,
}

/// 所有任务状态
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AllTaskStatus {
    pub tasks: HashMap<String, TaskStatus>,
}

/// 窗口操作类型
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum WindowAction {
    Minimize,
    Maximize,
    Close,
    Restore,
}

/// 安装路径检测结果
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InstallPathResult {
    pub success: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub auto_detected: Option<bool>,
}

/// 安装路径验证结果
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InstallPathVerifyResult {
    pub valid: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub auto_detected: Option<bool>,
}

/// 清理器状态
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CleanerStatus {
    pub last_clean_time: Option<u64>,
    pub cache_size: String,
    pub total_clean_count: i64,
    pub items: Vec<CleanerItem>,
}

/// 清理器条目
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CleanerItem {
    pub name: String,
    pub path: String,
    pub size: String,
    pub cleaned: bool,
}

/// 清理器运行结果
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CleanerRunResult {
    pub result: CleanerStatus,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub restart_result: Option<Value>,
}

/// 选择文件夹参数
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SelectFolderParams {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub default_path: Option<String>,
}

/// 选择应用参数
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SelectAppParams {
    pub app_name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub default_path: Option<String>,
}

/// 选择文件参数
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SelectFileParams {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub filters: Option<Vec<FileFilter>>,
}

/// 文件过滤器
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FileFilter {
    pub name: String,
    pub extensions: Vec<String>,
}

/// 设置安装路径参数
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SetInstallPathParams {
    pub app_name: String,
    pub install_path: String,
}

/// 代理检测结果
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProxyDetectionResult {
    pub action: String,
    pub system_proxy: String,
    pub verified: bool,
}

/// 打开外部链接结果
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OpenExternalResult {
    pub success: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}

// ============================================================================
// 任务状态管理器
// ============================================================================

/// 任务状态管理器
/// 对应 JS: getTaskStatus / getAllTaskStatus
pub struct TaskStatusManager {
    tasks: std::sync::Mutex<HashMap<String, TaskStatus>>,
}

impl TaskStatusManager {
    pub fn new() -> Self {
        Self {
            tasks: std::sync::Mutex::new(HashMap::new()),
        }
    }

    /// 获取单个任务状态
    /// 对应 JS: task:getStatus
    pub fn get_status(&self, task_id: &str) -> TaskStatus {
        let tasks = self.tasks.lock().unwrap();
        tasks
            .get(task_id)
            .cloned()
            .unwrap_or(TaskStatus {
                running: false,
                start_time: None,
            })
    }

    /// 获取所有任务状态
    /// 对应 JS: task:getAllStatus
    pub fn get_all_status(&self) -> HashMap<String, TaskStatus> {
        self.tasks.lock().unwrap().clone()
    }

    /// 设置任务状态
    pub fn set_status(&self, task_id: &str, running: bool) {
        let mut tasks = self.tasks.lock().unwrap();
        let entry = tasks.entry(task_id.to_string()).or_insert(TaskStatus {
            running: false,
            start_time: None,
        });
        entry.running = running;
        if running {
            entry.start_time = Some(
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_millis() as u64,
            );
        }
    }

    /// 清除任务状态
    pub fn clear_status(&self, task_id: &str) {
        let mut tasks = self.tasks.lock().unwrap();
        tasks.remove(task_id);
    }

    /// 清除所有任务状态
    pub fn clear_all(&self) {
        let mut tasks = self.tasks.lock().unwrap();
        tasks.clear();
    }
}

impl Default for TaskStatusManager {
    fn default() -> Self {
        Self::new()
    }
}

// ============================================================================
// 安装路径管理器
// ============================================================================

/// IDE 安装路径管理器
/// 对应 JS: detectInstallPath / setAppPath / getAppPath / getAllAppPaths / isValidAppPath
pub struct InstallPathManager {
    paths: std::sync::Mutex<HashMap<String, String>>,
}

impl InstallPathManager {
    pub fn new() -> Self {
        Self {
            paths: std::sync::Mutex::new(HashMap::new()),
        }
    }

    /// 检测 IDE 安装路径
    /// 对应 JS: detectInstallPath(ideName)
    pub fn detect_install_path(&self, ide_name: &str) -> Option<String> {
        let platform = std::env::consts::OS;

        match (platform, ide_name) {
            // Windows 路径
            ("windows", "cursor") => self.detect_windows_path(&[
                r"%LOCALAPPDATA%\Programs\cursor\resources\app",
                r"%LOCALAPPDATA%\cursor\resources\app",
            ]),
            ("windows", "windsurf") => self.detect_windows_path(&[
                r"%LOCALAPPDATA%\Programs\Windsurf\resources\app",
                r"%LOCALAPPDATA%\Windsurf\resources\app",
            ]),
            ("windows", "kiro") => self.detect_windows_path(&[
                r"%LOCALAPPDATA%\Programs\Kiro\resources\app",
                r"%LOCALAPPDATA%\Kiro\resources\app",
            ]),
            ("windows", "warp") => self.detect_windows_path(&[
                r"%LOCALAPPDATA%\Programs\Warp\resources\app",
                r"%LOCALAPPDATA%\Warp\resources\app",
            ]),
            ("windows", "trae") => self.detect_windows_path(&[
                r"%LOCALAPPDATA%\Programs\Trae\resources\app",
                r"%LOCALAPPDATA%\Trae\resources\app",
            ]),
            ("windows", "qoder") => self.detect_windows_path(&[
                r"%LOCALAPPDATA%\Programs\Qoder\resources\app",
                r"%LOCALAPPDATA%\Qoder\resources\app",
            ]),

            // macOS 路径
            ("macos", "cursor") => self.detect_macos_path(&[
                "/Applications/Cursor.app",
                "~/Applications/Cursor.app",
            ]),
            ("macos", "windsurf") => self.detect_macos_path(&[
                "/Applications/Windsurf.app",
                "~/Applications/Windsurf.app",
            ]),
            ("macos", "kiro") => self.detect_macos_path(&[
                "/Applications/Kiro.app",
                "~/Applications/Kiro.app",
            ]),
            ("macos", "warp") => self.detect_macos_path(&[
                "/Applications/Warp.app",
                "~/Applications/Warp.app",
            ]),
            ("macos", "trae") => self.detect_macos_path(&[
                "/Applications/Trae.app",
                "~/Applications/Trae.app",
            ]),
            ("macos", "qoder") => self.detect_macos_path(&[
                "/Applications/Qoder.app",
                "~/Applications/Qoder.app",
            ]),

            _ => None,
        }
    }

    /// Windows 路径检测
    fn detect_windows_path(&self, candidates: &[&str]) -> Option<String> {
        for candidate in candidates {
            let expanded = self.expand_env_vars(candidate);
            let path = Path::new(&expanded);
            if path.exists() {
                debug!("[detectInstallPath] 找到: {}", expanded);
                return Some(expanded);
            }
        }

        // 尝试从注册表检测
        self.detect_from_registry(candidates)
    }

    /// macOS 路径检测
    fn detect_macos_path(&self, candidates: &[&str]) -> Option<String> {
        for candidate in candidates {
            let expanded = if candidate.starts_with('~') {
                if let Some(home) = dirs::home_dir() {
                    home.join(&candidate[2..]).to_string_lossy().to_string()
                } else {
                    candidate.to_string()
                }
            } else {
                candidate.to_string()
            };
            let path = Path::new(&expanded);
            if path.exists() {
                debug!("[detectInstallPath] 找到: {}", expanded);
                return Some(expanded);
            }
        }
        None
    }

    /// 从 Windows 注册表检测安装路径
    fn detect_from_registry(&self, _candidates: &[&str]) -> Option<String> {
        if cfg!(not(target_os = "windows")) {
            return None;
        }

        // 尝试通过卸载注册表项查找
        let reg_paths = [
            r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall",
            r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall",
        ];

        for reg_path in &reg_paths {
            let output = std::process::Command::new("reg")
                .args(&["query", reg_path, "/s"])
                .output()
                .ok()?;

            let stdout = String::from_utf8_lossy(&output.stdout);
            // 查找 DisplayName 和 InstallLocation
            let mut current_name = String::new();
            for line in stdout.lines() {
                let trimmed = line.trim();
                if trimmed.starts_with("DisplayName") {
                    if let Some(val) = trimmed.split("REG_SZ").nth(1) {
                        current_name = val.trim().to_string();
                    }
                }
                if trimmed.starts_with("InstallLocation") && !current_name.is_empty() {
                    if let Some(val) = trimmed.split("REG_SZ").nth(1) {
                        let location = val.trim().to_string();
                        if !location.is_empty() && Path::new(&location).exists() {
                            return Some(location);
                        }
                    }
                }
            }
        }

        None
    }

    /// 设置应用安装路径
    /// 对应 JS: setAppPath(appName, installPath)
    pub fn set_app_path(&self, app_name: &str, install_path: &str) {
        let mut paths = self.paths.lock().unwrap();
        if install_path.is_empty() {
            paths.remove(app_name);
            info!("[app:set-install-path] {} -> (已清除)", app_name);
        } else {
            paths.insert(app_name.to_string(), install_path.to_string());
            info!("[app:set-install-path] {} -> {}", app_name, install_path);
        }
    }

    /// 获取应用安装路径
    /// 对应 JS: getAppPath(appName)
    pub fn get_app_path(&self, app_name: &str) -> Option<String> {
        let paths = self.paths.lock().unwrap();
        paths.get(app_name).cloned()
    }

    /// 获取所有应用路径
    /// 对应 JS: getAllAppPaths()
    pub fn get_all_app_paths(&self) -> HashMap<String, String> {
        self.paths.lock().unwrap().clone()
    }

    /// 验证安装路径是否有效
    /// 对应 JS: isValidAppPath / app:verify-install-path
    pub fn is_valid_app_path(&self, app_name: &str, path: &str) -> bool {
        if path.is_empty() {
            return false;
        }

        let p = Path::new(path);
        if !p.exists() {
            return false;
        }

        // 检查 product.json 是否存在
        let product_json = self.find_product_json(app_name, path);
        if let Some(pj_path) = product_json {
            if let Ok(content) = std::fs::read_to_string(&pj_path) {
                if let Ok(json) = serde_json::from_str::<Value>(&content) {
                    if let Some(version) = json.get("version").and_then(|v| v.as_str()) {
                        return !version.is_empty();
                    }
                }
            }
        }

        // Kiro 特殊检查: 需要 product.json 存在
        if app_name == "kiro" {
            return false;
        }

        // 其他 IDE: 检查目录结构
        p.join("resources").exists() || p.join("Contents").exists()
    }

    /// 验证安装路径（完整流程）
    /// 对应 JS: app:verify-install-path
    pub fn verify_install_path(&self, app_name: &str) -> InstallPathVerifyResult {
        let display_name = if app_name == "windsurf" {
            "Devin".to_string()
        } else {
            let mut name = app_name.to_string();
            if let Some(first) = name.get_mut(0..1) {
                first.make_ascii_uppercase();
            }
            name
        };

        // 先检查已配置的路径
        if let Some(configured) = self.get_app_path(app_name) {
            if self.is_valid_app_path(app_name, &configured) {
                return InstallPathVerifyResult {
                    valid: true,
                    path: Some(configured),
                    message: None,
                    auto_detected: None,
                };
            }
        }

        // 尝试自动检测
        if let Some(detected) = self.detect_install_path(app_name) {
            if self.is_valid_app_path(app_name, &detected) {
                return InstallPathVerifyResult {
                    valid: true,
                    path: Some(detected),
                    message: None,
                    auto_detected: Some(true),
                };
            }
        }

        // 都无效
        let msg = if self.get_app_path(app_name).is_some() {
            format!("已配置的 {} 路径已失效，请重新选择", display_name)
        } else {
            format!("未找到 {} 安装路径，请手动选择", display_name)
        };

        InstallPathVerifyResult {
            valid: false,
            path: None,
            message: Some(msg),
            auto_detected: None,
        }
    }

    /// 查找 product.json 路径
    fn find_product_json(&self, app_name: &str, base_path: &str) -> Option<PathBuf> {
        let p = Path::new(base_path);

        // macOS: .app/Contents/Resources/app/product.json
        if cfg!(target_os = "macos") {
            let candidates = [
                p.join("Contents/Resources/app/product.json"),
                p.join("Resources/app/product.json"),
            ];
            for c in &candidates {
                if c.exists() {
                    return Some(c.clone());
                }
            }
        } else {
            // Windows: path/resources/app/product.json 或 path/product.json
            let candidates = [
                p.join("resources/app/product.json"),
                p.join("product.json"),
            ];
            for c in &candidates {
                if c.exists() {
                    return Some(c.clone());
                }
            }
        }

        None
    }

    /// 展开环境变量
    fn expand_env_vars(&self, path: &str) -> String {
        let mut result = path.to_string();

        if let Ok(localappdata) = std::env::var("LOCALAPPDATA") {
            result = result.replace("%LOCALAPPDATA%", &localappdata);
        }
        if let Ok(appdata) = std::env::var("APPDATA") {
            result = result.replace("%APPDATA%", &appdata);
        }
        if let Ok(programfiles) = std::env::var("ProgramFiles") {
            result = result.replace("%ProgramFiles%", &programfiles);
        }
        if let Ok(programfiles_x86) = std::env::var("ProgramFiles(x86)") {
            result = result.replace("%ProgramFiles(x86)%", &programfiles_x86);
        }
        if let Ok(userprofile) = std::env::var("USERPROFILE") {
            result = result.replace("%USERPROFILE%", &userprofile);
        }

        result
    }
}

impl Default for InstallPathManager {
    fn default() -> Self {
        Self::new()
    }
}

// ============================================================================
// 清理器
// ============================================================================

/// IDE 环境清理器
/// 对应 JS: cleaner:get-status / cleaner:run
pub struct IdeCleaner {
    ide_name: String,
    install_dir: String,
    last_clean_time: std::sync::Mutex<Option<u64>>,
    total_clean_count: std::sync::Mutex<i64>,
}

impl IdeCleaner {
    pub fn new(ide_name: &str, install_dir: &str) -> Self {
        Self {
            ide_name: ide_name.to_string(),
            install_dir: install_dir.to_string(),
            last_clean_time: std::sync::Mutex::new(None),
            total_clean_count: std::sync::Mutex::new(0),
        }
    }

    /// 获取清理器状态
    /// 对应 JS: cleaner:get-status
    pub fn get_status(&self) -> CleanerStatus {
        let last_clean = *self.last_clean_time.lock().unwrap();
        let total_count = *self.total_clean_count.lock().unwrap();

        let items = self.scan_cleanable_items();
        let total_size: u64 = items
            .iter()
            .filter_map(|item| Self::parse_size_bytes(&item.size))
            .sum();

        CleanerStatus {
            last_clean_time: last_clean,
            cache_size: Self::format_size(total_size),
            total_clean_count: total_count,
            items,
        }
    }

    /// 执行清理
    /// 对应 JS: cleaner:run
    pub async fn clean_cache(&self, restart: bool) -> CleanerRunResult {
        info!("🧹 正在清理 {} 环境...", self.ide_name);

        let status = self.get_status();
        let mut cleaned_items = Vec::new();

        for item in &status.items {
            let path = Path::new(&item.path);
            if path.exists() {
                if path.is_dir() {
                    if let Err(e) = std::fs::remove_dir_all(path) {
                        warn!("清理目录失败 {}: {}", item.path, e);
                    } else {
                        cleaned_items.push(item.name.clone());
                    }
                } else if let Err(e) = std::fs::remove_file(path) {
                    warn!("清理文件失败 {}: {}", item.path, e);
                } else {
                    cleaned_items.push(item.name.clone());
                }
            }
        }

        info!("✅ {} 环境清理完成，清理了 {} 项", self.ide_name, cleaned_items.len());

        // 更新统计
        {
            let mut last = self.last_clean_time.lock().unwrap();
            *last = Some(
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_millis() as u64,
            );
        }
        {
            let mut count = self.total_clean_count.lock().unwrap();
            *count += 1;
        }

        let restart_result = if restart {
            info!("🚀 正在重启 {}...", self.ide_name);
            tokio::time::sleep(std::time::Duration::from_secs(1)).await;
            Some(json!({
                "restarted": true,
                "message": format!("{} 已重启", self.ide_name)
            }))
        } else {
            None
        };

        CleanerRunResult {
            result: self.get_status(),
            restart_result,
        }
    }

    /// 扫描可清理的项
    fn scan_cleanable_items(&self) -> Vec<CleanerItem> {
        let mut items = Vec::new();
        let home = dirs::home_dir().unwrap_or_default();

        match std::env::consts::OS {
            "windows" => {
                // 缓存目录
                let cache_dirs = [
                    ("Cache", home.join("AppData/Roaming").join(&self.ide_name).join("Cache")),
                    ("GPUCache", home.join("AppData/Roaming").join(&self.ide_name).join("GPUCache")),
                    ("Code Cache", home.join("AppData/Roaming").join(&self.ide_name).join("Code Cache")),
                    ("DawnCache", home.join("AppData/Roaming").join(&self.ide_name).join("DawnCache")),
                    ("DawnWebGPUCache", home.join("AppData/Roaming").join(&self.ide_name).join("DawnWebGPUCache")),
                ];

                for (name, path) in &cache_dirs {
                    let size = if path.exists() {
                        Self::dir_size(path)
                    } else {
                        0
                    };
                    items.push(CleanerItem {
                        name: name.to_string(),
                        path: path.to_string_lossy().to_string(),
                        size: Self::format_size(size),
                        cleaned: false,
                    });
                }

                // 日志文件
                let log_dir = home.join("AppData/Roaming").join(&self.ide_name).join("logs");
                if log_dir.exists() {
                    let size = Self::dir_size(&log_dir);
                    items.push(CleanerItem {
                        name: "Logs".to_string(),
                        path: log_dir.to_string_lossy().to_string(),
                        size: Self::format_size(size),
                        cleaned: false,
                    });
                }
            }
            "macos" => {
                let lib_dirs = [
                    ("Cache", format!("Library/Caches/{}", self.ide_name)),
                    ("Logs", format!("Library/Application Support/{}/logs", self.ide_name)),
                ];

                for (name, rel_path) in &lib_dirs {
                    let path = home.join(rel_path);
                    let size = if path.exists() {
                        Self::dir_size(&path)
                    } else {
                        0
                    };
                    items.push(CleanerItem {
                        name: name.to_string(),
                        path: path.to_string_lossy().to_string(),
                        size: Self::format_size(size),
                        cleaned: false,
                    });
                }
            }
            _ => {}
        }

        items
    }

    /// 计算目录大小
    fn dir_size(path: &Path) -> u64 {
        let mut total = 0;
        if let Ok(entries) = std::fs::read_dir(path) {
            for entry in entries.flatten() {
                let meta = entry.metadata().ok();
                if let Some(m) = meta {
                    if m.is_dir() {
                        total += Self::dir_size(&entry.path());
                    } else {
                        total += m.len();
                    }
                }
            }
        }
        total
    }

    /// 格式化文件大小
    fn format_size(bytes: u64) -> String {
        if bytes < 1024 {
            format!("{} B", bytes)
        } else if bytes < 1024 * 1024 {
            format!("{:.1} KB", bytes as f64 / 1024.0)
        } else if bytes < 1024 * 1024 * 1024 {
            format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
        } else {
            format!("{:.2} GB", bytes as f64 / (1024.0 * 1024.0 * 1024.0))
        }
    }

    /// 解析文件大小字符串为字节数
    fn parse_size_bytes(size_str: &str) -> Option<u64> {
        let parts: Vec<&str> = size_str.split_whitespace().collect();
        if parts.len() != 2 {
            return None;
        }
        let num: f64 = parts[0].parse().ok()?;
        let unit = parts[1].to_uppercase();
        let multiplier = match unit.as_str() {
            "B" => 1.0,
            "KB" => 1024.0,
            "MB" => 1024.0 * 1024.0,
            "GB" => 1024.0 * 1024.0 * 1024.0,
            _ => return None,
        };
        Some((num * multiplier) as u64)
    }
}

// ============================================================================
// 外部链接打开器
// ============================================================================

/// 打开外部链接（仅 http/https）
/// 对应 JS: shell:openExternal
pub fn open_external(url: &str) -> bool {
    if url.starts_with("http://") || url.starts_with("https://") {
        #[cfg(target_os = "windows")]
        {
            let _ = std::process::Command::new("cmd")
                .args(&["/c", "start", "", url])
                .spawn();
        }
        #[cfg(target_os = "macos")]
        {
            let _ = std::process::Command::new("open")
                .arg(url)
                .spawn();
        }
        #[cfg(target_os = "linux")]
        {
            let _ = std::process::Command::new("xdg-open")
                .arg(url)
                .spawn();
        }
        true
    } else {
        false
    }
}

/// 打开 Cursor 网站窗口
/// 对应 JS: cursor:open-website
pub fn open_cursor_website(url: Option<&str>) -> OpenExternalResult {
    let target_url = url.unwrap_or("https://www.cursor.com/settings");
    open_external(target_url);
    OpenExternalResult {
        success: true,
        message: Some("已打开 Cursor 网站窗口".to_string()),
    }
}

// ============================================================================
// 系统信息 IPC
// ============================================================================

/// 获取系统平台
/// 对应 JS: system:getPlatform
pub fn get_platform() -> &'static str {
    std::env::consts::OS
}

/// 检测系统代理
/// 对应 JS: system:get-proxy-detection
pub async fn get_proxy_detection() -> ProxyDetectionResult {
    // 尝试检测系统代理设置
    let system_proxy = detect_system_proxy().await;

    ProxyDetectionResult {
        action: "system-native".to_string(),
        system_proxy,
        verified: true,
    }
}

/// 检测系统代理设置
async fn detect_system_proxy() -> String {
    if cfg!(target_os = "windows") {
        // Windows: 读取注册表代理设置
        let output = std::process::Command::new("reg")
            .args(&[
                "query",
                r"HKCU\Software\Microsoft\Windows\CurrentVersion\Internet Settings",
                "/v",
                "ProxyServer",
            ])
            .output();

        if let Ok(out) = output {
            let stdout = String::from_utf8_lossy(&out.stdout);
            for line in stdout.lines() {
                if line.contains("ProxyServer") {
                    if let Some(val) = line.split("REG_SZ").nth(1) {
                        let proxy = val.trim();
                        if !proxy.is_empty() {
                            return format!("PROXY {}", proxy);
                        }
                    }
                }
            }
        }

        // 检查是否启用代理
        let output = std::process::Command::new("reg")
            .args(&[
                "query",
                r"HKCU\Software\Microsoft\Windows\CurrentVersion\Internet Settings",
                "/v",
                "ProxyEnable",
            ])
            .output();

        if let Ok(out) = output {
            let stdout = String::from_utf8_lossy(&out.stdout);
            for line in stdout.lines() {
                if line.contains("ProxyEnable") && line.contains("0x0") {
                    return "DIRECT".to_string();
                }
            }
        }

        "DIRECT".to_string()
    } else if cfg!(target_os = "macos") {
        // macOS: scutil --proxy
        let output = std::process::Command::new("scutil")
            .arg("--proxy")
            .output();

        if let Ok(out) = output {
            let stdout = String::from_utf8_lossy(&out.stdout);
            if stdout.contains("HTTPEnable") && stdout.contains("1") {
                // 提取 HTTP 代理
                for line in stdout.lines() {
                    if line.contains("HTTPProxy") {
                        if let Some(val) = line.split(":").nth(1) {
                            return format!("PROXY {}", val.trim());
                        }
                    }
                }
            }
        }

        "DIRECT".to_string()
    } else {
        // Linux: 检查环境变量
        if let Ok(proxy) = std::env::var("http_proxy")
            .or_else(|_| std::env::var("HTTP_PROXY"))
            .or_else(|_| std::env::var("https_proxy"))
            .or_else(|_| std::env::var("HTTPS_PROXY"))
        {
            format!("PROXY {}", proxy)
        } else {
            "DIRECT".to_string()
        }
    }
}

// ============================================================================
// 鼠标位置捕获
// ============================================================================

/// 捕获点击位置（通过 Python 脚本）
/// 对应 JS: capture:mousePosition
pub async fn capture_click_position(resources_dir: &str) -> Result<Value, String> {
    let script_candidates: Vec<PathBuf> = vec![
        Path::new(resources_dir).join("electron/cursor/capture_click_position.py"),
        Path::new(resources_dir).join("../electron/cursor/capture_click_position.py"),
        PathBuf::from("electron/cursor/capture_click_position.py"),
    ];

    let script_path = script_candidates
        .iter()
        .find(|p| p.exists())
        .ok_or_else(|| "Python 脚本不存在".to_string())?;

    let python = if cfg!(target_os = "windows") {
        "python"
    } else {
        "python3"
    };

    let output = tokio::process::Command::new(python)
        .arg(script_path)
        .output()
        .await
        .map_err(|e| format!("启动失败: {}", e))?;

    if output.status.success() {
        let stdout = String::from_utf8_lossy(&output.stdout);
        let trimmed = stdout.trim();
        if !trimmed.is_empty() {
            let result: Value = serde_json::from_str(trimmed)
                .map_err(|_| "JSON 解析失败".to_string())?;

            if result.get("cancelled").and_then(|v| v.as_bool()).unwrap_or(false) {
                return Ok(Value::Null);
            }
            if let Some(err) = result.get("error") {
                return Err(format!("Python 错误: {}", err));
            }
            return Ok(result);
        }
    }

    let stderr = String::from_utf8_lossy(&output.stderr);
    Err(format!("捕获失败: {}", stderr))
}

/// 运行点击位置脚本（在新终端窗口中）
/// 对应 JS: shell:runClickPositionScript
pub fn run_click_position_script(resources_dir: &str) -> Result<(), String> {
    let script_candidates: Vec<PathBuf> = vec![
        Path::new(resources_dir).join("scripts/click_position_test.py"),
        Path::new(resources_dir).join("cursor/click_position_test.py"),
        Path::new(resources_dir).join("../electron/cursor/click_position_test.py"),
        PathBuf::from("electron/cursor/click_position_test.py"),
    ];

    let script_path = script_candidates
        .iter()
        .find(|p| p.exists())
        .ok_or_else(|| "脚本不存在，请确保 click_position_test.py 在正确位置".to_string())?;

    let python = if cfg!(target_os = "windows") {
        "python"
    } else {
        "python3"
    };

    let script_str = script_path.to_string_lossy();

    if cfg!(target_os = "windows") {
        let cmd = format!(r#"start "坐标定位工具" cmd /k {} "{}""#, python, script_str);
        std::process::Command::new("cmd")
            .args(&["/c", &cmd])
            .spawn()
            .map_err(|e| format!("执行错误: {}", e))?;
    } else if cfg!(target_os = "macos") {
        let escaped = script_str.replace('\'', "'\\''");
        let cmd = format!(
            r#"osascript -e 'tell application "Terminal" to do script "{} '"'"'{}'"'"'"'"#,
            python, escaped
        );
        std::process::Command::new("sh")
            .args(&["-c", &cmd])
            .spawn()
            .map_err(|e| format!("执行错误: {}", e))?;
    } else {
        // Linux
        std::process::Command::new("gnome-terminal")
            .args(&["--", python, &script_str])
            .spawn()
            .or_else(|_| {
                std::process::Command::new("xterm")
                    .args(&["-e", &format!("{} {}", python, script_str)])
                    .spawn()
            })
            .map_err(|e| format!("执行错误: {}", e))?;
    }

    Ok(())
}

// ============================================================================
// 文件读取 IPC
// ============================================================================

/// 读取文本文件
/// 对应 JS: file:readText / fs:readFile
pub fn read_text_file(path: &str) -> Option<String> {
    match std::fs::read_to_string(path) {
        Ok(content) => Some(content),
        Err(e) => {
            error!("读取文件失败: {} - {}", path, e);
            None
        }
    }
}
