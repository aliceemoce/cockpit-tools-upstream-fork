// ============================================================================
// nirvana_ide_process_manager.rs — IDE 进程管理模块
// ============================================================================
// 从原版 Nirvana v2.8.4 (main_restored.js) 移植
// 功能: IDE 进程启动/关闭/检测/等待、进程树管理、优雅退出
// ============================================================================

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

// ============================================================================
// 数据结构
// ============================================================================

/// IDE 进程信息
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IdeProcessInfo {
    pub pid: u32,
    pub name: String,
    pub ide_type: String,
    pub exe_path: Option<String>,
    pub command_line: Option<String>,
    pub start_time: Option<String>,
    pub cpu_usage: Option<f64>,
    pub memory_mb: Option<u64>,
    pub is_responsive: bool,
    pub window_title: Option<String>,
    pub children: Vec<u32>,
}

/// IDE 启动配置
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IdeLaunchConfig {
    pub ide_type: String,
    pub exe_path: String,
    pub args: Vec<String>,
    pub working_dir: Option<String>,
    pub env_vars: HashMap<String, String>,
    pub wait_for_ready: bool,
    pub ready_timeout_ms: u64,
    pub window_mode: WindowMode,
}

/// 窗口模式
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub enum WindowMode {
    Normal,
    Maximized,
    Minimized,
    Hidden,
}

/// IDE 启动结果
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IdeLaunchResult {
    pub success: bool,
    pub pid: Option<u32>,
    pub ide_type: String,
    pub exe_path: String,
    pub launch_time_ms: u64,
    pub is_ready: bool,
    pub error: Option<String>,
    pub process_info: Option<IdeProcessInfo>,
}

/// IDE 关闭结果
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IdeShutdownResult {
    pub success: bool,
    pub ide_type: String,
    pub killed_pids: Vec<u32>,
    pub graceful: bool,
    pub duration_ms: u64,
    pub error: Option<String>,
}

/// 进程等待结果
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProcessWaitResult {
    pub pid: u32,
    pub exited: bool,
    pub exit_code: Option<i32>,
    pub duration_ms: u64,
    pub timed_out: bool,
}

/// IDE 进程树
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProcessTree {
    pub root_pid: u32,
    pub root_name: String,
    pub children: Vec<ProcessTreeNode>,
    pub total_processes: usize,
    pub total_memory_mb: u64,
}

/// 进程树节点
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProcessTreeNode {
    pub pid: u32,
    pub name: String,
    pub exe_path: Option<String>,
    pub memory_mb: Option<u64>,
    pub children: Vec<ProcessTreeNode>,
}

/// IDE 检测信息
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IdeDetectionInfo {
    pub ide_type: String,
    pub display_name: String,
    pub is_running: bool,
    pub pid: Option<u32>,
    pub install_path: Option<String>,
    pub version: Option<String>,
    pub process_count: usize,
}

// ============================================================================
// IDE 进程管理器
// ============================================================================

/// IDE 进程管理器
pub struct IdeProcessManager {
    known_ides: HashMap<String, IdeDefinition>,
}

/// IDE 定义
#[derive(Debug, Clone)]
struct IdeDefinition {
    pub name: String,
    pub display_name: String,
    pub process_names: Vec<String>,
    pub default_paths_windows: Vec<String>,
    pub default_paths_macos: Vec<String>,
    pub default_paths_linux: Vec<String>,
}

