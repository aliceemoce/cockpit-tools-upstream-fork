// nirvana_switch_logs.rs — 换号会话日志 / 诊断模块
// 移植自 main_restored.js 换号日志管理器 (SwitchLogger 类)
// 功能: 会话日志记录 / 日志导出 / 诊断信息收集 / 清理器状态

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use tracing::{debug, info, warn, error};

// ============================================================================
// 类型定义
// ============================================================================

/// 日志级别
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum LogLevel {
    Info,
    Warn,
    Error,
    Debug,
    User,
    System,
}

impl LogLevel {
    pub fn as_str(&self) -> &'static str {
        match self {
            LogLevel::Info => "INFO",
            LogLevel::Warn => "WARN",
            LogLevel::Error => "ERROR",
            LogLevel::Debug => "DEBUG",
            LogLevel::User => "USER",
            LogLevel::System => "SYSTEM",
        }
    }

    pub fn from_str(s: &str) -> Self {
        match s.to_uppercase().as_str() {
            "INFO" => LogLevel::Info,
            "WARN" | "WARNING" => LogLevel::Warn,
            "ERROR" => LogLevel::Error,
            "DEBUG" => LogLevel::Debug,
            "USER" => LogLevel::User,
            "SYSTEM" => LogLevel::System,
            _ => LogLevel::Info,
        }
    }
}

/// 日志条目
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LogEntry {
    pub timestamp: u64,
    pub level: String,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub details: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
}

/// 换号会话
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SwitchSession {
    pub id: String,
    pub start_time: u64,
    pub end_time: Option<u64>,
    pub ide_name: String,
    pub from_email: Option<String>,
    pub to_email: Option<String>,
    pub status: SessionStatus,
    pub logs: Vec<LogEntry>,
    pub error: Option<String>,
}

/// 会话状态
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum SessionStatus {
    Running,
    Success,
    Failed,
    Cancelled,
}

/// 诊断信息
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiagnosticInfo {
    pub platform: String,
    pub os_version: String,
    pub app_version: String,
    pub electron_version: String,
    pub node_version: String,
    pub export_time: String,
    pub system_info: SystemDiagnosticInfo,
    pub ide_info: Vec<IdeDiagnosticInfo>,
    pub network_info: NetworkDiagnosticInfo,
}

/// 系统诊断信息
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SystemDiagnosticInfo {
    pub hostname: String,
    pub username: String,
    pub home_dir: String,
    pub temp_dir: String,
    pub total_memory: u64,
    pub free_memory: u64,
    pub cpu_count: usize,
    pub cpu_model: String,
    pub uptime_secs: u64,
}

/// IDE 诊断信息
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IdeDiagnosticInfo {
    pub name: String,
    pub install_path: Option<String>,
    pub version: Option<String>,
    pub data_dir: Option<String>,
    pub is_running: bool,
    pub pid: Option<u32>,
}

/// 网络诊断信息
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NetworkDiagnosticInfo {
    pub proxy_config: String,
    pub public_ip: Option<String>,
    pub dns_servers: Vec<String>,
    pub connectivity: bool,
}

// ============================================================================
// 换号日志管理器
// ============================================================================

/// 换号会话日志管理器
/// 对应 JS: SwitchLogger 类 (全局变量 k)
pub struct SwitchLogger {
    /// 当前会话
    current_session: std::sync::Mutex<Option<SwitchSession>>,
    /// 历史会话（保留最近 N 个）
    session_history: std::sync::Mutex<VecDeque<SwitchSession>>,
    /// 最大历史会话数
    max_history: usize,
}

impl SwitchLogger {
    pub fn new() -> Self {
        Self {
            current_session: std::sync::Mutex::new(None),
            session_history: std::sync::Mutex::new(VecDeque::new()),
            max_history: 50,
        }
    }

    /// 开始新会话
    /// 对应 JS: k.startSession()
    pub fn start_session(&self) -> String {
        let session_id = format!(
            "session-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_millis()
        );

        let session = SwitchSession {
            id: session_id.clone(),
            start_time: current_timestamp_ms(),
            end_time: None,
            ide_name: String::new(),
            from_email: None,
            to_email: None,
            status: SessionStatus::Running,
            logs: Vec::new(),
            error: None,
        };

        let mut current = self.current_session.lock().unwrap();
        // 将旧会话移入历史
        if let Some(old_session) = current.take() {
            self.archive_session(old_session);
        }
        *current = Some(session);

        info!("[SwitchLogger] 开始新会话: {}", session_id);
        session_id
    }

