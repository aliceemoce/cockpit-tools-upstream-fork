// nirvana_qoder_extended.rs — Qoder 完整换号模块（spoof 部署/健康检查/网络检测/IPC）
// 移植自 main_restored.js 行 31700-32782
//
// 功能:
//   - QoderProcessManager: 进程检测/PID获取/启动(带spoof)
//   - QoderSpoofDeployer: DLL侧载部署/macOS codesign部署
//   - QoderHealthChecker: 运行组件/账号隔离/网络出口检测
//   - QoderNetworkDetector: 网卡列表/公网IP/代理泄露检测
//   - QoderCleaner: 本地数据清理/恢复官方状态
//   - QoderFingerprintReader: 指纹读取/生成
//   - Qoder IPC handler 注册

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use tracing::{debug, info, warn};

// ============================================================================
// 类型定义
// ============================================================================

/// Qoder 换号结果
#[derive(Debug, Clone)]
pub struct QoderSwitchResult {
    pub success: bool,
    pub message: String,
    pub fingerprint: Option<String>,
    pub chat_backed_up: bool,
    pub chat_restored: usize,
    pub chat_rewritten: usize,
    pub chat_rewrite_note: String,
    pub deleted_ids: Vec<String>,
}

/// Qoder spoof 部署结果
#[derive(Debug, Clone)]
pub struct QoderDeployResult {
    pub success: bool,
    pub message: String,
}

/// Qoder 健康检查项
#[derive(Debug, Clone)]
pub struct QoderHealthItem {
    pub key: String,
    pub label: String,
    pub status: String, // "ok" | "fail" | "warn"
    pub detail: String,
}

/// Qoder 健康检查结果
#[derive(Debug, Clone)]
pub struct QoderHealthResult {
    pub items: Vec<QoderHealthItem>,
    pub current_ip: String,
}

/// Qoder spoof 状态
#[derive(Debug, Clone)]
pub struct QoderSideloadStatus {
    pub version_dll_exists: bool,
    pub spoof_config_exists: bool,
    pub fingerprint_bin_exists: bool,
    pub ready: bool,
}

/// Qoder spoof 配置
#[derive(Debug, Clone)]
pub struct QoderSpoofConfig {
    pub enabled: String,
    pub fingerprint_bin: String,
    pub libqthelper_dll: String,
    pub user_data_dir: String,
    pub nicbind_dll: String,
    pub nicbind_source_ip: String,
    pub no_proxy: String,
}

/// Qoder 指纹信息
#[derive(Debug, Clone)]
pub struct QoderFingerprintInfo {
    pub machine_guid: String,
    pub volume_serial: String,
    pub computer_name: String,
    pub mac_address: String,
    pub bin_path: String,
}

/// 网卡信息
#[derive(Debug, Clone)]
pub struct NicInfo {
    pub name: String,
    pub ip: String,
    pub status: String,
    pub enabled: bool,
    pub mac: String,
    pub nic_type: String,
}

/// 代理泄露检测结果
#[derive(Debug, Clone)]
pub struct ProxyLeakResult {
    pub pid_count: usize,
    pub public_conns: usize,
    pub exit_ips: HashMap<String, usize>,
    pub proxy_leak_count: usize,
    pub proxy_leak_detail: Vec<String>,
}

/// 公网 IP 结果
#[derive(Debug, Clone)]
pub struct PublicIpResult {
    pub ip: String,
    pub error: String,
}

/// Qoder 额度信息
#[derive(Debug, Clone)]
pub struct QoderUsageInfo {
    pub user_type: String,
    pub is_trial: bool,
    pub total: f64,
    pub used: f64,
    pub remaining: f64,
    pub percentage: f64,
    pub is_quota_exceeded: bool,
    pub expires_at: Option<String>,
}

/// Hook 检测结果
#[derive(Debug, Clone)]
pub struct HookCheckResult {
    pub dll_loaded: bool,
    pub api_hooked: bool,
    pub spoof_machine_guid: String,
}

/// 清理结果
#[derive(Debug, Clone)]
pub struct QoderCleanResult {
    pub deleted: Vec<String>,
}

/// 准备换号环境参数
#[derive(Debug, Clone)]
pub struct QoderPrepareParams {
    pub install_dir: String,
    pub exe_path: String,
    pub no_proxy: bool,
    pub auto_start: bool,
    pub new_user_id: Option<String>,
    pub nic_bind: Option<NicBindInfo>,
}

/// 网卡绑定信息
#[derive(Debug, Clone)]
pub struct NicBindInfo {
    pub ip: String,
}

/// 准备换号环境结果
#[derive(Debug, Clone)]
pub struct QoderPrepareResult {
    pub success: bool,
    pub message: String,
    pub fingerprint: Option<String>,
    pub chat_backed_up: bool,
    pub chat_restored: usize,
    pub chat_rewritten: usize,
    pub chat_rewrite_note: String,
    pub deleted_ids: Vec<String>,
}

// ============================================================================
// 常量
// ============================================================================

/// 需要清理的旧 DLL 文件列表
const LEGACY_DLL_FILES: &[&str] = &[
    "libqthelper_old.dll",
    "version_old.dll",
];

/// 需要清理的组件文件
const SPOOF_COMPONENT_FILES: &[&str] = &[
    "spoof-config.ini.bak",
    "spoof-fingerprint.bin.bak",
];

/// macOS 临时目录
const MAC_FAKEBIN_DIR: &str = "/tmp/ironman-fakebin";

/// Qoder 数据目录名
const QODER_DATA_DIR: &str = "Qoder";

// ============================================================================
// QoderProcessManager — 进程管理
// ============================================================================

/// Qoder 进程管理器
pub struct QoderProcessManager;

impl QoderProcessManager {
    /// 获取 Qoder 进程 PID
    pub fn get_pid() -> Option<u32> {
        if cfg!(target_os = "macos") {
            Self::get_pid_mac()
        } else {
            Self::get_pid_windows()
        }
    }

    /// Windows: 通过 tasklist 获取 PID
    fn get_pid_windows() -> Option<u32> {
        match Command::new("tasklist")
            .args(&[
                "/FI", "IMAGENAME eq Qoder.exe",
                "/FO", "CSV",
                "/NH",
            ])
            .output()
        {
            Ok(output) => {
                let stdout = String::from_utf8_lossy(&output.stdout);
                if let Some(caps) = regex_find_pid(&stdout) {
                    Some(caps)
                } else {
                    None
                }
            }
            Err(_) => None,
        }
    }

    /// macOS: 通过 pgrep 获取 PID
    fn get_pid_mac() -> Option<u32> {
        match Command::new("pgrep")
            .args(&["-f", "Qoder"])
            .output()
        {
            Ok(output) => {
                let stdout = String::from_utf8_lossy(&output.stdout);
                let first_line = stdout.trim().lines().next()?;
                first_line.trim().parse().ok()
            }
            Err(_) => None,
        }
    }

    /// 检测 Qoder 是否正在运行
    pub fn is_running() -> bool {
        Self::get_pid().is_some()
    }

    /// 启动 Qoder
    ///
    /// Windows: explorer.exe 启动
    /// macOS: 带 DYLD_INSERT_LIBRARIES 环境变量启动 (spoof模式) 或 open 命令
    pub fn start(exe_path: &str, with_spoof: bool) {
        if cfg!(target_os = "macos") {
            Self::start_mac(exe_path, with_spoof);
        } else {
            Self::start_windows(exe_path);
        }
    }

    /// Windows 启动
    fn start_windows(exe_path: &str) {
        info!("[QoderProcessManager] Windows 启动: {}", exe_path);
        match Command::new("explorer.exe")
            .arg(exe_path)
            .env_remove("http_proxy")
            .env_remove("HTTP_PROXY")
            .env_remove("https_proxy")
            .env_remove("HTTPS_PROXY")
            .env_remove("all_proxy")
            .env_remove("ALL_PROXY")
            .spawn()
        {
            Ok(_) => info!("[QoderProcessManager] 已启动"),
            Err(e) => warn!("[QoderProcessManager] 启动失败: {}", e),
        }
    }