impl IdeProcessManager {
    pub fn new() -> Self {
        let mut known_ides = HashMap::new();

        // Cursor
        known_ides.insert("cursor".to_string(), IdeDefinition {
            name: "cursor".to_string(),
            display_name: "Cursor".to_string(),
            process_names: vec!["Cursor.exe".to_string(), "cursor.exe".to_string(), "Cursor".to_string()],
            default_paths_windows: vec![
                r"%LOCALAPPDATA%\Programs\cursor\Cursor.exe".to_string(),
                r"%LOCALAPPDATA%\cursor\Cursor.exe".to_string(),
            ],
            default_paths_macos: vec![
                "/Applications/Cursor.app/Contents/MacOS/Cursor".to_string(),
            ],
            default_paths_linux: vec![
                "/usr/bin/cursor".to_string(),
                "/opt/cursor/cursor".to_string(),
            ],
        });

        // Windsurf
        known_ides.insert("windsurf".to_string(), IdeDefinition {
            name: "windsurf".to_string(),
            display_name: "Windsurf".to_string(),
            process_names: vec!["Windsurf.exe".to_string(), "windsurf.exe".to_string(), "Windsurf".to_string()],
            default_paths_windows: vec![
                r"%LOCALAPPDATA%\Programs\windsurf\Windsurf.exe".to_string(),
            ],
            default_paths_macos: vec![
                "/Applications/Windsurf.app/Contents/MacOS/Windsurf".to_string(),
            ],
            default_paths_linux: vec![
                "/usr/bin/windsurf".to_string(),
            ],
        });

        // VS Code
        known_ides.insert("vscode".to_string(), IdeDefinition {
            name: "vscode".to_string(),
            display_name: "Visual Studio Code".to_string(),
            process_names: vec!["Code.exe".to_string(), "code.exe".to_string(), "Code".to_string(), "code".to_string()],
            default_paths_windows: vec![
                r"%LOCALAPPDATA%\Programs\Microsoft VS Code\Code.exe".to_string(),
                r"%ProgramFiles%\Microsoft VS Code\Code.exe".to_string(),
            ],
            default_paths_macos: vec![
                "/Applications/Visual Studio Code.app/Contents/MacOS/Electron".to_string(),
            ],
            default_paths_linux: vec![
                "/usr/bin/code".to_string(),
                "/usr/share/code/code".to_string(),
            ],
        });

        // Trae
        known_ides.insert("trae".to_string(), IdeDefinition {
            name: "trae".to_string(),
            display_name: "Trae".to_string(),
            process_names: vec!["Trae.exe".to_string(), "trae.exe".to_string(), "Trae".to_string()],
            default_paths_windows: vec![
                r"%LOCALAPPDATA%\Programs\Trae\Trae.exe".to_string(),
            ],
            default_paths_macos: vec![
                "/Applications/Trae.app/Contents/MacOS/Trae".to_string(),
            ],
            default_paths_linux: vec![
                "/usr/bin/trae".to_string(),
            ],
        });

        // Kiro
        known_ides.insert("kiro".to_string(), IdeDefinition {
            name: "kiro".to_string(),
            display_name: "Kiro".to_string(),
            process_names: vec!["Kiro.exe".to_string(), "kiro.exe".to_string(), "Kiro".to_string()],
            default_paths_windows: vec![
                r"%LOCALAPPDATA%\Programs\Kiro\Kiro.exe".to_string(),
            ],
            default_paths_macos: vec![
                "/Applications/Kiro.app/Contents/MacOS/Kiro".to_string(),
            ],
            default_paths_linux: vec![
                "/usr/bin/kiro".to_string(),
            ],
        });

        // Qoder
        known_ides.insert("qoder".to_string(), IdeDefinition {
            name: "qoder".to_string(),
            display_name: "Qoder".to_string(),
            process_names: vec!["Qoder.exe".to_string(), "qoder.exe".to_string(), "Qoder".to_string()],
            default_paths_windows: vec![
                r"%LOCALAPPDATA%\Programs\Qoder\Qoder.exe".to_string(),
            ],
            default_paths_macos: vec![
                "/Applications/Qoder.app/Contents/MacOS/Qoder".to_string(),
            ],
            default_paths_linux: vec![
                "/usr/bin/qoder".to_string(),
            ],
        });

        // Devin
        known_ides.insert("devin".to_string(), IdeDefinition {
            name: "devin".to_string(),
            display_name: "Devin".to_string(),
            process_names: vec!["Devin.exe".to_string(), "devin.exe".to_string(), "Devin".to_string()],
            default_paths_windows: vec![
                r"%LOCALAPPDATA%\Programs\Devin\Devin.exe".to_string(),
            ],
            default_paths_macos: vec![
                "/Applications/Devin.app/Contents/MacOS/Devin".to_string(),
            ],
            default_paths_linux: vec![
                "/usr/bin/devin".to_string(),
            ],
        });

        Self { known_ides }
    }

    // ========================================================================
    // 进程检测
    // ========================================================================

    /// 检测 IDE 是否正在运行
    pub fn is_ide_running(&self, ide_type: &str) -> bool {
        self.get_ide_processes(ide_type).is_empty() == false
    }