    /// 结束当前会话
    pub fn end_session(&self, success: bool) {
        let mut current = self.current_session.lock().unwrap();
        if let Some(ref mut session) = *current {
            session.end_time = Some(current_timestamp_ms());
            session.status = if success {
                SessionStatus::Success
            } else {
                SessionStatus::Failed
            };
            info!(
                "[SwitchLogger] 会话 {} 结束: {:?}",
                session.id, session.status
            );
        }
    }

    /// 记录用户操作日志
    /// 对应 JS: k.user(message)
    pub fn user(&self, message: &str) {
        self.log(LogLevel::User, message, None);
    }

    /// 记录系统日志
    /// 对应 JS: k.system(message)
    pub fn system(&self, message: &str) {
        self.log(LogLevel::System, message, None);
    }

    /// 记录信息日志
    pub fn info(&self, message: &str) {
        self.log(LogLevel::Info, message, None);
    }

    /// 记录警告日志
    pub fn warn(&self, message: &str) {
        self.log(LogLevel::Warn, message, None);
    }

    /// 记录错误日志
    pub fn error(&self, message: &str, details: Option<&str>) {
        self.log(LogLevel::Error, message, details);
    }

    /// 记录调试日志
    pub fn debug(&self, message: &str) {
        self.log(LogLevel::Debug, message, None);
    }

    /// 通用日志记录
    fn log(&self, level: LogLevel, message: &str, details: Option<&str>) {
        let entry = LogEntry {
            timestamp: current_timestamp_ms(),
            level: level.as_str().to_string(),
            message: message.to_string(),
            details: details.map(|s| s.to_string()),
            session_id: self.current_session.lock().unwrap().as_ref().map(|s| s.id.clone()),
        };

        let mut current = self.current_session.lock().unwrap();
        if let Some(ref mut session) = *current {
            session.logs.push(entry);
        }

        match level {
            LogLevel::Error => tracing::error!("[SwitchLog] {}", message),
            LogLevel::Warn => tracing::warn!("[SwitchLog] {}", message),
            LogLevel::Debug => tracing::debug!("[SwitchLog] {}", message),
            _ => tracing::info!("[SwitchLog] {}", message),
        }
    }

    /// 设置当前会话的 IDE 名称
    pub fn set_ide_name(&self, name: &str) {
        let mut current = self.current_session.lock().unwrap();
        if let Some(ref mut session) = *current {
            session.ide_name = name.to_string();
        }
    }

    /// 设置换号的源/目标邮箱
    pub fn set_switch_emails(&self, from: Option<&str>, to: Option<&str>) {
        let mut current = self.current_session.lock().unwrap();
        if let Some(ref mut session) = *current {
            session.from_email = from.map(|s| s.to_string());
            session.to_email = to.map(|s| s.to_string());
        }
    }

    /// 标记会话错误
    pub fn set_error(&self, error: &str) {
        let mut current = self.current_session.lock().unwrap();
        if let Some(ref mut session) = *current {
            session.error = Some(error.to_string());
            session.status = SessionStatus::Failed;
        }
    }

    /// 获取会话日志
    /// 对应 JS: k.getSessionLogs(clear)
    pub fn get_session_logs(&self, clear: bool) -> Vec<LogEntry> {
        let mut current = self.current_session.lock().unwrap();
        if let Some(ref session) = *current {
            let logs = session.logs.clone();
            if clear {
                // 不清空当前会话，只返回副本
            }
            logs
        } else {
            Vec::new()
        }
    }

    /// 获取所有历史会话
    pub fn get_all_sessions(&self) -> Vec<SwitchSession> {
        let history = self.session_history.lock().unwrap();
        history.iter().cloned().collect()
    }

    /// 获取当前会话
    pub fn get_current_session(&self) -> Option<SwitchSession> {
        self.current_session.lock().unwrap().clone()
    }