    /// macOS 启动
    fn start_mac(exe_path: &str, with_spoof: bool) {
        if with_spoof {
            // 带 spoof 库启动
            let spoof_lib = get_spoof_dylib_path();
            let mut env_vars: HashMap<String, String> = std::env::vars().collect();

            if let Some(ref lib_path) = spoof_lib {
                env_vars.insert(
                    "DYLD_INSERT_LIBRARIES".to_string(),
                    lib_path.clone(),
                );
            }
            env_vars.insert(
                "PATH".to_string(),
                format!("/tmp/ironman-fakebin:/usr/bin:{}", std::env::var("PATH").unwrap_or_default()),
            );

            let electron_path = if exe_path.ends_with(".app") {
                Path::new(exe_path)
                    .join("Contents/MacOS/Electron")
                    .to_string_lossy()
                    .to_string()
            } else {
                exe_path.to_string()
            };

            info!("[QoderProcessManager] macOS spoof 启动: {}", electron_path);
            match Command::new(&electron_path)
                .args(&["--disable-gpu-sandbox", "--password-store=basic"])
                .envs(&env_vars)
                .spawn()
            {
                Ok(_) => info!("[QoderProcessManager] macOS spoof 已启动"),
                Err(e) => warn!("[QoderProcessManager] macOS spoof 启动失败: {}", e),
            }
        } else {
            // 普通启动
            let app_path = if exe_path.contains("/Contents/MacOS/Electron") {
                exe_path.replace("/Contents/MacOS/Electron", "")
            } else {
                exe_path.to_string()
            };

            info!("[QoderProcessManager] macOS 普通启动: {}", app_path);
            let result = if app_path.ends_with(".app") {
                Command::new("open")
                    .args(&["-n", &app_path])
                    .spawn()
            } else {
                Command::new("open")
                    .args(&["-n", "-a", "Qoder"])
                    .spawn()
            };

            match result {
                Ok(_) => info!("[QoderProcessManager] macOS 已启动"),
                Err(e) => warn!("[QoderProcessManager] macOS 启动失败: {}", e),
            }
        }
    }
}

/// 从 tasklist 输出中提取 PID
fn regex_find_pid(output: &str) -> Option<u32> {
    // 匹配 "Qoder.exe","PID" 格式
    for line in output.lines() {
        if let Some(pos) = line.to_lowercase().find("qoder.exe") {
            let rest = &line[pos..];
            // 找到 PID 数字
            let parts: Vec<&str> = rest.split(',').collect();
            if parts.len() >= 2 {
                let pid_str = parts[1].trim_matches('"').trim();
                if let Ok(pid) = pid_str.parse::<u32>() {
                    return Some(pid);
                }
            }
        }
    }
    None
}

// ============================================================================
// QoderFingerprintReader — 指纹读取
// ============================================================================

/// Qoder 指纹读取器
pub struct QoderFingerprintReader;

impl QoderFingerprintReader {
    /// 读取已部署的指纹 (从 spoof-fingerprint.bin)
    ///
    /// 文件格式: UTF-16LE 编码的字符串, 以双零字节终止
    pub fn read_fingerprint(install_dir: &str) -> String {
        let bin_path = Path::new(install_dir).join("spoof-fingerprint.bin");
        match std::fs::read(&bin_path) {
            Ok(data) => {
                // 查找双零终止符
                let mut end = 0;
                while end + 1 < data.len() {
                    if data[end] == 0 && data[end + 1] == 0 {
                        break;
                    }
                    end += 2;
                }
                // 解码 UTF-16LE
                let slice = &data[..end];
                let utf16_chars: Vec<u16> = slice
                    .chunks_exact(2)
                    .map(|chunk| u16::from_le_bytes([chunk[0], chunk[1]]))
                    .collect();
                String::from_utf16_lossy(&utf16_chars)
            }
            Err(_) => String::new(),
        }
    }

    /// 获取当前指纹信息 (通过 libqthelper genfp)
    pub fn get_current_fingerprint(install_dir: &str) -> Option<QoderFingerprintInfo> {
        let bin_path = Path::new(install_dir).join("spoof-fingerprint.bin");
        if !bin_path.exists() {
            return None;
        }

        let helper_path = get_libqthelper_path()?;
        if !helper_path.exists() {
            return None;
        }

        match Command::new(&helper_path)
            .arg("genfp")
            .output()
        {
            Ok(output) => {
                let stdout = String::from_utf8_lossy(&output.stdout);
                let mut info = QoderFingerprintInfo {
                    machine_guid: String::new(),
                    volume_serial: String::new(),
                    computer_name: String::new(),
                    mac_address: String::new(),
                    bin_path: bin_path.to_string_lossy().to_string(),
                };

                // 尝试解析 JSON 输出
                if let Ok(json) = serde_json::from_str::<serde_json::Value>(&stdout) {
                    if let Some(v) = json.get("machine_guid").and_then(|v| v.as_str()) {
                        info.machine_guid = v.to_string();
                    }
                    if let Some(v) = json.get("volume_serial").and_then(|v| v.as_str()) {
                        info.volume_serial = v.to_string();
                    }
                    if let Some(v) = json.get("computer_name").and_then(|v| v.as_str()) {
                        info.computer_name = v.to_string();
                    }
                    if let Some(v) = json.get("mac").and_then(|v| v.as_str()) {
                        info.mac_address = v.to_string();
                    }
                }

                Some(info)
            }
            Err(_) => None,
        }
    }
}

// ============================================================================
// QoderSpoofDeployer — Spoof 部署
// ============================================================================

/// Qoder Spoof 部署器
pub struct QoderSpoofDeployer;

impl QoderSpoofDeployer {
    /// 检查 spoof 状态
    pub fn check_sideload_status(install_dir: &str) -> QoderSideloadStatus {
        if cfg!(target_os = "macos") {
            let spoof_dylib = get_spoof_dylib_path();
            let dll_exists = spoof_dylib.as_ref().map_or(false, |p| Path::new(p).exists());
            QoderSideloadStatus {
                version_dll_exists: dll_exists,
                spoof_config_exists: true,
                fingerprint_bin_exists: true,
                ready: dll_exists,
            }
        } else {
            let version_dll = Path::new(install_dir).join("version.dll");
            let spoof_config = Path::new(install_dir).join("spoof-config.ini");
            let fingerprint_bin = Path::new(install_dir).join("spoof-fingerprint.bin");

            let version_exists = version_dll.exists();
            let config_exists = spoof_config.exists();

            QoderSideloadStatus {
                version_dll_exists: version_exists,
                spoof_config_exists: config_exists,
                fingerprint_bin_exists: fingerprint_bin.exists(),
                ready: version_exists && config_exists,
            }
        }
    }

    /// 读取 spoof 配置
    pub fn read_spoof_config(install_dir: &str) -> Option<QoderSpoofConfig> {
        let config_path = Path::new(install_dir).join("spoof-config.ini");
        if !config_path.exists() {
            return None;
        }

        let content = std::fs::read_to_string(&config_path).ok()?;
        let mut config = QoderSpoofConfig {
            enabled: "1".to_string(),
            fingerprint_bin: "spoof-fingerprint.bin".to_string(),
            libqthelper_dll: String::new(),
            user_data_dir: String::new(),
            nicbind_dll: String::new(),
            nicbind_source_ip: String::new(),
            no_proxy: "0".to_string(),
        };

        for line in content.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('[') || line.starts_with(';') || line.starts_with('#') {
                continue;
            }
            if let Some(eq_pos) = line.find('=') {
                let key = line[..eq_pos].trim();
                let value = line[eq_pos + 1..].trim();
                match key {
                    "enabled" => config.enabled = value.to_string(),
                    "fingerprintBin" => config.fingerprint_bin = value.to_string(),
                    "libqthelperDll" => config.libqthelper_dll = value.to_string(),
                    "userDataDir" => config.user_data_dir = value.to_string(),
                    "nicbindDll" => config.nicbind_dll = value.to_string(),
                    "nicbindSourceIP" => config.nicbind_source_ip = value.to_string(),
                    "noProxy" => config.no_proxy = value.to_string(),
                    _ => {}
                }
            }
        }