    /// 获取 IDE 进程列表
    pub fn get_ide_processes(&self, ide_type: &str) -> Vec<IdeProcessInfo> {
        let process_names = match self.known_ides.get(ide_type) {
            Some(def) => def.process_names.clone(),
            None => vec![format!("{}.exe", ide_type), ide_type.to_string()],
        };

        let mut processes = Vec::new();

        if cfg!(target_os = "windows") {
            // Windows: tasklist
            if let Ok(output) = Command::new("tasklist")
                .args(&["/FO", "CSV", "/NH"])
                .output()
            {
                let stdout = String::from_utf8_lossy(&output.stdout);
                for line in stdout.lines() {
                    let line = line.trim_matches('"');
                    for proc_name in &process_names {
                        if line.to_lowercase().contains(&proc_name.to_lowercase()) {
                            let parts: Vec<&str> = line.split("\",\"").collect();
                            let pid = parts.get(1)
                                .and_then(|s| s.trim_matches('"').parse::<u32>().ok())
                                .unwrap_or(0);

                            if pid > 0 {
                                processes.push(IdeProcessInfo {
                                    pid,
                                    name: proc_name.clone(),
                                    ide_type: ide_type.to_string(),
                                    exe_path: None,
                                    command_line: None,
                                    start_time: None,
                                    cpu_usage: None,
                                    memory_mb: parts.get(4)
                                        .and_then(|s| s.trim_matches('"').replace(',', "").parse::<u64>().ok())
                                        .map(|kb| kb / 1024),
                                    is_responsive: true,
                                    window_title: None,
                                    children: Vec::new(),
                                });
                            }
                        }
                    }
                }
            }
        } else {
            // macOS/Linux: pgrep
            for proc_name in &process_names {
                if let Ok(output) = Command::new("pgrep")
                    .args(&["-f", proc_name])
                    .output()
                {
                    let stdout = String::from_utf8_lossy(&output.stdout);
                    for line in stdout.lines() {
                        if let Ok(pid) = line.trim().parse::<u32>() {
                            processes.push(IdeProcessInfo {
                                pid,
                                name: proc_name.clone(),
                                ide_type: ide_type.to_string(),
                                exe_path: None,
                                command_line: None,
                                start_time: None,
                                cpu_usage: None,
                                memory_mb: None,
                                is_responsive: true,
                                window_title: None,
                                children: Vec::new(),
                            });
                        }
                    }
                }
            }
        }

        processes
    }

    /// 获取 IDE 进程数量
    pub fn get_ide_process_count(&self, ide_type: &str) -> usize {
        self.get_ide_processes(ide_type).len()
    }

    /// 获取 IDE 进程 PID 列表
    pub fn get_ide_pids(&self, ide_type: &str) -> Vec<u32> {
        self.get_ide_processes(ide_type).iter().map(|p| p.pid).collect()
    }

    // ========================================================================
    // 进程启动
    // ========================================================================

    /// 启动 IDE
    pub fn launch_ide(&self, config: &IdeLaunchConfig) -> IdeLaunchResult {
        let start = Instant::now();

        // 展开路径中的环境变量
        let exe_path = expand_env_vars(&config.exe_path);

        // 验证可执行文件存在
        if !Path::new(&exe_path).exists() {
            return IdeLaunchResult {
                success: false,
                pid: None,
                ide_type: config.ide_type.clone(),
                exe_path: exe_path.clone(),
                launch_time_ms: start.elapsed().as_millis() as u64,
                is_ready: false,
                error: Some(format!("可执行文件不存在: {}", exe_path)),
                process_info: None,
            };
        }

        // 构建命令
        let mut cmd = Command::new(&exe_path);

        // 设置工作目录
        if let Some(ref dir) = config.working_dir {
            cmd.current_dir(expand_env_vars(dir));
        }

        // 设置环境变量
        for (key, value) in &config.env_vars {
            cmd.env(key, value);
        }

        // 设置参数
        for arg in &config.args {
            cmd.arg(arg);
        }

        // 设置窗口模式
        #[cfg(target_os = "windows")]
        {
            use std::os::windows::process::CommandExt;
            match config.window_mode {
                WindowMode::Hidden => {
                    const CREATE_NO_WINDOW: u32 = 0x08000000;
                    cmd.creation_flags(CREATE_NO_WINDOW);
                }
                _ => {}
            }
        }

        // 启动进程
        match cmd.spawn() {
            Ok(child) => {
                let pid = child.id();

                // 等待就绪
                let is_ready = if config.wait_for_ready {
                    self.wait_for_ide_ready(pid, config.ready_timeout_ms)
                } else {
                    true
                };

                // 获取进程信息
                let process_info = self.get_process_info(pid, &config.ide_type);

                IdeLaunchResult {
                    success: true,
                    pid: Some(pid),
                    ide_type: config.ide_type.clone(),
                    exe_path,
                    launch_time_ms: start.elapsed().as_millis() as u64,
                    is_ready,
                    error: None,
                    process_info,
                }
            }
            Err(e) => IdeLaunchResult {
                success: false,
                pid: None,
                ide_type: config.ide_type.clone(),
                exe_path,
                launch_time_ms: start.elapsed().as_millis() as u64,
                is_ready: false,
                error: Some(format!("启动失败: {}", e)),
                process_info: None,
            },
        }
    }