    /// 归档会话到历史
    fn archive_session(&self, session: SwitchSession) {
        let mut history = self.session_history.lock().unwrap();
        history.push_back(session);
        while history.len() > self.max_history {
            history.pop_front();
        }
    }

    /// 清除所有历史
    pub fn clear_history(&self) {
        let mut history = self.session_history.lock().unwrap();
        history.clear();
    }

    /// 获取统计信息
    pub fn get_stats(&self) -> SwitchLoggerStats {
        let history = self.session_history.lock().unwrap();
        let total = history.len();
        let success = history
            .iter()
            .filter(|s| s.status == SessionStatus::Success)
            .count();
        let failed = history
            .iter()
            .filter(|s| s.status == SessionStatus::Failed)
            .count();
        let cancelled = history
            .iter()
            .filter(|s| s.status == SessionStatus::Cancelled)
            .count();

        let avg_duration = if total > 0 {
            let total_ms: u64 = history
                .iter()
                .filter_map(|s| {
                    s.end_time.map(|end| end - s.start_time)
                })
                .sum();
            let count = history
                .iter()
                .filter(|s| s.end_time.is_some())
                .count();
            if count > 0 {
                total_ms / count as u64
            } else {
                0
            }
        } else {
            0
        };

        SwitchLoggerStats {
            total_sessions: total,
            success_count: success,
            failed_count: failed,
            cancelled_count: cancelled,
            avg_duration_ms: avg_duration,
        }
    }
}

impl Default for SwitchLogger {
    fn default() -> Self {
        Self::new()
    }
}

/// 日志统计
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SwitchLoggerStats {
    pub total_sessions: usize,
    pub success_count: usize,
    pub failed_count: usize,
    pub cancelled_count: usize,
    pub avg_duration_ms: u64,
}

// ============================================================================
// 诊断信息收集器
// ============================================================================

/// 诊断信息收集器
/// 对应 JS: switch-logs:export 中的诊断信息收集逻辑
pub struct DiagnosticCollector;

impl DiagnosticCollector {
    /// 收集完整诊断信息
    pub async fn collect() -> DiagnosticInfo {
        let system_info = Self::collect_system_info();
        let ide_info = Self::collect_ide_info();
        let network_info = Self::collect_network_info().await;

        DiagnosticInfo {
            platform: std::env::consts::OS.to_string(),
            os_version: Self::get_os_version(),
            app_version: env!("CARGO_PKG_VERSION").to_string(),
            electron_version: String::new(), // Tauri 没有 Electron
            node_version: String::new(),     // Tauri 没有 Node
            export_time: chrono::Local::now()
                .format("%Y/%m/%d %H:%M:%S")
                .to_string(),
            system_info,
            ide_info,
            network_info,
        }
    }

    /// 收集系统信息
    fn collect_system_info() -> SystemDiagnosticInfo {
        let hostname = if cfg!(target_os = "windows") {
            std::env::var("COMPUTERNAME").unwrap_or_else(|_| "unknown".to_string())
        } else {
            std::env::var("HOSTNAME").unwrap_or_else(|_| "unknown".to_string())
        };

        let username = std::env::var("USERNAME")
            .or_else(|_| std::env::var("USER"))
            .unwrap_or_else(|_| "unknown".to_string());

        let home_dir = dirs::home_dir()
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_else(|| "unknown".to_string());

        let temp_dir = std::env::temp_dir()
            .to_string_lossy()
            .to_string();

        // 内存信息
        let (total_memory, free_memory) = Self::get_memory_info();

        // CPU 信息
        let (cpu_count, cpu_model) = Self::get_cpu_info();

        // 系统运行时间
        let uptime_secs = Self::get_uptime();

        SystemDiagnosticInfo {
            hostname,
            username,
            home_dir,
            temp_dir,
            total_memory,
            free_memory,
            cpu_count,
            cpu_model,
            uptime_secs,
        }
    }