        Some(config)
    }

    /// 写入 spoof 配置
    pub fn write_spoof_config(install_dir: &str, config: &QoderSpoofConfig) {
        let config_path = Path::new(install_dir).join("spoof-config.ini");
        let content = format!(
            "[General]\n\
             enabled={}\n\
             fingerprintBin={}\n\
             libqthelperDll={}\n\
             userDataDir={}\n\
             nicbindDll={}\n\
             nicbindSourceIP={}\n\
             noProxy={}\n",
            config.enabled,
            config.fingerprint_bin,
            config.libqthelper_dll,
            config.user_data_dir,
            config.nicbind_dll,
            config.nicbind_source_ip,
            config.no_proxy,
        );
        let _ = std::fs::write(&config_path, content);
    }

    /// 部署 spoof (跨平台入口)
    pub fn deploy(install_dir: &str) -> QoderDeployResult {
        if cfg!(target_os = "macos") {
            Self::deploy_mac(install_dir)
        } else {
            Self::deploy_windows(install_dir)
        }
    }

    /// Windows DLL 侧载部署
    fn deploy_windows(install_dir: &str) -> QoderDeployResult {
        let source_dll = get_version_dll_source();
        let source_path = match source_dll {
            Some(p) => p,
            None => {
                return QoderDeployResult {
                    success: false,
                    message: "version.dll 源文件不存在".to_string(),
                };
            }
        };

        let target_dll = Path::new(install_dir).join("version.dll");

        // 复制 version.dll
        if let Err(e) = copy_file_safe(&source_path, &target_dll) {
            return QoderDeployResult {
                success: false,
                message: format!("复制 version.dll 失败: {}", e),
            };
        }

        if !target_dll.exists() {
            return QoderDeployResult {
                success: false,
                message: format!("version.dll 部署失败: {}", target_dll.display()),
            };
        }

        // 清理旧 DLL
        for old_dll in LEGACY_DLL_FILES {
            let old_path = Path::new(install_dir).join(old_dll);
            if old_path.exists() {
                let _ = std::fs::remove_file(&old_path);
            }
        }

        // 复制 nicbind.dll
        if let Some(nicbind_src) = get_nicbind_dll_source() {
            let nicbind_target = Path::new(install_dir).join("nicbind.dll");
            let _ = copy_file_safe(&nicbind_src, &nicbind_target);
        }

        // 写入默认配置 (如果已有则保留现有配置)
        let config_path = Path::new(install_dir).join("spoof-config.ini");
        if config_path.exists() {
            // 保留现有配置，只刷新文件
            Self::refresh_spoof_files(install_dir);
        } else {
            let libqthelper = get_libqthelper_dll_name();
            let config = QoderSpoofConfig {
                enabled: "1".to_string(),
                fingerprint_bin: "spoof-fingerprint.bin".to_string(),
                libqthelper_dll: libqthelper,
                user_data_dir: String::new(),
                nicbind_dll: String::new(),
                nicbind_source_ip: String::new(),
                no_proxy: "0".to_string(),
            };
            Self::write_spoof_config(install_dir, &config);
        }

        // 刷新所有安装目录的文件
        Self::refresh_spoof_files(install_dir);

        QoderDeployResult {
            success: true,
            message: "DLL 侧载部署成功".to_string(),
        }
    }

    /// macOS spoof 部署 (codesign + fake scripts)
    fn deploy_mac(install_dir: &str) -> QoderDeployResult {
        let spoof_dylib = match get_spoof_dylib_path() {
            Some(p) => p,
            None => {
                return QoderDeployResult {
                    success: false,
                    message: "spoof.dylib 不存在".to_string(),
                };
            }
        };

        // 创建 fakebin 目录
        let fakebin_dir = Path::new(MAC_FAKEBIN_DIR);
        let _ = std::fs::create_dir_all(fakebin_dir);

        // 复制 fake 脚本
        let app_dir = get_app_resources_dir();
        if let Some(ref dir) = app_dir {
            for script_name in &["fake_ioreg.sh", "fake_system_profiler.sh"] {
                let src = Path::new(dir).join(script_name);
                let bin_name = script_name
                    .replace("fake_", "")
                    .replace(".sh", "");
                let dest = fakebin_dir.join(&bin_name);
                if src.exists() {
                    let _ = std::fs::copy(&src, &dest);
                    // chmod 755
                    #[cfg(unix)]
                    {
                        use std::os::unix::fs::PermissionsExt;
                        let _ = std::fs::set_permissions(&dest, std::fs::Permissions::from_mode(0o755));
                    }
                }
            }
        }

        // 写入 entitlements plist
        let plist_path = "/tmp/ironman_entitlements.plist";
        let plist_content = r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>com.apple.security.cs.allow-unsigned-executable-memory</key><true/>
  <key>com.apple.security.cs.disable-library-validation</key><true/>
  <key>com.apple.security.cs.allow-jit</key><true/>
  <key>com.apple.security.cs.allow-dyld-environment-variables</key><true/>
</dict>
</plist>"#;
        let _ = std::fs::write(plist_path, plist_content);

        // Codesign Electron 二进制
        let electron_path = Path::new(install_dir).join("Contents/MacOS/Electron");
        if electron_path.exists() {
            let _ = Command::new("codesign")
                .args(&[
                    "--force", "--sign", "-",
                    "--entitlements", plist_path,
                    &electron_path.to_string_lossy(),
                ])
                .output();
        }

        // Codesign Qoder CLI 二进制
        let cli_paths = [
            Path::new(install_dir)
                .join("Contents/Resources/app/resources/bin/aarch64_darwin/Qoder"),
            get_qoder_data_dir().join("bin/aarch64_darwin/Qoder"),
        ];
        for cli_path in &cli_paths {
            if cli_path.exists() {
                let _ = Command::new("codesign")
                    .args(&[
                        "--force", "--deep", "--sign", "-",
                        "--entitlements", plist_path,
                        &cli_path.to_string_lossy(),
                    ])
                    .output();
            }
        }

        QoderDeployResult {
            success: true,
            message: "macOS spoof 部署成功 (codesign + fake scripts)".to_string(),
        }
    }

    /// 刷新 spoof 文件到所有安装目录
    fn refresh_spoof_files(install_dir: &str) {
        let install_path = Path::new(install_dir);

        // 复制核心文件
        let files_to_copy = [
            "version.dll",
            "spoof-config.ini",
            "spoof-fingerprint.bin",
            "nicbind.dll",
        ];

        // 获取所有安装目录
        let extra_dirs = get_all_qoder_install_dirs();
        for extra_dir in &extra_dirs {
            let extra_path = Path::new(extra_dir);
            if !extra_path.exists() || extra_path == install_path {
                continue;
            }

            // 复制核心文件
            for file_name in &files_to_copy {
                let src = install_path.join(file_name);
                let dst = extra_path.join(file_name);
                if src.exists() {
                    let _ = copy_file_safe(&src, &dst);
                }
            }

            // 清理旧文件
            for old_file in LEGACY_DLL_FILES {
                let old_path = extra_path.join(old_file);
                if old_path.exists() {
                    let _ = std::fs::remove_file(&old_path);
                }
            }
        }
    }

    /// 恢复官方状态
    pub async fn restore_official(install_dir: &str) -> QoderCleanResult {
        let mut deleted = Vec::new();

        // 清理临时文件 (macOS)
        if cfg!(target_os = "macos") {
            for path in &[
                MAC_FAKEBIN_DIR,
                "/tmp/ironman-session-identity",
                "/tmp/ironman-session-diskserial",
                "/tmp/ironman-hook-identity.env",
            ] {
                let p = Path::new(path);
                if p.exists() {
                    let _ = std::fs::remove_dir_all(p);
                    deleted.push(Path::new(path).file_name()
                        .map_or(path.to_string(), |n| n.to_string_lossy().to_string()));
                }
            }

            return QoderCleanResult { deleted };
        }

        // Windows: 清理所有安装目录的组件文件
        let component_files = [
            "version.dll",
            "spoof-config.ini",
            "spoof-fingerprint.bin",
            "nicbind.dll",
        ];

        let all_dirs = get_all_qoder_install_dirs();
        let mut dirs_to_clean = vec![install_dir.to_string()];
        for d in &all_dirs {
            if d != install_dir {
                dirs_to_clean.push(d.clone());
            }
        }

        for dir in &dirs_to_clean {
            let dir_path = Path::new(dir);
            if !dir_path.exists() {
                continue;
            }

            for file_name in &component_files {
                let file_path = dir_path.join(file_name);
                if file_path.exists() {
                    let _ = std::fs::remove_file(&file_path);
                    let relative = if dir == install_dir {
                        file_name.to_string()
                    } else {
                        format!("{}/{}", dir.replace(install_dir, "."), file_name)
                    };
                    deleted.push(relative);
                }
            }

            for old_file in LEGACY_DLL_FILES {
                let old_path = dir_path.join(old_file);
                if old_path.exists() {
                    let _ = std::fs::remove_file(&old_path);
                    deleted.push(old_file.to_string());
                }
            }
        }

        QoderCleanResult { deleted }
    }
}