    /// 使用默认配置启动 IDE
    pub fn launch_ide_default(&self, ide_type: &str) -> IdeLaunchResult {
        let exe_path = self.detect_ide_path(ide_type).unwrap_or_default();

        let config = IdeLaunchConfig {
            ide_type: ide_type.to_string(),
            exe_path,
            args: Vec::new(),
            working_dir: None,
            env_vars: HashMap::new(),
            wait_for_ready: false,
            ready_timeout_ms: 30_000,
            window_mode: WindowMode::Normal,
        };

        self.launch_ide(&config)
    }

    /// 等待 IDE 就绪
    fn wait_for_ide_ready(&self, pid: u32, timeout_ms: u64) -> bool {
        let start = Instant::now();
        let timeout = Duration::from_millis(timeout_ms);

        while start.elapsed() < timeout {
            if self.is_process_alive(pid) {
                // 进程还活着，检查是否有窗口
                if self.process_has_window(pid) {
                    return true;
                }
            } else {
                return false; // 进程已退出
            }
            std::thread::sleep(Duration::from_millis(500));
        }

        // 超时但进程还活着也算成功
        self.is_process_alive(pid)
    }

    // ========================================================================
    // 进程关闭
    // ========================================================================

    /// 优雅关闭 IDE
    pub fn shutdown_ide(&self, ide_type: &str, timeout_ms: u64) -> IdeShutdownResult {
        let start = Instant::now();
        let processes = self.get_ide_processes(ide_type);

        if processes.is_empty() {
            return IdeShutdownResult {
                success: true,
                ide_type: ide_type.to_string(),
                killed_pids: Vec::new(),
                graceful: true,
                duration_ms: 0,
                error: None,
            };
        }

        let mut killed_pids = Vec::new();
        let mut error = None;

        // 先尝试优雅关闭
        for proc in &processes {
            if self.send_close_signal(proc.pid) {
                killed_pids.push(proc.pid);
            }
        }

        // 等待进程退出
        let timeout = Duration::from_millis(timeout_ms);
        let deadline = start + timeout;

        for &pid in &killed_pids {
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                break;
            }

            // 轮询等待
            let poll_interval = Duration::from_millis(200);
            let mut exited = false;

            while Instant::now() < deadline {
                if !self.is_process_alive(pid) {
                    exited = true;
                    break;
                }
                std::thread::sleep(poll_interval);
            }

            if !exited {
                // 强制杀死
                self.force_kill_process(pid);
            }
        }

        // 杀死子进程
        for &pid in &killed_pids {
            self.kill_process_tree(pid);
        }

        let all_killed = killed_pids.iter().all(|&pid| !self.is_process_alive(pid));