    /// 收集 IDE 信息
    fn collect_ide_info() -> Vec<IdeDiagnosticInfo> {
        let ides = vec!["cursor", "windsurf", "kiro", "warp", "trae", "qoder"];
        let mut results = Vec::new();

        for ide in ides {
            let is_running = Self::is_ide_running(ide);
            let pid = if is_running {
                Self::get_ide_pid(ide)
            } else {
                None
            };

            results.push(IdeDiagnosticInfo {
                name: ide.to_string(),
                install_path: Self::find_ide_install_path(ide),
                version: Self::get_ide_version(ide),
                data_dir: Self::get_ide_data_dir(ide),
                is_running,
                pid,
            });
        }

        results
    }

    /// 收集网络信息
    async fn collect_network_info() -> NetworkDiagnosticInfo {
        let proxy_config = Self::get_proxy_config();
        let public_ip = Self::get_public_ip().await;
        let dns_servers = Self::get_dns_servers();
        let connectivity = Self::check_connectivity().await;

        NetworkDiagnosticInfo {
            proxy_config,
            public_ip,
            dns_servers,
            connectivity,
        }
    }

    /// 获取操作系统版本
    fn get_os_version() -> String {
        if cfg!(target_os = "windows") {
            if let Ok(output) = std::process::Command::new("ver")
                .output()
            {
                let ver = String::from_utf8_lossy(&output.stdout).trim().to_string();
                if !ver.is_empty() {
                    return ver;
                }
            }
            // 回退: 读取注册表
            if let Ok(output) = std::process::Command::new("reg")
                .args(&[
                    "query",
                    r"HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion",
                    "/v",
                    "DisplayVersion",
                ])
                .output()
            {
                let stdout = String::from_utf8_lossy(&output.stdout);
                for line in stdout.lines() {
                    if line.contains("DisplayVersion") {
                        if let Some(val) = line.split("REG_SZ").nth(1) {
                            return val.trim().to_string();
                        }
                    }
                }
            }
            "Windows (unknown version)".to_string()
        } else if cfg!(target_os = "macos") {
            if let Ok(output) = std::process::Command::new("sw_vers")
                .args(&["-productVersion"])
                .output()
            {
                return String::from_utf8_lossy(&output.stdout).trim().to_string();
            }
            "macOS (unknown version)".to_string()
        } else {
            if let Ok(content) = std::fs::read_to_string("/etc/os-release") {
                for line in content.lines() {
                    if line.starts_with("PRETTY_NAME=") {
                        return line
                            .trim_start_matches("PRETTY_NAME=")
                            .trim_matches('"')
                            .to_string();
                    }
                }
            }
            "Linux (unknown version)".to_string()
        }
    }

    /// 获取内存信息
    fn get_memory_info() -> (u64, u64) {
        if cfg!(target_os = "windows") {
            // 使用 systeminfo 命令
            if let Ok(output) = std::process::Command::new("wmic")
                .args(&["OS", "get", "TotalVisibleMemorySize,FreePhysicalMemory", "/Value"])
                .output()
            {
                let stdout = String::from_utf8_lossy(&output.stdout);
                let mut total = 0u64;
                let mut free = 0u64;
                for line in stdout.lines() {
                    if line.starts_with("TotalVisibleMemorySize=") {
                        total = line
                            .trim_start_matches("TotalVisibleMemorySize=")
                            .parse()
                            .unwrap_or(0);
                    }
                    if line.starts_with("FreePhysicalMemory=") {
                        free = line
                            .trim_start_matches("FreePhysicalMemory=")
                            .parse()
                            .unwrap_or(0);
                    }
                }
                return (total * 1024, free * 1024); // KB → bytes
            }
        } else if cfg!(target_os = "macos") {
            if let Ok(output) = std::process::Command::new("sysctl")
                .args(&["-n", "hw.memsize"])
                .output()
            {
                let total = String::from_utf8_lossy(&output.stdout)
                    .trim()
                    .parse()
                    .unwrap_or(0);
                // macOS 没有简单的 free memory 命令，用 vm_stat 近似
                return (total, 0);
            }
        } else {
            // Linux: /proc/meminfo
            if let Ok(content) = std::fs::read_to_string("/proc/meminfo") {
                let mut total = 0u64;
                let mut free = 0u64;
                for line in content.lines() {
                    if line.starts_with("MemTotal:") {
                        total = line
                            .split_whitespace()
                            .nth(1)
                            .and_then(|s| s.parse().ok())
                            .unwrap_or(0);
                    }
                    if line.starts_with("MemFree:") {
                        free = line
                            .split_whitespace()
                            .nth(1)
                            .and_then(|s| s.parse().ok())
                            .unwrap_or(0);
                    }
                }
                return (total * 1024, free * 1024); // KB → bytes
            }
        }
        (0, 0)
    }