// ============================================================================
// QoderCleaner — 本地数据清理
// ============================================================================

/// Qoder 本地数据清理器
pub struct QoderCleaner;

impl QoderCleaner {
    /// 清理 state.vscdb 中的机器标识
    pub fn clean_state_vscdb(db_path: &str) -> Vec<String> {
        let mut deleted = Vec::new();

        let keys_to_delete = [
            "storage.serviceMachineId",
            "telemetry.machineId",
            "telemetry.macMachineId",
            "telemetry.devDeviceId",
            "telemetry.sqmId",
        ];

        let patterns_to_delete = [
            "secret://aicoding.auth.%",
            "%secret.local.machine.variables%",
        ];

        // 尝试使用 rusqlite
        match open_sqlite_db(db_path) {
            Some(conn) => {
                for key in &keys_to_delete {
                    match conn.execute(
                        &format!("DELETE FROM ItemTable WHERE key = '{}'", key),
                        [],
                    ) {
                        Ok(changes) if changes > 0 => {
                            deleted.push(key.to_string());
                        }
                        _ => {}
                    }
                }

                for pattern in &patterns_to_delete {
                    match conn.execute(
                        &format!("DELETE FROM ItemTable WHERE key LIKE '{}'", pattern),
                        [],
                    ) {
                        Ok(changes) if changes > 0 => {
                            deleted.push(pattern.to_string());
                        }
                        _ => {}
                    }
                }

                // 重置 firstLaunch
                let _ = conn.execute(
                    "INSERT OR REPLACE INTO ItemTable (key, value) VALUES ('qoder.firstLaunch', 'true')",
                    [],
                );

                // WAL checkpoint
                let _ = conn.pragma_update(None, "wal_checkpoint", "TRUNCATE");
            }
            None => {
                // 降级到 sqlite3 CLI
                let mut sql_commands = Vec::new();
                for key in &keys_to_delete {
                    sql_commands.push(format!("DELETE FROM ItemTable WHERE key = '{}';", key));
                }
                for pattern in &patterns_to_delete {
                    sql_commands.push(format!("DELETE FROM ItemTable WHERE key LIKE '{}';", pattern));
                }
                sql_commands.push(
                    "INSERT OR REPLACE INTO ItemTable (key, value) VALUES ('qoder.firstLaunch', 'true');".to_string()
                );

                match Command::new("sqlite3")
                    .arg(db_path)
                    .arg(sql_commands.join(" "))
                    .output()
                {
                    Ok(_) => deleted.push("state.vscdb (via sqlite3 cli)".to_string()),
                    Err(_) => {
                        // 最后手段: 删除整个文件
                        if Path::new(db_path).exists() {
                            let _ = std::fs::remove_file(db_path);
                            deleted.push("state.vscdb (full delete)".to_string());
                        }
                    }
                }
            }
        }

        deleted
    }

    /// 清理 storage.json 中的机器标识
    pub fn clean_storage_json(json_path: &str) -> Vec<String> {
        let mut deleted = Vec::new();

        let keys_to_delete = [
            "storage.serviceMachineId",
            "telemetry.machineId",
            "telemetry.macMachineId",
            "telemetry.devDeviceId",
            "telemetry.sqmId",
        ];

        match std::fs::read_to_string(json_path) {
            Ok(content) => {
                match serde_json::from_str::<serde_json::Value>(&content) {
                    Ok(mut json) => {
                        if let Some(obj) = json.as_object_mut() {
                            for key in &keys_to_delete {
                                if obj.remove(*key).is_some() {
                                    deleted.push(key.to_string());
                                }
                            }
                        }
                        let _ = std::fs::write(json_path, serde_json::to_string_pretty(&json).unwrap_or_default());
                    }
                    Err(_) => {
                        deleted.push("storage.json (parse failed, skipped)".to_string());
                    }
                }
            }
            Err(_) => {}
        }

        deleted
    }

    /// 清理所有本地数据
    pub fn clean_all_local_data() -> QoderCleanResult {
        let mut deleted = Vec::new();
        let data_dir = get_qoder_data_dir();

        // 清理 SharedClientCache/cache
        let cache_dir = data_dir.join("SharedClientCache/cache");
        if cache_dir.exists() {
            let _ = std::fs::remove_dir_all(&cache_dir);
            deleted.push("SharedClientCache/cache".to_string());
        }

        // 清理所有安装目录的 machine_token.json
        for (i, dir) in get_all_qoder_install_dirs().iter().enumerate() {
            let token_path = Path::new(dir)
                .join("resources/app/resources/cache/machine_token.json");
            if token_path.exists() {
                let _ = std::fs::remove_file(&token_path);
                let label = if i == 0 {
                    "machine_token.json".to_string()
                } else {
                    format!("install/_/machine_token.json")
                };
                deleted.push(label);
            }
        }

        // 清理认证和缓存文件
        let files_to_clean = [
            data_dir.join(".auth/id"),
            data_dir.join("cache/machine_token.json"),
            data_dir.join("machineid"),
            data_dir.join("Preferences"),
        ];

        for file_path in &files_to_clean {
            if file_path.exists() {
                let name = file_path.file_name()
                    .map_or("unknown".to_string(), |n| n.to_string_lossy().to_string());
                let _ = std::fs::remove_file(file_path);
                deleted.push(name);
            }
        }

        // 清理 state.vscdb
        let vscdb_path = data_dir.join("User/globalStorage/state.vscdb");
        if vscdb_path.exists() {
            let vscdb_deleted = Self::clean_state_vscdb(&vscdb_path.to_string_lossy());
            for item in vscdb_deleted {
                deleted.push(format!("vscdb:{}", item));
            }
        }

        // 清理 storage.json
        let storage_path = data_dir.join("User/globalStorage/storage.json");
        if storage_path.exists() {
            let json_deleted = Self::clean_storage_json(&storage_path.to_string_lossy());
            for item in json_deleted {
                deleted.push(format!("json:{}", item));
            }
        }

        // 清理备份文件
        let global_storage = data_dir.join("User/globalStorage");
        if global_storage.exists() {
            if let Ok(entries) = std::fs::read_dir(&global_storage) {
                for entry in entries.flatten() {
                    let name = entry.file_name().to_string_lossy().to_string();
                    if name.starts_with("state.vscdb.bak") || name.starts_with("storage.json.bak") {
                        let _ = std::fs::remove_file(entry.path());
                        deleted.push(name);
                    }
                }
            }
        }

        // 清理 Session Storage 和 Local Storage
        for dir_name in &["Session Storage", "Local Storage"] {
            let dir_path = data_dir.join(dir_name);
            if dir_path.exists() {
                let _ = std::fs::remove_dir_all(&dir_path);
                deleted.push(dir_name.to_string());
            }
        }

        QoderCleanResult { deleted }
    }
}

// ============================================================================
// QoderNetworkDetector — 网络检测
// ============================================================================

/// Qoder 网络检测器
pub struct QoderNetworkDetector;