        IdeShutdownResult {
            success: all_killed,
            ide_type: ide_type.to_string(),
            killed_pids,
            graceful: all_killed,
            duration_ms: start.elapsed().as_millis() as u64,
            error,
        }
    }

    /// 强制杀死 IDE 进程
    pub fn force_kill_ide(&self, ide_type: &str) -> IdeShutdownResult {
        let start = Instant::now();
        let processes = self.get_ide_processes(ide_type);
        let mut killed_pids = Vec::new();

        for proc in &processes {
            self.force_kill_process(proc.pid);
            killed_pids.push(proc.pid);
        }

        // 杀死子进程
        for &pid in &killed_pids {
            self.kill_process_tree(pid);
        }

        IdeShutdownResult {
            success: true,
            ide_type: ide_type.to_string(),
            killed_pids,
            graceful: false,
            duration_ms: start.elapsed().as_millis() as u64,
            error: None,
        }
    }

    /// 发送关闭信号
    fn send_close_signal(&self, pid: u32) -> bool {
        if cfg!(target_os = "windows") {
            // Windows: 使用 taskkill (不带 /F)
            Command::new("taskkill")
                .args(&["/PID", &pid.to_string()])
                .output()
                .is_ok()
        } else {
            // Unix: SIGTERM
            Command::new("kill")
                .args(&["-TERM", &pid.to_string()])
                .output()
                .is_ok()
        }
    }

    /// 强制杀死进程
    fn force_kill_process(&self, pid: u32) {
        if cfg!(target_os = "windows") {
            let _ = Command::new("taskkill")
                .args(&["/F", "/PID", &pid.to_string()])
                .output();
        } else {
            let _ = Command::new("kill")
                .args(&["-9", &pid.to_string()])
                .output();
        }
    }

    /// 杀死进程树 (所有子进程)
    fn kill_process_tree(&self, pid: u32) {
        if cfg!(target_os = "windows") {
            let _ = Command::new("taskkill")
                .args(&["/F", "/T", "/PID", &pid.to_string()])
                .output();
        } else {
            // 获取子进程并逐个杀死
            if let Ok(output) = Command::new("pgrep")
                .args(&["-P", &pid.to_string()])
                .output()
            {
                let stdout = String::from_utf8_lossy(&output.stdout);
                for line in stdout.lines() {
                    if let Ok(child_pid) = line.trim().parse::<u32>() {
                        self.kill_process_tree(child_pid);
                        self.force_kill_process(child_pid);
                    }
                }
            }
        }
    }

    // ========================================================================
    // 进程等待
    // ========================================================================

    /// 等待进程退出
    pub fn wait_for_exit(&self, pid: u32, timeout_ms: u64) -> ProcessWaitResult {
        let start = Instant::now();
        let timeout = Duration::from_millis(timeout_ms);

        while start.elapsed() < timeout {
            if !self.is_process_alive(pid) {
                return ProcessWaitResult {
                    pid,
                    exited: true,
                    exit_code: self.get_exit_code(pid),
                    duration_ms: start.elapsed().as_millis() as u64,
                    timed_out: false,
                };
            }
            std::thread::sleep(Duration::from_millis(200));
        }

        ProcessWaitResult {
            pid,
            exited: false,
            exit_code: None,
            duration_ms: start.elapsed().as_millis() as u64,
            timed_out: true,
        }
    }

    /// 等待所有 IDE 进程退出
    pub fn wait_for_ide_exit(&self, ide_type: &str, timeout_ms: u64) -> ProcessWaitResult {
        let start = Instant::now();
        let timeout = Duration::from_millis(timeout_ms);

        while start.elapsed() < timeout {
            if !self.is_ide_running(ide_type) {
                return ProcessWaitResult {
                    pid: 0,
                    exited: true,
                    exit_code: Some(0),
                    duration_ms: start.elapsed().as_millis() as u64,
                    timed_out: false,
                };
            }
            std::thread::sleep(Duration::from_millis(300));
        }

        ProcessWaitResult {
            pid: 0,
            exited: false,
            exit_code: None,
            duration_ms: start.elapsed().as_millis() as u64,
            timed_out: true,
        }
    }

    // ========================================================================
    // 进程信息查询
    // ========================================================================

    /// 检查进程是否存活
    pub fn is_process_alive(&self, pid: u32) -> bool {
        if cfg!(target_os = "windows") {
            Command::new("tasklist")
                .args(&["/FI", &format!("PID eq {}", pid), "/NH"])
                .output()
                .map(|out| {
                    let stdout = String::from_utf8_lossy(&out.stdout);
                    stdout.contains(&pid.to_string())
                })
                .unwrap_or(false)
        } else {
            Command::new("kill")
                .args(&["-0", &pid.to_string()])
                .output()
                .map(|out| out.status.success())
                .unwrap_or(false)
        }
    }

    /// 获取进程信息
    pub fn get_process_info(&self, pid: u32, ide_type: &str) -> Option<IdeProcessInfo> {
        if cfg!(target_os = "windows") {
            // WMIC 获取进程信息
            let output = Command::new("wmic")
                .args(&[
                    "process",
                    &format!("ProcessId={}", pid),
                    "get",
                    "Name,ExecutablePath,CommandLine,CreationDate",
                    "/FORMAT:LIST",
                ])
                .output()
                .ok()?;

            let stdout = String::from_utf8_lossy(&output.stdout);
            let mut name = String::new();
            let mut exe_path = None;
            let mut command_line = None;
            let mut start_time = None;

            for line in stdout.lines() {
                let line = line.trim();
                if line.starts_with("Name=") {
                    name = line.trim_start_matches("Name=").to_string();
                } else if line.starts_with("ExecutablePath=") {
                    let path = line.trim_start_matches("ExecutablePath=").to_string();
                    if !path.is_empty() {
                        exe_path = Some(path);
                    }
                } else if line.starts_with("CommandLine=") {
                    let cmd = line.trim_start_matches("CommandLine=").to_string();
                    if !cmd.is_empty() {
                        command_line = Some(cmd);
                    }
                } else if line.starts_with("CreationDate=") {
                    start_time = Some(line.trim_start_matches("CreationDate=").to_string());
                }
            }

            if name.is_empty() {
                return None;
            }

            Some(IdeProcessInfo {
                pid,
                name,
                ide_type: ide_type.to_string(),
                exe_path,
                command_line,
                start_time,
                cpu_usage: None,
                memory_mb: None,
                is_responsive: true,
                window_title: None,
                children: self.get_child_pids(pid),
            })
        } else {
            // macOS/Linux: ps
            let output = Command::new("ps")
                .args(&["-p", &pid.to_string(), "-o", "comm=,args="])
                .output()
                .ok()?;

            let stdout = String::from_utf8_lossy(&output.stdout);
            let line = stdout.lines().next()?;
            let parts: Vec<&str> = line.splitn(2, ' ').collect();

            Some(IdeProcessInfo {
                pid,
                name: parts.first().unwrap_or(&"").to_string(),
                ide_type: ide_type.to_string(),
                exe_path: None,
                command_line: parts.get(1).map(|s| s.to_string()),
                start_time: None,
                cpu_usage: None,
                memory_mb: None,
                is_responsive: true,
                window_title: None,
                children: self.get_child_pids(pid),
            })
        }
    }

    /// 获取子进程 PID 列表
    pub fn get_child_pids(&self, parent_pid: u32) -> Vec<u32> {
        let mut children = Vec::new();

        if cfg!(target_os = "windows") {
            if let Ok(output) = Command::new("wmic")
                .args(&[
                    "process",
                    &format!("ParentProcessId={}", parent_pid),
                    "get",
                    "ProcessId",
                    "/FORMAT:LIST",
                ])
                .output()
            {
                let stdout = String::from_utf8_lossy(&output.stdout);
                for line in stdout.lines() {
                    let line = line.trim();
                    if line.starts_with("ProcessId=") {
                        if let Ok(pid) = line.trim_start_matches("ProcessId=").parse::<u32>() {
                            if pid > 0 {
                                children.push(pid);
                            }
                        }
                    }
                }
            }
        } else {
            if let Ok(output) = Command::new("pgrep")
                .args(&["-P", &parent_pid.to_string()])
                .output()
            {
                let stdout = String::from_utf8_lossy(&output.stdout);
                for line in stdout.lines() {
                    if let Ok(pid) = line.trim().parse::<u32>() {
                        children.push(pid);
                    }
                }
            }
        }

        children
    }

    /// 检查进程是否有窗口
    fn process_has_window(&self, pid: u32) -> bool {
        if cfg!(target_os = "windows") {
            // 使用 PowerShell 检查窗口
            if let Ok(output) = Command::new("powershell")
                .args(&[
                    "-Command",
                    &format!(
                        "(Get-Process -Id {} -ErrorAction SilentlyContinue).MainWindowHandle -ne 0",
                        pid
                    ),
                ])
                .output()
            {
                let stdout = String::from_utf8_lossy(&output.stdout);
                return stdout.trim() == "True";
            }
        }
        // 默认假设进程存活即有窗口
        self.is_process_alive(pid)
    }

    /// 获取进程退出码
    fn get_exit_code(&self, pid: u32) -> Option<i32> {
        if cfg!(target_os = "windows") {
            if let Ok(output) = Command::new("powershell")
                .args(&[
                    "-Command",
                    &format!(
                        "(Get-Process -Id {} -ErrorAction SilentlyContinue).ExitCode",
                        pid
                    ),
                ])
                .output()
            {
                let stdout = String::from_utf8_lossy(&output.stdout).trim().to_string();
                return stdout.parse().ok();
            }
        }
        None
    }

    /// 获取进程树
    pub fn get_process_tree(&self, root_pid: u32) -> Option<ProcessTree> {
        let info = self.get_process_info(root_pid, "unknown")?;
        let children = self.build_tree_children(root_pid);
        let total_processes = 1 + self.count_tree_nodes(&children);
        let total_memory = info.memory_mb.unwrap_or(0)
            + children.iter().map(|c| self.sum_tree_memory(c)).sum::<u64>();

        Some(ProcessTree {
            root_pid,
            root_name: info.name,
            children,
            total_processes,
            total_memory_mb: total_memory,
        })
    }

    fn build_tree_children(&self, pid: u32) -> Vec<ProcessTreeNode> {
        let child_pids = self.get_child_pids(pid);
        child_pids.iter().filter_map(|&cpid| {
            let info = self.get_process_info(cpid, "unknown")?;
            let children = self.build_tree_children(cpid);
            Some(ProcessTreeNode {
                pid: cpid,
                name: info.name,
                exe_path: info.exe_path,
                memory_mb: info.memory_mb,
                children,
            })
        }).collect()
    }

    fn count_tree_nodes(&self, nodes: &[ProcessTreeNode]) -> usize {
        nodes.iter().map(|n| 1 + self.count_tree_nodes(&n.children)).sum()
    }

    fn sum_tree_memory(&self, node: &ProcessTreeNode) -> u64 {
        node.memory_mb.unwrap_or(0) + node.children.iter().map(|c| self.sum_tree_memory(c)).sum::<u64>()
    }

    // ========================================================================
    // IDE 路径检测
    // ========================================================================

    /// 检测 IDE 安装路径
    pub fn detect_ide_path(&self, ide_type: &str) -> Option<String> {
        let def = self.known_ides.get(ide_type)?;

        let paths = if cfg!(target_os = "windows") {
            &def.default_paths_windows
        } else if cfg!(target_os = "macos") {
            &def.default_paths_macos
        } else {
            &def.default_paths_linux
        };

        for path_template in paths {
            let path = expand_env_vars(path_template);
            if Path::new(&path).exists() {
                return Some(path);
            }
        }

        // 尝试 PATH 查找
        for proc_name in &def.process_names {
            if let Ok(output) = Command::new("where")
                .args(&[proc_name])
                .output()
            {
                let stdout = String::from_utf8_lossy(&output.stdout);
                if let Some(path) = stdout.lines().next() {
                    let path = path.trim();
                    if !path.is_empty() && Path::new(path).exists() {
                        return Some(path.to_string());
                    }
                }
            }
        }

        None
    }

    /// 检测所有已知 IDE 的运行状态
    pub fn detect_all_ides(&self) -> Vec<IdeDetectionInfo> {
        let mut results = Vec::new();

        for (ide_type, def) in &self.known_ides {
            let processes = self.get_ide_processes(ide_type);
            let is_running = !processes.is_empty();
            let pid = processes.first().map(|p| p.pid);
            let install_path = self.detect_ide_path(ide_type);

            results.push(IdeDetectionInfo {
                ide_type: ide_type.clone(),
                display_name: def.display_name.clone(),
                is_running,
                pid,
                install_path,
                version: None,
                process_count: processes.len(),
            });
        }

        results
    }

    // ========================================================================
    // 进程管理辅助
    // ========================================================================

    /// 确保 IDE 已关闭 (关闭后等待)
    pub fn ensure_ide_stopped(&self, ide_type: &str, timeout_ms: u64) -> bool {
        if !self.is_ide_running(ide_type) {
            return true;
        }

        // 先优雅关闭
        self.shutdown_ide(ide_type, timeout_ms / 2);

        // 检查是否已关闭
        if !self.is_ide_running(ide_type) {
            return true;
        }

        // 强制杀死
        self.force_kill_ide(ide_type);

        // 最终检查
        !self.is_ide_running(ide_type)
    }

    /// 重启 IDE
    pub fn restart_ide(&self, ide_type: &str, shutdown_timeout_ms: u64) -> IdeLaunchResult {
        // 先关闭
        self.ensure_ide_stopped(ide_type, shutdown_timeout_ms);

        // 短暂等待
        std::thread::sleep(Duration::from_millis(500));

        // 重新启动
        self.launch_ide_default(ide_type)
    }

    /// 获取 IDE 版本
    pub fn get_ide_version(&self, ide_type: &str) -> Option<String> {
        let path = self.detect_ide_path(ide_type)?;

        if cfg!(target_os = "windows") {
            // 读取文件版本信息
            let output = Command::new("powershell")
                .args(&[
                    "-Command",
                    &format!(
                        "(Get-Item '{}').VersionInfo.FileVersion",
                        path.replace('\'', "''")
                    ),
                ])
                .output()
                .ok()?;

            let version = String::from_utf8_lossy(&output.stdout).trim().to_string();
            if version.is_empty() {
                None
            } else {
                Some(version)
            }
        } else if cfg!(target_os = "macos") {
            // 读取 Info.plist
            let plist_path = Path::new(&path)
                .parent()?
                .parent()?
                .join("Contents/Info.plist");

            if plist_path.exists() {
                let content = std::fs::read_to_string(&plist_path).ok()?;
                // 简单提取 CFBundleShortVersionString
                if let Some(idx) = content.find("CFBundleShortVersionString") {
                    let rest = &content[idx..];
                    if let Some(start) = rest.find("<string>") {
                        let after = &rest[start + 8..];
                        if let Some(end) = after.find("</string>") {
                            return Some(after[..end].to_string());
                        }
                    }
                }
            }
            None
        } else {
            // Linux: --version
            let output = Command::new(&path)
                .arg("--version")
                .output()
                .ok()?;

            let stdout = String::from_utf8_lossy(&output.stdout);
            stdout.lines().next().map(|s| s.trim().to_string())
        }
    }
}