    /// 获取 CPU 信息
    fn get_cpu_info() -> (usize, String) {
        let cpu_count = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1);

        let cpu_model = if cfg!(target_os = "windows") {
            if let Ok(output) = std::process::Command::new("wmic")
                .args(&["cpu", "get", "name", "/Value"])
                .output()
            {
                let stdout = String::from_utf8_lossy(&output.stdout);
                for line in stdout.lines() {
                    if line.starts_with("Name=") {
                        return (cpu_count, line.trim_start_matches("Name=").trim().to_string());
                    }
                }
            }
            "Unknown CPU".to_string()
        } else if cfg!(target_os = "macos") {
            if let Ok(output) = std::process::Command::new("sysctl")
                .args(&["-n", "machdep.cpu.brand_string"])
                .output()
            {
                String::from_utf8_lossy(&output.stdout).trim().to_string()
            } else {
                "Unknown CPU".to_string()
            }
        } else {
            if let Ok(content) = std::fs::read_to_string("/proc/cpuinfo") {
                for line in content.lines() {
                    if line.starts_with("model name") {
                        if let Some(name) = line.split(':').nth(1) {
                            return (cpu_count, name.trim().to_string());
                        }
                    }
                }
            }
            "Unknown CPU".to_string()
        };

        (cpu_count, cpu_model)
    }

    /// 获取系统运行时间（秒）
    fn get_uptime() -> u64 {
        if cfg!(target_os = "windows") {
            if let Ok(output) = std::process::Command::new("wmic")
                .args(&["os", "get", "LastBootUpTime", "/Value"])
                .output()
            {
                // 解析 WMI 时间格式
                let stdout = String::from_utf8_lossy(&output.stdout);
                for line in stdout.lines() {
                    if line.starts_with("LastBootUpTime=") {
                        // 简化处理，返回 0
                        return 0;
                    }
                }
            }
            0
        } else if cfg!(target_os = "macos") {
            if let Ok(output) = std::process::Command::new("sysctl")
                .args(&["-n", "kern.boottime"])
                .output()
            {
                // 解析 { sec = 1234567890, usec = 0 }
                let stdout = String::from_utf8_lossy(&output.stdout);
                if let Some(sec_start) = stdout.find("sec = ") {
                    let sec_str = &stdout[sec_start + 6..];
                    if let Some(sec_end) = sec_str.find(',') {
                        if let Ok(boot_time) = sec_str[..sec_end].trim().parse::<u64>() {
                            let now = std::time::SystemTime::now()
                                .duration_since(std::time::UNIX_EPOCH)
                                .unwrap_or_default()
                                .as_secs();
                            return now.saturating_sub(boot_time);
                        }
                    }
                }
            }
            0
        } else {
            // Linux: /proc/uptime
            if let Ok(content) = std::fs::read_to_string("/proc/uptime") {
                if let Some(uptime_str) = content.split_whitespace().next() {
                    if let Ok(uptime_f) = uptime_str.parse::<f64>() {
                        return uptime_f as u64;
                    }
                }
            }
            0
        }
    }

    /// 检查 IDE 是否运行
    fn is_ide_running(ide_name: &str) -> bool {
        Self::get_ide_pid(ide_name).is_some()
    }

    /// 获取 IDE 进程 PID
    fn get_ide_pid(ide_name: &str) -> Option<u32> {
        let process_name = match ide_name {
            "cursor" => {
                if cfg!(target_os = "windows") {
                    "Cursor.exe"
                } else {
                    "Cursor"
                }
            }
            "windsurf" => {
                if cfg!(target_os = "windows") {
                    "Windsurf.exe"
                } else {
                    "Windsurf"
                }
            }
            "kiro" => {
                if cfg!(target_os = "windows") {
                    "Kiro.exe"
                } else {
                    "Kiro"
                }
            }
            "warp" => {
                if cfg!(target_os = "windows") {
                    "Warp.exe"
                } else {
                    "Warp"
                }
            }
            "trae" => {
                if cfg!(target_os = "windows") {
                    "Trae.exe"
                } else {
                    "Trae"
                }
            }
            "qoder" => {
                if cfg!(target_os = "windows") {
                    "Qoder.exe"
                } else {
                    "Qoder"
                }
            }
            _ => return None,
        };

        if cfg!(target_os = "windows") {
            let output = std::process::Command::new("tasklist")
                .args(&["/FI", &format!("IMAGENAME eq {}", process_name), "/FO", "CSV", "/NH"])
                .output()
                .ok()?;
            let stdout = String::from_utf8_lossy(&output.stdout);
            for line in stdout.lines() {
                let parts: Vec<&str> = line.split(',').collect();
                if parts.len() >= 2 {
                    if let Ok(pid) = parts[1].trim_matches('"').parse::<u32>() {
                        return Some(pid);
                    }
                }
            }
        } else {
            let output = std::process::Command::new("pgrep")
                .arg("-f")
                .arg(process_name)
                .output()
                .ok()?;
            let stdout = String::from_utf8_lossy(&output.stdout);
            if let Some(pid_str) = stdout.lines().next() {
                if let Ok(pid) = pid_str.trim().parse::<u32>() {
                    return Some(pid);
                }
            }
        }

        None
    }

    /// 查找 IDE 安装路径
    fn find_ide_install_path(ide_name: &str) -> Option<String> {
        let home = dirs::home_dir()?;

        if cfg!(target_os = "windows") {
            let candidates = match ide_name {
                "cursor" => vec![
                    home.join("AppData/Local/Programs/cursor"),
                    home.join("AppData/Local/cursor"),
                ],
                "windsurf" => vec![
                    home.join("AppData/Local/Programs/Windsurf"),
                    home.join("AppData/Local/Windsurf"),
                ],
                "kiro" => vec![
                    home.join("AppData/Local/Programs/Kiro"),
                    home.join("AppData/Local/Kiro"),
                ],
                "warp" => vec![
                    home.join("AppData/Local/Programs/Warp"),
                ],
                "trae" => vec![
                    home.join("AppData/Local/Programs/Trae"),
                ],
                "qoder" => vec![
                    home.join("AppData/Local/Programs/Qoder"),
                ],
                _ => vec![],
            };

            for path in candidates {
                if path.exists() {
                    return Some(path.to_string_lossy().to_string());
                }
            }
        } else if cfg!(target_os = "macos") {
            let app_path = format!("/Applications/{}.app", match ide_name {
                "cursor" => "Cursor",
                "windsurf" => "Windsurf",
                "kiro" => "Kiro",
                "warp" => "Warp",
                "trae" => "Trae",
                "qoder" => "Qoder",
                _ => return None,
            });
            if Path::new(&app_path).exists() {
                return Some(app_path);
            }
        }

        None
    }

    /// 获取 IDE 版本
    fn get_ide_version(ide_name: &str) -> Option<String> {
        let install_path = Self::find_ide_install_path(ide_name)?;
        let product_json = Path::new(&install_path).join("resources/app/product.json");
        if product_json.exists() {
            if let Ok(content) = std::fs::read_to_string(&product_json) {
                if let Ok(json) = serde_json::from_str::<Value>(&content) {
                    return json
                        .get("version")
                        .and_then(|v| v.as_str())
                        .map(|s| s.to_string());
                }
            }
        }
        None
    }

    /// 获取 IDE 数据目录
    fn get_ide_data_dir(ide_name: &str) -> Option<String> {
        let home = dirs::home_dir()?;

        if cfg!(target_os = "windows") {
            Some(
                home.join("AppData/Roaming")
                    .join(match ide_name {
                        "cursor" => "Cursor",
                        "windsurf" => "Windsurf",
                        "kiro" => "Kiro",
                        "warp" => "warp",
                        "trae" => "Trae",
                        "qoder" => "Qoder",
                        _ => return None,
                    })
                    .to_string_lossy()
                    .to_string(),
            )
        } else if cfg!(target_os = "macos") {
            Some(
                home.join("Library/Application Support")
                    .join(match ide_name {
                        "cursor" => "Cursor",
                        "windsurf" => "Windsurf",
                        "kiro" => "Kiro",
                        "warp" => "warp",
                        "trae" => "Trae",
                        "qoder" => "Qoder",
                        _ => return None,
                    })
                    .to_string_lossy()
                    .to_string(),
            )
        } else {
            None
        }
    }

    /// 获取代理配置
    fn get_proxy_config() -> String {
        if cfg!(target_os = "windows") {
            if let Ok(output) = std::process::Command::new("reg")
                .args(&[
                    "query",
                    r"HKCU\Software\Microsoft\Windows\CurrentVersion\Internet Settings",
                    "/v",
                    "ProxyServer",
                ])
                .output()
            {
                let stdout = String::from_utf8_lossy(&output.stdout);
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
            "DIRECT".to_string()
        } else {
            // 检查环境变量
            std::env::var("http_proxy")
                .or_else(|_| std::env::var("HTTP_PROXY"))
                .or_else(|_| std::env::var("https_proxy"))
                .or_else(|_| std::env::var("HTTPS_PROXY"))
                .map(|p| format!("PROXY {}", p))
                .unwrap_or_else(|_| "DIRECT".to_string())
        }
    }

    /// 获取公网 IP
    async fn get_public_ip() -> Option<String> {
        let client = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(5))
            .build()
            .ok()?;

        let urls = [
            "https://api.ipify.org",
            "https://ifconfig.me/ip",
            "https://icanhazip.com",
        ];

        for url in &urls {
            if let Ok(resp) = client.get(*url).send().await {
                if resp.status().is_success() {
                    if let Ok(text) = resp.text().await {
                        let ip = text.trim().to_string();
                        if !ip.is_empty() && ip.contains('.') {
                            return Some(ip);
                        }
                    }
                }
            }
        }

        None
    }

    /// 获取 DNS 服务器
    fn get_dns_servers() -> Vec<String> {
        if cfg!(target_os = "windows") {
            if let Ok(output) = std::process::Command::new("ipconfig")
                .args(&["/all"])
                .output()
            {
                let stdout = String::from_utf8_lossy(&output.stdout);
                let mut servers = Vec::new();
                for line in stdout.lines() {
                    if line.contains("DNS Servers") {
                        if let Some(val) = line.split(':').nth(1) {
                            let server = val.trim().to_string();
                            if !server.is_empty() {
                                servers.push(server);
                            }
                        }
                    }
                }
                return servers;
            }
        } else {
            if let Ok(content) = std::fs::read_to_string("/etc/resolv.conf") {
                let mut servers = Vec::new();
                for line in content.lines() {
                    if line.starts_with("nameserver") {
                        if let Some(server) = line.split_whitespace().nth(1) {
                            servers.push(server.to_string());
                        }
                    }
                }
                return servers;
            }
        }
        Vec::new()
    }

    /// 检查网络连通性
    async fn check_connectivity() -> bool {
        let client = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(5))
            .build();

        if let Ok(c) = client {
            if let Ok(resp) = c.get("https://www.google.com").send().await {
                return resp.status().is_success();
            }
        }
        false
    }
}