impl QoderNetworkDetector {
    /// 获取网卡列表 (Windows)
    pub fn list_windows_nics() -> Vec<NicInfo> {
        let ps_script = vec![
            "$ProgressPreference = 'SilentlyContinue'",
            "$InformationPreference = 'SilentlyContinue'",
            "$WarningPreference = 'SilentlyContinue'",
            "[Console]::OutputEncoding = [System.Text.Encoding]::UTF8",
            "$result = Get-NetAdapter | ForEach-Object {",
            "  $ip = (Get-NetIPAddress -InterfaceIndex $_.ifIndex -AddressFamily IPv4 -ErrorAction SilentlyContinue | Select-Object -First 1).IPAddress",
            "  [PSCustomObject]@{",
            "    Name = $_.Name",
            "    Status = [string]$_.Status",
            "    MacAddress = $_.MacAddress",
            "    InterfaceDescription = $_.InterfaceDescription",
            "    IP = if($ip){$ip}else{\"\"}",
            "  }",
            "}",
            "$result | ConvertTo-Json -Compress",
        ].join("\n");

        let encoded = base64_encode_utf16le(&ps_script);

        match Command::new("powershell")
            .args(&[
                "-NoLogo", "-NoProfile", "-NonInteractive",
                "-ExecutionPolicy", "Bypass",
                "-EncodedCommand", &encoded,
            ])
            .output()
        {
            Ok(output) => {
                let stdout = String::from_utf8_lossy(&output.stdout).trim().to_string();
                if stdout.is_empty() {
                    return Vec::new();
                }

                // 找到最后一个 JSON 数组/对象
                let json_str = match stdout.rfind('[').or_else(|| stdout.rfind('{')) {
                    Some(pos) => &stdout[pos..],
                    None => return Vec::new(),
                };

                match serde_json::from_str::<serde_json::Value>(json_str) {
                    Ok(json) => {
                        let arr = if json.is_array() {
                            json.as_array().unwrap().clone()
                        } else {
                            vec![json]
                        };

                        arr.iter().map(|item| {
                            let status_str = item.get("Status")
                                .and_then(|v| v.as_str())
                                .unwrap_or("");
                            NicInfo {
                                name: item.get("Name").and_then(|v| v.as_str()).unwrap_or("").to_string(),
                                ip: item.get("IP").and_then(|v| v.as_str()).unwrap_or("").to_string(),
                                status: normalize_adapter_status(status_str),
                                enabled: status_str == "Up",
                                mac: item.get("MacAddress").and_then(|v| v.as_str()).unwrap_or("").to_string(),
                                nic_type: item.get("InterfaceDescription").and_then(|v| v.as_str()).unwrap_or("").to_string(),
                            }
                        }).collect()
                    }
                    Err(_) => Vec::new(),
                }
            }
            Err(_) => Vec::new(),
        }
    }

    /// 获取网卡列表 (macOS)
    pub fn list_mac_nics() -> Vec<NicInfo> {
        match Command::new("ifconfig")
            .arg("-a")
            .output()
        {
            Ok(output) => {
                let stdout = String::from_utf8_lossy(&output.stdout).to_string();
                let mut nics = Vec::new();
                let blocks: Vec<&str> = split_ifconfig_blocks(&stdout);

                for block in blocks {
                    if let Some(name_match) = regex_capture_ifname(block) {
                        if name_match == "lo0" {
                            continue;
                        }

                        let ip = regex_capture_inet(block).unwrap_or_default();
                        let mac = regex_capture_ether(block).unwrap_or_default();
                        let is_up = block.contains("\n\tUP\t") || block.contains("UP ");

                        nics.push(NicInfo {
                            name: name_match.clone(),
                            ip,
                            status: if is_up {
                                if !name_match.is_empty() { "Up".to_string() } else { "Disconnected".to_string() }
                            } else {
                                "Down".to_string()
                            },
                            enabled: is_up,
                            mac,
                            nic_type: name_match,
                        });
                    }
                }

                nics
            }
            Err(_) => Vec::new(),
        }
    }

    /// 获取网卡列表 (跨平台)
    pub fn list_nics() -> Vec<NicInfo> {
        if cfg!(target_os = "windows") {
            Self::list_windows_nics()
        } else {
            Self::list_mac_nics()
        }
    }

    /// 检测代理泄露 (Windows)
    pub async fn detect_proxy_leak() -> Option<ProxyLeakResult> {
        if !cfg!(target_os = "windows") {
            return None;
        }

        let ps_script = vec![
            "$ErrorActionPreference = 'SilentlyContinue'",
            "$ProgressPreference = 'SilentlyContinue'",
            "$all = Get-CimInstance Win32_Process | Select-Object ProcessId,ParentProcessId,Name",
            "$seed = $all | Where-Object { $_.Name -match 'qoder|cosy' }",
            "$tree = New-Object 'System.Collections.Generic.HashSet[int]'",
            "foreach ($p in $seed) { [void]$tree.Add([int]$p.ProcessId) }",
            "$changed = $true",
            "while ($changed) { $changed = $false; foreach ($p in $all) { if ($p.ParentProcessId -and $tree.Contains([int]$p.ParentProcessId) -and -not $tree.Contains([int]$p.ProcessId)) { [void]$tree.Add([int]$p.ProcessId); $changed = $true } } }",
            "$pids = @($tree)",
            "$conns = @()",
            "if ($pids.Count -gt 0) { $conns = Get-NetTCPConnection -OwningProcess $pids -ErrorAction SilentlyContinue | Where-Object { $_.State -ne 'Listen' } }",
            "$pub = $conns | Where-Object { $_.RemoteAddress -notmatch '^(127\\.|::1|0\\.0\\.0\\.0|fe80|169\\.254\\.|10\\.|192\\.168\\.|172\\.(1[6-9]|2[0-9]|3[01])\\.|224\\.|239\\.|::$)' }",
            "$proxy = $conns | Where-Object { $_.RemoteAddress -match '^127\\.|^::1' }",
            "$exitIps = @{}",
            "foreach ($c in $pub) { $k = [string]$c.LocalAddress; if ($exitIps.ContainsKey($k)) { $exitIps[$k]++ } else { $exitIps[$k] = 1 } }",
            "$proxyDetail = @($proxy | ForEach-Object { [string]$_.RemoteAddress + ':' + [string]$_.RemotePort })",
            "[PSCustomObject]@{ pidCount = $pids.Count; publicConns = @($pub).Count; exitIps = $exitIps; proxyLeakCount = @($proxy).Count; proxyLeakDetail = $proxyDetail } | ConvertTo-Json -Compress -Depth 4",
        ].join("\n");

        let encoded = base64_encode_utf16le(&ps_script);

        match Command::new("powershell")
            .args(&[
                "-NoLogo", "-NoProfile", "-NonInteractive",
                "-ExecutionPolicy", "Bypass",
                "-EncodedCommand", &encoded,
            ])
            .output()
        {
            Ok(output) => {
                let stdout = String::from_utf8_lossy(&output.stdout).trim().to_string();
                if stdout.is_empty() {
                    return None;
                }

                // 找到 JSON
                let json_str = match stdout.rfind('{') {
                    Some(pos) => &stdout[pos..],
                    None => return None,
                };

                match serde_json::from_str::<serde_json::Value>(json_str) {
                    Ok(json) => {
                        let exit_ips = if let Some(obj) = json.get("exitIps").and_then(|v| v.as_object()) {
                            obj.iter()
                                .map(|(k, v)| (k.clone(), v.as_u64().unwrap_or(0) as usize))
                                .collect()
                        } else {
                            HashMap::new()
                        };

                        let proxy_detail = if let Some(arr) = json.get("proxyLeakDetail").and_then(|v| v.as_array()) {
                            arr.iter()
                                .map(|v| v.as_str().unwrap_or("").to_string())
                                .collect()
                        } else if let Some(s) = json.get("proxyLeakDetail").and_then(|v| v.as_str()) {
                            vec![s.to_string()]
                        } else {
                            Vec::new()
                        };

                        Some(ProxyLeakResult {
                            pid_count: json.get("pidCount").and_then(|v| v.as_u64()).unwrap_or(0) as usize,
                            public_conns: json.get("publicConns").and_then(|v| v.as_u64()).unwrap_or(0) as usize,
                            exit_ips,
                            proxy_leak_count: json.get("proxyLeakCount").and_then(|v| v.as_u64()).unwrap_or(0) as usize,
                            proxy_leak_detail: proxy_detail,
                        })
                    }
                    Err(_) => None,
                }
            }
            Err(_) => None,
        }
    }