// ============================================================================
// 辅助函数
// ============================================================================

/// 展开环境变量
fn expand_env_vars(path: &str) -> String {
    let mut result = path.to_string();

    // Windows 环境变量
    if cfg!(target_os = "windows") {
        let vars = [
            ("%LOCALAPPDATA%", "LOCALAPPDATA"),
            ("%APPDATA%", "APPDATA"),
            ("%ProgramFiles%", "ProgramFiles"),
            ("%ProgramFiles(x86)%", "ProgramFiles(x86)"),
            ("%ProgramData%", "ProgramData"),
            ("%USERPROFILE%", "USERPROFILE"),
            ("%TEMP%", "TEMP"),
            ("%TMP%", "TMP"),
        ];

        for (placeholder, env_name) in &vars {
            if result.contains(placeholder) {
                if let Ok(value) = std::env::var(env_name) {
                    result = result.replace(placeholder, &value);
                }
            }
        }
    }

    // Unix ~ 展开
    if result.starts_with('~') {
        if let Some(home) = dirs::home_dir() {
            result = home.join(&result[1..]).to_string_lossy().to_string();
        }
    }

    result
}

/// 便捷函数: 检测 IDE 是否正在运行
pub fn is_ide_running(ide_type: &str) -> bool {
    let manager = IdeProcessManager::new();
    manager.is_ide_running(ide_type)
}