// ============================================================================
// 诊断日志导出
// ============================================================================

/// 导出诊断日志到文件
pub fn export_diagnostic_log(
    output_path: &str,
    logger: &SwitchLogger,
) -> Result<String, String> {
    let diagnostic = tokio::runtime::Handle::current()
        .block_on(DiagnosticCollector::collect());

    let mut lines = Vec::new();

    // 诊断信息头
    lines.push("========== 诊断日志 ==========".to_string());
    lines.push(format!("导出时间: {}", diagnostic.export_time));
    lines.push(format!("平台: {}", diagnostic.platform));
    lines.push(format!("系统版本: {}", diagnostic.os_version));
    lines.push(format!("应用版本: {}", diagnostic.app_version));
    lines.push(String::new());

    // 系统信息
    lines.push("========== 系统信息 ==========".to_string());
    lines.push(format!("主机名: {}", diagnostic.system_info.hostname));
    lines.push(format!("用户: {}", diagnostic.system_info.username));
    lines.push(format!("主目录: {}", diagnostic.system_info.home_dir));
    lines.push(format!(
        "内存: {} MB 总计 / {} MB 可用",
        diagnostic.system_info.total_memory / 1024 / 1024,
        diagnostic.system_info.free_memory / 1024 / 1024
    ));
    lines.push(format!(
        "CPU: {} x {}",
        diagnostic.system_info.cpu_count, diagnostic.system_info.cpu_model
    ));
    lines.push(format!(
        "运行时间: {} 小时",
        diagnostic.system_info.uptime_secs / 3600
    ));
    lines.push(String::new());

    // IDE 信息
    lines.push("========== IDE 信息 ==========".to_string());
    for ide in &diagnostic.ide_info {
        lines.push(format!("--- {} ---", ide.name));
        lines.push(format!(
            "  安装路径: {}",
            ide.install_path.as_deref().unwrap_or("(未找到)")
        ));
        lines.push(format!(
            "  版本: {}",
            ide.version.as_deref().unwrap_or("(未知)")
        ));
        lines.push(format!("  运行中: {}", if ide.is_running { "是" } else { "否" }));
        if let Some(pid) = ide.pid {
            lines.push(format!("  PID: {}", pid));
        }
    }
    lines.push(String::new());

    // 网络信息
    lines.push("========== 网络信息 ==========".to_string());
    lines.push(format!("代理: {}", diagnostic.network_info.proxy_config));
    lines.push(format!(
        "公网IP: {}",
        diagnostic
            .network_info
            .public_ip
            .as_deref()
            .unwrap_or("(无法获取)")
    ));
    lines.push(format!(
        "DNS: {}",
        if diagnostic.network_info.dns_servers.is_empty() {
            "(未知)".to_string()
        } else {
            diagnostic.network_info.dns_servers.join(", ")
        }
    ));
    lines.push(format!(
        "连通性: {}",
        if diagnostic.network_info.connectivity {
            "正常"
        } else {
            "异常"
        }
    ));
    lines.push(String::new());

    // 换号会话日志
    lines.push("========== 换号会话日志 ==========".to_string());
    let logs = logger.get_session_logs(false);
    if logs.is_empty() {
        lines.push("（无会话日志）".to_string());
    } else {
        for entry in &logs {
            let ts = chrono::DateTime::from_timestamp_millis(entry.timestamp as i64)
                .map(|dt| dt.format("%Y/%m/%d %H:%M:%S").to_string())
                .unwrap_or_else(|| entry.timestamp.to_string());
            if let Some(ref details) = entry.details {
                lines.push(format!(
                    "[{}] [{}] {} | {}",
                    ts, entry.level, entry.message, details
                ));
            } else {
                lines.push(format!("[{}] [{}] {}", ts, entry.level, entry.message));
            }
        }
    }

    // 历史会话统计
    lines.push(String::new());
    lines.push("========== 换号统计 ==========".to_string());
    let stats = logger.get_stats();
    lines.push(format!("总会话数: {}", stats.total_sessions));
    lines.push(format!("成功: {}", stats.success_count));
    lines.push(format!("失败: {}", stats.failed_count));
    lines.push(format!("取消: {}", stats.cancelled_count));
    lines.push(format!(
        "平均耗时: {:.1} 秒",
        stats.avg_duration_ms as f64 / 1000.0
    ));

    // 写入文件
    let content = lines.join("\n");
    std::fs::write(output_path, &content)
        .map_err(|e| format!("写入诊断日志失败: {}", e))?;

    info!("诊断日志已导出到: {}", output_path);
    Ok(output_path.to_string())
}

// ============================================================================
// 辅助函数
// ============================================================================

/// 获取当前时间戳（毫秒）
fn current_timestamp_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

/// 生成诊断日志文件名
pub fn generate_diagnostic_filename() -> String {
    let now = chrono::Utc::now();
    format!(
        "diagnostic-log-{}.txt",
        now.format("%Y-%m-%dT%H-%M-%S")
    )
}

/// 全局 SwitchLogger 实例
static GLOBAL_LOGGER: std::sync::LazyLock<SwitchLogger> =
    std::sync::LazyLock::new(SwitchLogger::new);

/// 获取全局日志管理器
pub fn get_logger() -> &'static SwitchLogger {
    &GLOBAL_LOGGER
}