    /// 获取公网 IP
    pub async fn fetch_public_ip(bind_ip: Option<&str>) -> PublicIpResult {
        let services = vec![
            ("api.ipify.org", "/", true),
            ("api.ipify.org", "/", false),
            ("ifconfig.me", "/ip", false),
            ("icanhazip.com", "/", true),
            ("ip.sb", "/", false),
        ];

        // 清除代理环境变量
        let saved_proxies = save_and_clear_proxy_env();

        for (hostname, path, use_ssl) in &services {
            debug!("[fetchPublicIp] 尝试 {} {}{}", if *use_ssl { "HTTPS" } else { "HTTP" }, hostname, 
                bind_ip.map_or(String::new(), |ip| format!(" (bind {})", ip)));

            let result = fetch_ip_from_service(hostname, *path, *use_ssl, bind_ip).await;
            if let Some(ip) = result {
                restore_proxy_env(&saved_proxies);
                return PublicIpResult { ip, error: String::new() };
            }
        }

        restore_proxy_env(&saved_proxies);
        PublicIpResult {
            ip: String::new(),
            error: "所有 IP 检测服务均不可达".to_string(),
        }
    }

    /// 查询 Qoder 额度
    pub async fn query_usage(device_token: &str) -> Result<QoderUsageInfo, String> {
        if device_token.trim().is_empty() {
            return Err("缺少 device_token".to_string());
        }

        // 清除代理
        let saved_proxies = save_and_clear_proxy_env();

        let result = fetch_qoder_usage(device_token).await;

        restore_proxy_env(&saved_proxies);
        result
    }
}

// ============================================================================
// QoderHealthChecker — 健康检查
// ============================================================================

/// Qoder 健康检查器
pub struct QoderHealthChecker;

impl QoderHealthChecker {
    /// 执行完整健康检查
    pub async fn check(install_dir: &str) -> QoderHealthResult {
        let mut items = Vec::new();
        let mut current_ip = String::new();

        // 1. 检查安装路径
        let exe_path = find_qoder_exe();
        if exe_path.is_none() {
            items.push(QoderHealthItem {
                key: "path".to_string(),
                label: "Qoder 安装路径".to_string(),
                status: "fail".to_string(),
                detail: "未找到 Qoder，请先在上方选择安装目录".to_string(),
            });
            return QoderHealthResult { items, current_ip };
        }

        // 2. 检查运行组件
        let status = QoderSpoofDeployer::check_sideload_status(install_dir);
        if status.version_dll_exists && status.spoof_config_exists {
            items.push(QoderHealthItem {
                key: "deploy".to_string(),
                label: "运行组件".to_string(),
                status: "ok".to_string(),
                detail: "已就绪".to_string(),
            });
        } else {
            items.push(QoderHealthItem {
                key: "deploy".to_string(),
                label: "运行组件".to_string(),
                status: "fail".to_string(),
                detail: "运行组件未就绪，点\"一键换号\"会自动修复".to_string(),
            });
        }

        // 3. 检查账号隔离 (hook 状态)
        let pid = QoderProcessManager::get_pid();
        if pid.is_none() {
            items.push(QoderHealthItem {
                key: "hook".to_string(),
                label: "账号隔离".to_string(),
                status: "warn".to_string(),
                detail: "Qoder 未运行，换号或打开 Qoder 后再检测".to_string(),
            });
        } else {
            let pid_val = pid.unwrap();
            // 检测 hook 状态
            let hook_result = check_hook_status(pid_val, install_dir);
            match hook_result {
                Some(hook) => {
                    let fingerprint = QoderFingerprintReader::read_fingerprint(install_dir);
                    let fp_match = !fingerprint.is_empty()
                        && !hook.spoof_machine_guid.is_empty()
                        && fingerprint.to_lowercase() == hook.spoof_machine_guid.to_lowercase();

                    if hook.dll_loaded && hook.api_hooked && fp_match {
                        items.push(QoderHealthItem {
                            key: "hook".to_string(),
                            label: "账号隔离".to_string(),
                            status: "ok".to_string(),
                            detail: "已生效".to_string(),
                        });
                    } else if !hook.dll_loaded || !hook.api_hooked {
                        items.push(QoderHealthItem {
                            key: "hook".to_string(),
                            label: "账号隔离".to_string(),
                            status: "fail".to_string(),
                            detail: "没生效，通常是被杀毒软件拦了——把无忧小助手和 Qoder 加入杀软白名单再试".to_string(),
                        });
                    } else {
                        items.push(QoderHealthItem {
                            key: "hook".to_string(),
                            label: "账号隔离".to_string(),
                            status: "warn".to_string(),
                            detail: "换号环境数据异常，请重新点一次\"一键换号\"".to_string(),
                        });
                    }
                }
                None => {
                    items.push(QoderHealthItem {
                        key: "hook".to_string(),
                        label: "账号隔离".to_string(),
                        status: "warn".to_string(),
                        detail: "检测失败，请以管理员身份运行无忧小助手".to_string(),
                    });
                }
            }

            // 4. 检查网络出口
            let config = QoderSpoofDeployer::read_spoof_config(install_dir);
            let bind_ip = config
                .as_ref()
                .map(|c| c.nicbind_source_ip.trim().to_string())
                .unwrap_or_default();

            let leak_result = QoderNetworkDetector::detect_proxy_leak().await;

            match &leak_result {
                None => {
                    items.push(QoderHealthItem {
                        key: "ip".to_string(),
                        label: "网络出口".to_string(),
                        status: "warn".to_string(),
                        detail: "网络连接检测失败，请以管理员身份运行无忧小助手后重试".to_string(),
                    });
                }
                Some(leak) => {
                    if leak.proxy_leak_count > 0 {
                        items.push(QoderHealthItem {
                            key: "ip".to_string(),
                            label: "网络出口".to_string(),
                            status: "fail".to_string(),
                            detail: format!(
                                "检测到 {} 条流量走了本地代理(Clash/VPN)，会导致 IP 泄露、拿不到额度 —— 请彻底关掉 Clash/VPN 后重开 Qoder",
                                leak.proxy_leak_count
                            ),
                        });
                    } else if !bind_ip.is_empty() {
                        let other_ips: Vec<&String> = leak.exit_ips.keys()
                            .filter(|ip| *ip != &bind_ip)
                            .collect();

                        if !other_ips.is_empty() {
                            let total: usize = other_ips.iter()
                                .map(|ip| leak.exit_ips.get(*ip).unwrap_or(&0))
                                .sum();
                            items.push(QoderHealthItem {
                                key: "ip".to_string(),
                                label: "网络出口".to_string(),
                                status: "fail".to_string(),
                                detail: format!(
                                    "检测到 {} 条流量没走指定网卡(从 {} 出)，存在 IP 泄露风险、可能导致额度被回收 —— 请重新绑定网卡后换号",
                                    total,
                                    other_ips.iter().map(|s| s.as_str()).collect::<Vec<_>>().join("、")
                                ),
                            });
                        } else if leak.public_conns == 0 {
                            let ip_result = QoderNetworkDetector::fetch_public_ip(Some(&bind_ip)).await;
                            current_ip = ip_result.ip.clone();
                            items.push(QoderHealthItem {
                                key: "ip".to_string(),
                                label: "网络出口".to_string(),
                                status: "ok".to_string(),
                                detail: if !current_ip.is_empty() {
                                    format!("已绑定指定网卡，预计出口 IP {}（Qoder 暂无活动连接）", current_ip)
                                } else {
                                    "已绑定指定网卡，Qoder 暂无活动连接".to_string()
                                },
                            });
                        } else {
                            let ip_result = QoderNetworkDetector::fetch_public_ip(Some(&bind_ip)).await;
                            current_ip = ip_result.ip.clone();
                            items.push(QoderHealthItem {
                                key: "ip".to_string(),
                                label: "网络出口".to_string(),
                                status: "ok".to_string(),
                                detail: if !current_ip.is_empty() {
                                    format!(
                                        "Qoder 全部 {} 条连接都走指定网卡，出口 IP {}，无泄露",
                                        leak.public_conns, current_ip
                                    )
                                } else {
                                    format!(
                                        "Qoder 全部 {} 条连接都走指定网卡，无泄露",
                                        leak.public_conns
                                    )
                                },
                            });
                        }
                    } else {
                        let ip_result = QoderNetworkDetector::fetch_public_ip(None).await;
                        current_ip = ip_result.ip.clone();
                        items.push(QoderHealthItem {
                            key: "ip".to_string(),
                            label: "网络出口".to_string(),
                            status: "warn".to_string(),
                            detail: format!(
                                "未绑定网卡，Qoder 走本机默认出口{} —— 建议换号时绑定一张干净网卡",
                                if !current_ip.is_empty() { format!(" IP {}", current_ip) } else { String::new() }
                            ),
                        });
                    }
                }
            }
        }

        QoderHealthResult { items, current_ip }
    }
}