/// 便捷函数: 关闭 IDE
pub fn shutdown_ide(ide_type: &str) -> IdeShutdownResult {
    let manager = IdeProcessManager::new();
    manager.shutdown_ide(ide_type, 10_000)
}

/// 便捷函数: 启动 IDE
pub fn launch_ide(ide_type: &str) -> IdeLaunchResult {
    let manager = IdeProcessManager::new();
    manager.launch_ide_default(ide_type)
}

/// 便捷函数: 重启 IDE
pub fn restart_ide(ide_type: &str) -> IdeLaunchResult {
    let manager = IdeProcessManager::new();
    manager.restart_ide(ide_type, 10_000)
}

/// 便捷函数: 获取所有 IDE 状态
pub fn get_all_ide_status() -> Vec<IdeDetectionInfo> {
    let manager = IdeProcessManager::new();
    manager.detect_all_ides()
}

/// 便捷函数: 确保 IDE 已关闭
pub fn ensure_ide_stopped(ide_type: &str) -> bool {
    let manager = IdeProcessManager::new();
    manager.ensure_ide_stopped(ide_type, 10_000)
}

/// 便捷函数: 获取 IDE 版本
pub fn get_ide_version(ide_type: &str) -> Option<String> {
    let manager = IdeProcessManager::new();
    manager.get_ide_version(ide_type)
}

/// 便捷函数: 获取 IDE 安装路径
pub fn detect_ide_path(ide_type: &str) -> Option<String> {
    let manager = IdeProcessManager::new();
    manager.detect_ide_path(ide_type)
}