// ============================================================================
// 准备换号环境
// ============================================================================

/// 准备 Qoder 换号环境
pub async fn prepare_switch_env(params: &QoderPrepareParams) -> QoderPrepareResult {
    info!("[Qoder] 准备换号环境: {}", params.install_dir);

    // 清理本地数据
    let clean_result = QoderCleaner::clean_all_local_data();

    // 部署 spoof
    let deploy_result = if cfg!(target_os = "macos") || !QoderSpoofDeployer::check_sideload_status(&params.install_dir).ready {
        QoderSpoofDeployer::deploy(&params.install_dir)
    } else {
        QoderDeployResult { success: true, message: "已就绪".to_string() }
    };

    // 写入 spoof 配置
    if cfg!(target_os = "windows") && deploy_result.success {
        let existing_config = QoderSpoofDeployer::read_spoof_config(&params.install_dir);
        let config = QoderSpoofConfig {
            enabled: "1".to_string(),
            fingerprint_bin: "spoof-fingerprint.bin".to_string(),
            libqthelper_dll: get_libqthelper_dll_name(),
            user_data_dir: String::new(),
            nicbind_dll: if params.nic_bind.is_some() { "nicbind.dll".to_string() } else { String::new() },
            nicbind_source_ip: params.nic_bind.as_ref().map_or(String::new(), |n| n.ip.clone()),
            no_proxy: if params.no_proxy { "1".to_string() } else { "0".to_string() },
        };
        // 保留已有的 nicbind 配置
        let final_config = if let Some(existing) = existing_config {
            QoderSpoofConfig {
                nicbind_dll: if config.nicbind_dll.is_empty() { existing.nicbind_dll } else { config.nicbind_dll },
                nicbind_source_ip: if config.nicbind_source_ip.is_empty() { existing.nicbind_source_ip } else { config.nicbind_source_ip },
                ..config
            }
        } else {
            config
        };
        QoderSpoofDeployer::write_spoof_config(&params.install_dir, &final_config);
    }

    // 刷新 spoof 文件
    if cfg!(target_os = "windows") && deploy_result.success {
        QoderSpoofDeployer::refresh_spoof_files_static(&params.install_dir);
    }

    // 生成指纹
    let fingerprint = generate_fingerprint(&params.install_dir);

    // 自动启动
    if params.auto_start {
        QoderProcessManager::start(&params.exe_path, cfg!(target_os = "macos"));
    }

    QoderPrepareResult {
        success: true,
        message: "换号环境已准备完成".to_string(),
        fingerprint,
        chat_backed_up: clean_result.deleted.is_empty(),
        chat_restored: 0,
        chat_rewritten: 0,
        chat_rewrite_note: String::new(),
        deleted_ids: clean_result.deleted,
    }
}

// ============================================================================
// 辅助函数
// ============================================================================

/// 获取 spoof.dylib 路径 (macOS)
fn get_spoof_dylib_path() -> Option<String> {
    let app_dir = get_app_resources_dir()?;
    let path = Path::new(&app_dir).join("spoof.dylib");
    if path.exists() {
        Some(path.to_string_lossy().to_string())
    } else {
        None
    }
}

/// 获取 version.dll 源文件路径
fn get_version_dll_source() -> Option<PathBuf> {
    let app_dir = get_app_resources_dir()?;
    let path = Path::new(&app_dir).join("version.dll");
    if path.exists() {
        Some(path)
    } else {
        None
    }
}

/// 获取 nicbind.dll 源文件路径
fn get_nicbind_dll_source() -> Option<PathBuf> {
    let app_dir = get_app_resources_dir()?;
    let path = Path::new(&app_dir).join("nicbind/nicbind.dll");
    if path.exists() {
        Some(path)
    } else {
        None
    }
}

/// 获取 libqthelper DLL 名称
fn get_libqthelper_dll_name() -> String {
    let app_dir = get_app_resources_dir();
    if let Some(dir) = app_dir {
        let path = Path::new(&dir).join("libqthelper.dll");
        if path.exists() {
            return "libqthelper.dll".to_string();
        }
    }
    String::new()
}

/// 获取 libqthelper 完整路径
fn get_libqthelper_path() -> Option<PathBuf> {
    let app_dir = get_app_resources_dir()?;
    let path = Path::new(&app_dir).join("libqthelper.dll");
    if path.exists() {
        Some(path)
    } else {
        // 尝试 macOS
        let path = Path::new(&app_dir).join("libqthelper.dylib");
        if path.exists() {
            Some(path)
        } else {
            None
        }
    }
}

/// 获取应用资源目录
fn get_app_resources_dir() -> Option<String> {
    // 尝试多个可能的路径
    let candidates = [
        std::env::current_exe().ok()?.parent()?.join("resources"),
        std::env::current_exe().ok()?.parent()?.parent()?.join("resources"),
    ];

    for candidate in &candidates {
        if candidate.exists() {
            return Some(candidate.to_string_lossy().to_string());
        }
    }

    // 使用环境变量
    std::env::var("APP_ROOT").ok().map(|root| {
        Path::new(&root).join("resources").to_string_lossy().to_string()
    })
}

/// 获取 Qoder 数据目录
fn get_qoder_data_dir() -> PathBuf {
    if cfg!(target_os = "macos") {
        dirs::home_dir()
            .unwrap_or_default()
            .join("Library/Application Support/Qoder")
    } else {
        PathBuf::from(
            std::env::var("APPDATA")
                .unwrap_or_else(|_| ".".to_string())
        ).join("Qoder")
    }
}

/// 获取所有 Qoder 安装目录
fn get_all_qoder_install_dirs() -> Vec<String> {
    let mut dirs = Vec::new();

    if cfg!(target_os = "windows") {
        if let Some(local_appdata) = std::env::var("LOCALAPPDATA").ok() {
            let base = Path::new(&local_appdata).join("Programs/Qoder");
            if base.exists() {
                dirs.push(base.to_string_lossy().to_string());
            }
            // 检查带下划线前缀的目录
            if let Ok(entries) = std::fs::read_dir(Path::new(&local_appdata).join("Programs")) {
                for entry in entries.flatten() {
                    let name = entry.file_name().to_string_lossy().to_string();
                    if name.starts_with("_") && name.contains("Qoder") {
                        dirs.push(entry.path().to_string_lossy().to_string());
                    }
                }
            }
        }
    }

    dirs
}

/// 查找 Qoder exe 路径
fn find_qoder_exe() -> Option<String> {
    if cfg!(target_os = "windows") {
        let candidates = [
            PathBuf::from(std::env::var("LOCALAPPDATA").ok()?)
                .join("Programs/Qoder/Qoder.exe"),
        ];
        for c in &candidates {
            if c.exists() {
                return Some(c.to_string_lossy().to_string());
            }
        }
        None
    } else {
        let path = Path::new("/Applications/Qoder.app");
        if path.exists() {
            Some(path.to_string_lossy().to_string())
        } else {
            None
        }
    }
}

/// 检测 hook 状态
fn check_hook_status(pid: u32, install_dir: &str) -> Option<HookCheckResult> {
    let helper = get_libqthelper_path()?;

    match Command::new(&helper)
        .args(&["checkhook", "--pid", &pid.to_string()])
        .output()
    {
        Ok(output) => {
            let stdout = String::from_utf8_lossy(&output.stdout);
            match serde_json::from_str::<serde_json::Value>(&stdout) {
                Ok(json) => Some(HookCheckResult {
                    dll_loaded: json.get("dllLoaded").and_then(|v| v.as_bool()).unwrap_or(false),
                    api_hooked: json.get("apiHooked").and_then(|v| v.as_bool()).unwrap_or(false),
                    spoof_machine_guid: json.get("spoofMachineGuid")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .to_string(),
                }),
                Err(_) => None,
            }
        }
        Err(_) => None,
    }
}

/// 生成指纹
fn generate_fingerprint(install_dir: &str) -> Option<String> {
    let helper = get_libqthelper_path()?;
    match Command::new(&helper)
        .arg("genfp")
        .output()
    {
        Ok(output) => {
            let stdout = String::from_utf8_lossy(&output.stdout);
            // 尝试解析 JSON
            if let Ok(json) = serde_json::from_str::<serde_json::Value>(&stdout) {
                json.get("machine_guid")
                    .and_then(|v| v.as_str())
                    .map(|s| s.to_string())
            } else {
                Some(stdout.trim().to_string())
            }
        }
        Err(_) => None,
    }
}

/// 安全复制文件
fn copy_file_safe(src: &Path, dst: &Path) -> Result<(), String> {
    std::fs::copy(src, dst)
        .map(|_| ())
        .map_err(|e| format!("{}", e))
}

/// 打开 SQLite 数据库
fn open_sqlite_db(path: &str) -> Option<rusqlite::Connection> {
    rusqlite::Connection::open_with_flags(
        path,
        rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE,
    )
    .ok()
}

/// Base64 编码 UTF-16LE (PowerShell EncodedCommand)
fn base64_encode_utf16le(input: &str) -> String {
    use base64::Engine;
    let utf16: Vec<u8> = input
        .encode_utf16()
        .flat_map(|c| c.to_le_bytes())
        .collect();
    base64::engine::general_purpose::STANDARD.encode(&utf16)
}

/// 标准化网卡状态
fn normalize_adapter_status(status: &str) -> String {
    match status.to_lowercase().as_str() {
        "up" => "Up".to_string(),
        "disabled" => "Down".to_string(),
        "disconnected" => "Disconnected".to_string(),
        "not present" => "Down".to_string(),
        _ => "Unknown".to_string(),
    }
}

/// 分割 ifconfig 输出块
fn split_ifconfig_blocks(output: &str) -> Vec<&str> {
    // 按行首非空白字符分割
    let mut blocks = Vec::new();
    let mut start = 0;
    let mut in_block = false;

    for (i, line) in output.lines().enumerate() {
        if !line.starts_with(' ') && !line.starts_with('\t') && !line.is_empty() {
            if in_block {
                // 找到新块开始
                let end_pos = output.lines().take(i).map(|l| l.len() + 1).sum::<usize>();
                blocks.push(&output[start..end_pos.saturating_sub(1)]);
                start = end_pos;
            }
            in_block = true;
        }
    }

    if in_block && start < output.len() {
        blocks.push(&output[start..]);
    }

    blocks
}

/// 从 ifconfig 块中提取接口名
fn regex_capture_ifname(block: &str) -> Option<String> {
    block.lines().next().and_then(|line| {
        let parts: Vec<&str> = line.split(':').collect();
        parts.first().map(|s| s.trim().to_string())
    })
}

/// 从 ifconfig 块中提取 IP 地址
fn regex_capture_inet(block: &str) -> Option<String> {
    for line in block.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("inet ") {
            let parts: Vec<&str> = trimmed.split_whitespace().collect();
            if parts.len() >= 2 {
                return Some(parts[1].to_string());
            }
        }
    }
    None
}

/// 从 ifconfig 块中提取 MAC 地址
fn regex_capture_ether(block: &str) -> Option<String> {
    for line in block.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("ether ") {
            let parts: Vec<&str> = trimmed.split_whitespace().collect();
            if parts.len() >= 2 {
                return Some(parts[1].to_string());
            }
        }
    }
    None
}

/// 保存并清除代理环境变量
fn save_and_clear_proxy_env() -> HashMap<String, Option<String>> {
    let mut saved = HashMap::new();
    for key in &["http_proxy", "HTTP_PROXY", "https_proxy", "HTTPS_PROXY", "all_proxy", "ALL_PROXY"] {
        saved.insert(key.to_string(), std::env::var(key).ok());
        std::env::remove_var(key);
    }
    saved
}

/// 恢复代理环境变量
fn restore_proxy_env(saved: &HashMap<String, Option<String>>) {
    for (key, value) in saved {
        match value {
            Some(v) => std::env::set_var(key, v),
            None => std::env::remove_var(key),
        }
    }
}

/// 从单个服务获取 IP
async fn fetch_ip_from_service(hostname: &str, path: &str, use_ssl: bool, bind_ip: Option<&str>) -> Option<String> {
    use std::io::{Read, Write};
    use std::net::TcpStream;

    let port = if use_ssl { 443 } else { 80 };
    let addr = format!("{}:{}", hostname, port);

    let mut stream = match TcpStream::connect_timeout(
        &addr.parse().ok()?,
        std::time::Duration::from_secs(5),
    ) {
        Ok(s) => s,
        Err(_) => return None,
    };

    let request = format!(
        "GET {} HTTP/1.1\r\nHost: {}\r\nUser-Agent: curl/8.0\r\nConnection: close\r\n\r\n",
        path, hostname
    );

    if stream.write_all(request.as_bytes()).is_err() {
        return None;
    }

    let mut response = String::new();
    if stream.read_to_string(&mut response).is_err() {
        return None;
    }

    // 提取 body
    if let Some(body_start) = response.find("\r\n\r\n") {
        let body = response[body_start + 4..].trim();
        if body.matches('.').count() == 3 && body.chars().all(|c| c.is_ascii_digit() || c == '.') {
            return Some(body.to_string());
        }
    }

    None
}

/// 获取 Qoder 额度
async fn fetch_qoder_usage(device_token: &str) -> Result<QoderUsageInfo, String> {
    use std::io::{Read, Write};
    use std::net::TcpStream;

    let request = format!(
        "GET /api/v2/quota/usage HTTP/1.1\r\n\
         Host: openapi.qoder.sh\r\n\
         Authorization: Bearer {}\r\n\
         User-Agent: Qoder/0.0.1 (win32; x64)\r\n\
         Accept: application/json\r\n\
         Connection: close\r\n\r\n",
        device_token
    );

    let addr = "openapi.qoder.sh:443";
    let mut stream = TcpStream::connect_timeout(
        &addr.parse().map_err(|_| "无法解析地址".to_string())?,
        std::time::Duration::from_secs(15),
    )
    .map_err(|e| format!("连接失败: {}", e))?;

    stream.write_all(request.as_bytes())
        .map_err(|e| format!("发送请求失败: {}", e))?;

    let mut response = String::new();
    stream.read_to_string(&mut response)
        .map_err(|e| format!("读取响应失败: {}", e))?;

    // 提取 body
    let body = match response.find("\r\n\r\n") {
        Some(pos) => &response[pos + 4..],
        None => return Err("响应格式错误".to_string()),
    };

    let json: serde_json::Value = serde_json::from_str(body)
        .map_err(|e| format!("解析响应失败: {}", e))?;

    let user_quota = json.get("userQuota").cloned().unwrap_or(serde_json::Value::Null);
    let user_type = json.get("userType").and_then(|v| v.as_str()).unwrap_or("").to_string();
    let is_trial = regex_match_trial(&user_type);

    Ok(QoderUsageInfo {
        user_type,
        is_trial,
        total: user_quota.get("total").and_then(|v| v.as_f64()).unwrap_or(0.0),
        used: user_quota.get("used").and_then(|v| v.as_f64()).unwrap_or(0.0),
        remaining: user_quota.get("remaining").and_then(|v| v.as_f64()).unwrap_or(0.0),
        percentage: user_quota.get("percentage").and_then(|v| v.as_f64()).unwrap_or(0.0),
        is_quota_exceeded: json.get("isQuotaExceeded").and_then(|v| v.as_bool()).unwrap_or(false),
        expires_at: json.get("expiresAt").and_then(|v| v.as_str()).map(|s| s.to_string()),
    })
}

/// 检查是否匹配 trial/professional/paid
fn regex_match_trial(user_type: &str) -> bool {
    let lower = user_type.to_lowercase();
    lower.contains("trial") || lower.contains("professional") || lower.contains("paid")
}

// QoderSpoofDeployer 的静态方法版本
impl QoderSpoofDeployer {
    pub fn refresh_spoof_files_static(install_dir: &str) {
        Self::refresh_spoof_files(install_dir);
    }
}
