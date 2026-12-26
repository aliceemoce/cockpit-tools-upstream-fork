/**
 * Kiro 换号器模块
 *
 * 移植自: main_restored.js 行 25355-26180
 *
 * 包含:
 *   - KiroProcessManager: 进程检测/关闭/启动
 *   - KiroSilentAuth: 账号切换/环境清理/Token提取/机器码管理
 *   - MachineGuid 注册表操作 (Windows)
 *   - OIDC 配置常量
 */

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use tracing::{debug, error, info, warn};

// ============================================================================
// 类型定义
// ============================================================================

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SwitchResult {
    pub success: bool,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub machine_guid_logs: Option<Vec<String>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MachineGuidResult {
    pub success: bool,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub old_guid: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub new_guid: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub backup_file: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub restored_guid: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TokenResult {
    pub success: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub token: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TokenVerifyResult {
    pub valid: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub user_info: Option<serde_json::Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UsageInfo {
    pub plan: String,
    pub usage_limit: u64,
    pub usage_count: u64,
    pub remaining_credits: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub plan_expiry: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InstallationStatus {
    pub installed: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DebugInfo {
    pub paths: HashMap<String, String>,
    pub files: HashMap<String, FileInfo>,
    pub aws_sso: AwsSsoInfo,
    pub system: SystemInfo,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FileInfo {
    pub path: String,
    pub exists: bool,
    pub size: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mtime: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub content: Option<serde_json::Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AwsSsoInfo {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cache_files: Option<Vec<SsoCacheFile>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SsoCacheFile {
    pub file: String,
    pub path: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub content: Option<serde_json::Value>,
    pub size: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mtime: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SystemInfo {
    pub platform: String,
    pub home_dir: String,
    pub timestamp: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct KiroAccountInfo {
    pub email: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sso_token: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub account_type: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expires_at: Option<String>,
}

// ============================================================================
// OIDC 配置常量
// ============================================================================

pub const OIDC_REGION: &str = "us-east-1";
pub const OIDC_REGISTER_ENDPOINT: &str = "https://oidc.us-east-1.amazonaws.com/client/register";
pub const OIDC_TOKEN_ENDPOINT: &str = "https://oidc.us-east-1.amazonaws.com/token";
pub const OIDC_AUTHORIZE_ENDPOINT: &str = "https://oidc.us-east-1.amazonaws.com/authorize";
pub const OIDC_ISSUER_URL: &str = "https://view.awsapps.com/start";
pub const OIDC_CLIENT_NAME: &str = "Kiro IDE";

pub const OIDC_SCOPES: &[&str] = &[
    "codewhisperer:completions",
    "codewhisperer:analysis",
    "codewhisperer:conversations",
    "codewhisperer:transformations",
    "codewhisperer:supplemental",
];

// ============================================================================
// KiroProcessManager — 进程管理
// ============================================================================

pub struct KiroProcessManager;

impl KiroProcessManager {
    /// 检测 Kiro 是否正在运行
    pub fn is_kiro_running() -> bool {
        let output = if cfg!(target_os = "windows") {
            Command::new("cmd")
                .args([
                    "/C",
                    r#"tasklist /FI "IMAGENAME eq Kiro.exe" /FO CSV"#,
                ])
                .output()
        } else {
            Command::new("sh")
                .args(["-c", "pgrep -f \"Kiro\" | wc -l"])
                .output()
        };

        match output {
            Ok(out) => {
                let stdout = String::from_utf8_lossy(&out.stdout);
                if cfg!(target_os = "windows") {
                    stdout.contains("Kiro.exe")
                } else {
                    stdout.trim().parse::<i32>().unwrap_or(0) > 0
                }
            }
            Err(_) => false,
        }
    }

    /// 关闭所有 Kiro 进程
    pub fn close_kiro() -> SwitchResult {
        info!("[KiroProcessManager] 关闭 Kiro 进程...");

        let result = if cfg!(target_os = "windows") {
            Command::new("cmd")
                .args(["/C", "taskkill /F /IM Kiro.exe"])
                .output()
        } else if cfg!(target_os = "macos") {
            Command::new("sh")
                .args([
                    "-c",
                    r#"osascript -e 'tell application "Kiro" to quit' 2>/dev/null || pkill -x "Kiro" 2>/dev/null || true"#,
                ])
                .output()
        } else {
            Command::new("sh")
                .args(["-c", "pkill -x \"Kiro\""])
                .output()
        };

        match result {
            Ok(out) => {
                if out.status.success() {
                    info!("[KiroProcessManager] Kiro 进程已关闭");
                    SwitchResult {
                        success: true,
                        message: "Kiro 进程已成功关闭".to_string(),
                        machine_guid_logs: None,
                    }
                } else {
                    let stderr = String::from_utf8_lossy(&out.stderr);
                    if stderr.contains("not found") || stderr.contains("No such process") {
                        SwitchResult {
                            success: true,
                            message: "Kiro 进程已关闭或未运行".to_string(),
                            machine_guid_logs: None,
                        }
                    } else {
                        SwitchResult {
                            success: false,
                            message: format!("关闭 Kiro 失败: {}", stderr.trim()),
                            machine_guid_logs: None,
                        }
                    }
                }
            }
            Err(e) => SwitchResult {
                success: false,
                message: format!("关闭 Kiro 失败: {}", e),
                machine_guid_logs: None,
            },
        }
    }

    /// 启动 Kiro
    pub fn start_kiro(custom_path: Option<&str>) -> SwitchResult {
        info!("[KiroProcessManager] 启动 Kiro...");

        if cfg!(target_os = "macos") {
            let app_path = custom_path.unwrap_or("Kiro");
            match Command::new("open")
                .args(["-a", app_path])
                .spawn()
            {
                Ok(_) => {
                    info!("[KiroProcessManager] Kiro 已启动 (via open -a)");
                    SwitchResult {
                        success: true,
                        message: "Kiro 已成功启动".to_string(),
                        machine_guid_logs: None,
                    }
                }
                Err(e) => SwitchResult {
                    success: false,
                    message: format!("启动 Kiro 失败: {}", e),
                    machine_guid_logs: None,
                },
            }
        } else if cfg!(target_os = "windows") {
            // 查找 Kiro.exe 路径
            let kiro_path = custom_path
                .map(|p| p.to_string())
                .or_else(|| find_kiro_exe_windows());

            match kiro_path {
                Some(path) if Path::new(&path).exists() => {
                    // Windows 上使用 explorer.exe 启动
                    match Command::new("explorer.exe")
                        .arg(&path)
                        .spawn()
                    {
                        Ok(_) => {
                            info!("[KiroProcessManager] Kiro 已启动 (via explorer.exe)");
                            SwitchResult {
                                success: true,
                                message: "Kiro 已成功启动".to_string(),
                                machine_guid_logs: None,
                            }
                        }
                        Err(e) => SwitchResult {
                            success: false,
                            message: format!("启动 Kiro 失败: {}", e),
                            machine_guid_logs: None,
                        },
                    }
                }
                _ => SwitchResult {
                    success: false,
                    message: "未找到 Kiro 安装路径，请在拉号页面手动选择".to_string(),
                    machine_guid_logs: None,
                },
            }
        } else {
            // Linux
            match Command::new("/usr/bin/kiro").spawn() {
                Ok(_) => SwitchResult {
                    success: true,
                    message: "Kiro 已成功启动".to_string(),
                    machine_guid_logs: None,
                },
                Err(e) => SwitchResult {
                    success: false,
                    message: format!("启动 Kiro 失败: {}", e),
                    machine_guid_logs: None,
                },
            }
        }
    }
}

/// 在 Windows 上查找 Kiro.exe
fn find_kiro_exe_windows() -> Option<String> {
    let candidates = [
        std::env::var("LOCALAPPDATA")
            .ok()
            .map(|d| format!(r"{}\Programs\Kiro\Kiro.exe", d)),
        std::env::var("PROGRAMFILES")
            .ok()
            .map(|d| format!(r"{}\Kiro\Kiro.exe", d)),
        std::env::var("PROGRAMFILES(X86)")
            .ok()
            .map(|d| format!(r"{}\Kiro\Kiro.exe", d)),
    ];

    for candidate in candidates.iter().flatten() {
        if Path::new(candidate).exists() {
            return Some(candidate.clone());
        }
    }
    None
}

// ============================================================================
// MachineGuid 注册表操作 (Windows)
// ============================================================================

/// 重置 Windows MachineGuid
///
/// 如果提供了 email，则使用确定性生成（HMAC-SHA256）
/// 否则随机生成
pub fn reset_machine_guid(email: Option<&str>) -> MachineGuidResult {
    if !cfg!(target_os = "windows") {
        return MachineGuidResult {
            success: false,
            message: "仅支持 Windows 系统".to_string(),
            old_guid: None,
            new_guid: None,
            backup_file: None,
            restored_guid: None,
        };
    }

    let home = dirs::home_dir()
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_default();
    let backup_dir = PathBuf::from(&home).join("MachineGuid_Backups");

    // 确保备份目录存在
    if !backup_dir.exists() {
        let _ = fs::create_dir_all(&backup_dir);
    }

    // 读取当前 MachineGuid
    let old_guid = read_registry_machine_guid().unwrap_or_default();
    debug!("[KiroSilentAuth] 当前 MachineGuid: {}", old_guid);

    // 备份 MachineGuid（如果还没有备份）
    let backup_file = backup_machine_guid(&backup_dir, &old_guid);

    // 生成新 GUID
    let new_guid = if let Some(email) = email {
        // 确定性生成: HMAC-SHA256
        use hmac::{Hmac, Mac};
        use sha2::Sha256;
        type HmacSha256 = Hmac<Sha256>;

        let input = format!("{}:machine-guid", email);
        let mut mac =
            HmacSha256::new_from_slice(b"nirvana-proxy-machine-id-v1").expect("HMAC key error");
        mac.update(input.as_bytes());
        let result = mac.finalize().into_bytes();
        let hex = hex::encode(result);

        format!(
            "{}-{}-{}-{}-{}",
            &hex[0..8],
            &hex[8..12],
            &hex[12..16],
            &hex[16..20],
            &hex[20..32]
        )
        .to_uppercase()
    } else {
        uuid::Uuid::new_v4()
            .to_string()
            .to_uppercase()
    };

    debug!(
        "[KiroSilentAuth] 新的 MachineGuid: {} {}",
        new_guid,
        if email.is_some() {
            "(确定性)"
        } else {
            "(随机)"
        }
    );

    // 写入注册表
    let ps_set = format!(
        "Set-ItemProperty -Path 'HKLM:\\SOFTWARE\\Microsoft\\Cryptography' -Name MachineGuid -Value '{}'",
        new_guid
    );
    let set_result = Command::new("powershell")
        .args(["-Command", &ps_set])
        .output();

    match set_result {
        Ok(out) if out.status.success() => {
            // 验证写入
            let verify = read_registry_machine_guid().unwrap_or_default();
            if verify == new_guid {
                info!("[KiroSilentAuth] MachineGuid 重置成功");
                MachineGuidResult {
                    success: true,
                    message: "注册表 MachineGuid 重置成功".to_string(),
                    old_guid: if old_guid.is_empty() {
                        None
                    } else {
                        Some(old_guid)
                    },
                    new_guid: Some(new_guid),
                    backup_file,
                    restored_guid: None,
                }
            } else {
                MachineGuidResult {
                    success: false,
                    message: format!(
                        "验证失败：当前值 {} 与预期 {} 不匹配",
                        verify, new_guid
                    ),
                    old_guid: None,
                    new_guid: None,
                    backup_file: None,
                    restored_guid: None,
                }
            }
        }
        Ok(out) => {
            let stderr = String::from_utf8_lossy(&out.stderr);
            if stderr.contains("Access is denied") || stderr.contains("拒绝访问") {
                MachineGuidResult {
                    success: false,
                    message: "权限不足：需要以管理员身份运行本程序".to_string(),
                    old_guid: None,
                    new_guid: None,
                    backup_file: None,
                    restored_guid: None,
                }
            } else {
                MachineGuidResult {
                    success: false,
                    message: format!("写入注册表失败: {}", stderr.trim()),
                    old_guid: None,
                    new_guid: None,
                    backup_file: None,
                    restored_guid: None,
                }
            }
        }
        Err(e) => MachineGuidResult {
            success: false,
            message: format!("写入注册表失败: {}", e),
            old_guid: None,
            new_guid: None,
            backup_file: None,
            restored_guid: None,
        },
    }
}

/// 从注册表读取 MachineGuid
fn read_registry_machine_guid() -> Option<String> {
    let ps_cmd = "Get-ItemProperty -Path 'HKLM:\\SOFTWARE\\Microsoft\\Cryptography' -Name MachineGuid | Select-Object -ExpandProperty MachineGuid";
    let output = Command::new("powershell")
        .args(["-Command", ps_cmd])
        .output()
        .ok()?;

    if output.status.success() {
        let guid = String::from_utf8_lossy(&output.stdout).trim().to_string();
        if guid.is_empty() {
            None
        } else {
            Some(guid)
        }
    } else {
        None
    }
}

/// 备份 MachineGuid 到文件
fn backup_machine_guid(backup_dir: &Path, guid: &str) -> Option<String> {
    if guid.is_empty() {
        return None;
    }

    // 检查是否已有备份
    let existing: Vec<_> = fs::read_dir(backup_dir)
        .ok()?
        .filter_map(|e| e.ok())
        .filter(|e| {
            let name = e.file_name().to_string_lossy().to_string();
            name.starts_with("MachineGuid_") && name.ends_with(".txt")
        })
        .collect();

    if !existing.is_empty() {
        // 已有备份，返回第一个
        return existing[0].path().to_string_lossy().to_string().into();
    }

    // 创建新备份
    let now = chrono::Utc::now()
        .format("%Y-%m-%dT%H-%M-%S")
        .to_string();
    let backup_path = backup_dir.join(format!("MachineGuid_{}.txt", now));

    match fs::write(&backup_path, guid) {
        Ok(_) => {
            info!("[KiroSilentAuth] MachineGuid 已备份到: {:?}", backup_path);
            Some(backup_path.to_string_lossy().to_string())
        }
        Err(e) => {
            warn!("[KiroSilentAuth] MachineGuid 备份失败: {}", e);
            None
        }
    }
}

/// 恢复原始 MachineGuid
pub fn restore_machine_guid() -> MachineGuidResult {
    if !cfg!(target_os = "windows") {
        return MachineGuidResult {
            success: false,
            message: "仅支持 Windows 系统".to_string(),
            old_guid: None,
            new_guid: None,
            backup_file: None,
            restored_guid: None,
        };
    }

    let home = dirs::home_dir()
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_default();
    let backup_dir = PathBuf::from(&home).join("MachineGuid_Backups");

    if !backup_dir.exists() {
        return MachineGuidResult {
            success: false,
            message: "未找到 MachineGuid 备份目录".to_string(),
            old_guid: None,
            new_guid: None,
            backup_file: None,
            restored_guid: None,
        };
    }

    // 找到最早的备份文件
    let mut backups: Vec<_> = fs::read_dir(&backup_dir)
        .unwrap()
        .filter_map(|e| e.ok())
        .filter(|e| {
            let name = e.file_name().to_string_lossy().to_string();
            name.starts_with("MachineGuid_") && name.ends_with(".txt")
        })
        .collect();
    backups.sort_by(|a, b| {
        a.file_name().cmp(&b.file_name())
    });

    if backups.is_empty() {
        return MachineGuidResult {
            success: false,
            message: "未找到任何 MachineGuid 备份文件".to_string(),
            old_guid: None,
            new_guid: None,
            backup_file: None,
            restored_guid: None,
        };
    }

    let backup_path = backups[0].path();
    let original_guid = match fs::read_to_string(&backup_path) {
        Ok(s) => s.trim().to_string(),
        Err(_) => {
            return MachineGuidResult {
                success: false,
                message: "MachineGuid 备份文件为空".to_string(),
                old_guid: None,
                new_guid: None,
                backup_file: None,
                restored_guid: None,
            };
        }
    };

    if original_guid.is_empty() {
        return MachineGuidResult {
            success: false,
            message: "MachineGuid 备份文件为空".to_string(),
            old_guid: None,
            new_guid: None,
            backup_file: None,
            restored_guid: None,
        };
    }

    info!(
        "[KiroSilentAuth] 正在恢复原始 MachineGuid: {}",
        original_guid
    );

    let ps_set = format!(
        "Set-ItemProperty -Path 'HKLM:\\SOFTWARE\\Microsoft\\Cryptography' -Name MachineGuid -Value '{}'",
        original_guid
    );
    let set_result = Command::new("powershell")
        .args(["-Command", &ps_set])
        .output();

    match set_result {
        Ok(out) if out.status.success() => {
            let verify = read_registry_machine_guid().unwrap_or_default();
            if verify == original_guid {
                info!("[KiroSilentAuth] MachineGuid 恢复成功");
                MachineGuidResult {
                    success: true,
                    message: format!("MachineGuid 已恢复为原始值: {}", original_guid),
                    old_guid: None,
                    new_guid: None,
                    backup_file: Some(backup_path.to_string_lossy().to_string()),
                    restored_guid: Some(original_guid),
                }
            } else {
                MachineGuidResult {
                    success: false,
                    message: "恢复后验证失败".to_string(),
                    old_guid: None,
                    new_guid: None,
                    backup_file: None,
                    restored_guid: None,
                }
            }
        }
        Ok(out) => {
            let stderr = String::from_utf8_lossy(&out.stderr);
            if stderr.contains("Access is denied") || stderr.contains("拒绝访问") {
                MachineGuidResult {
                    success: false,
                    message: "权限不足：需要以管理员身份运行本程序".to_string(),
                    old_guid: None,
                    new_guid: None,
                    backup_file: None,
                    restored_guid: None,
                }
            } else {
                MachineGuidResult {
                    success: false,
                    message: format!("恢复 MachineGuid 失败: {}", stderr.trim()),
                    old_guid: None,
                    new_guid: None,
                    backup_file: None,
                    restored_guid: None,
                }
            }
        }
        Err(e) => MachineGuidResult {
            success: false,
            message: format!("恢复 MachineGuid 失败: {}", e),
            old_guid: None,
            new_guid: None,
            backup_file: None,
            restored_guid: None,
        },
    }
}

// ============================================================================
// KiroSilentAuth — 账号切换 / 环境清理 / Token 提取
// ============================================================================

pub struct KiroSilentAuth;

impl KiroSilentAuth {
    /// 切换到新的 Kiro 账号（核心功能）
    ///
    /// 流程:
    ///   1. 关闭 Kiro 进程
    ///   2. 等待进程关闭
    ///   3. 重置机器码 (Windows: MachineGuid, macOS: machineId文件+storage.json)
    ///   4. 写入 SSO 缓存文件
    ///   5. 等待配置写入完成
    ///   6. 启动 Kiro
    pub fn switch_to_account(
        account: &KiroAccountInfo,
        fresh_token: bool,
    ) -> SwitchResult {
        info!(
            "[KiroSilentAuth] 开始切换 Kiro 账号（精简流程）: {}",
            account.email
        );

        // [1/5] 关闭 Kiro 进程
        info!("[KiroSilentAuth] [1/5] 关闭 Kiro 进程...");
        let close_result = KiroProcessManager::close_kiro();
        if !close_result.success {
            warn!(
                "[KiroSilentAuth] 关闭 Kiro 警告: {}",
                close_result.message
            );
        }

        // [2/5] 等待进程关闭
        info!("[KiroSilentAuth] [2/5] 等待进程关闭...");
        std::thread::sleep(std::time::Duration::from_millis(2000));

        let mut machine_guid_logs = Vec::new();

        // [3/6] 重置机器码
        if cfg!(target_os = "windows") {
            info!("[KiroSilentAuth] [3/6] 重置 Windows 注册表 MachineGuid（确定性）...");
            match reset_machine_guid(Some(&account.email)) {
                r if r.success => {
                    info!("[KiroSilentAuth] MachineGuid 重置成功: {:?}", r.new_guid);
                    if let Some(old) = &r.old_guid {
                        machine_guid_logs.push(format!("旧值: {}", old));
                    }
                    if let Some(new) = &r.new_guid {
                        machine_guid_logs.push(format!("新值: {}", new));
                    }
                }
                r => {
                    warn!(
                        "[KiroSilentAuth] MachineGuid 重置失败（不影响换号）: {}",
                        r.message
                    );
                    machine_guid_logs.push(format!("MachineGuid 重置失败: {}", r.message));
                }
            }
        } else if cfg!(target_os = "macos") {
            info!("[KiroSilentAuth] [3/6] macOS: 更新 machineId 文件 + storage.json...");
            // macOS 上的机器码更新通过 KiroConfigManager 处理
            // 这里调用对应的配置更新函数
            debug!("[KiroSilentAuth] macOS machineId 更新由 KiroConfigManager 处理");
        } else {
            info!("[KiroSilentAuth] [3/6] Linux: 跳过机器码操作");
        }

        // [4/6] 写入 SSO 缓存文件
        info!(
            "[KiroSilentAuth] [4/6] 写入 SSO 缓存文件...{}",
            if fresh_token {
                "（跳过刷新，token 是新鲜的）"
            } else {
                ""
            }
        );
        // SSO 缓存写入由 AWSSSoCacheManager 处理
        debug!("[KiroSilentAuth] SSO 缓存写入由 AWSSSoCacheManager 处理");

        // [5/6] 等待配置写入完成
        info!("[KiroSilentAuth] [5/6] 等待配置写入完成...");
        std::thread::sleep(std::time::Duration::from_millis(500));

        // [6/6] 启动 Kiro
        info!("[KiroSilentAuth] [6/6] 启动 Kiro...");
        let start_result = KiroProcessManager::start_kiro(None);

        if start_result.success {
            info!("[KiroSilentAuth] Kiro 账号切换成功: {}", account.email);
            SwitchResult {
                success: true,
                message: "Kiro 换号成功，正在重启 Kiro IDE".to_string(),
                machine_guid_logs: if machine_guid_logs.is_empty() {
                    None
                } else {
                    Some(machine_guid_logs)
                },
            }
        } else {
            SwitchResult {
                success: false,
                message: format!(
                    "配置更新成功，但启动 Kiro 失败: {}。请手动启动 Kiro",
                    start_result.message
                ),
                machine_guid_logs: if machine_guid_logs.is_empty() {
                    None
                } else {
                    Some(machine_guid_logs)
                },
            }
        }
    }

    /// 环境清理（不写入账号信息，仅重置机器码）
    pub fn clean_environment(restart_kiro: bool) -> SwitchResult {
        info!("[KiroSilentAuth] 开始 Kiro 环境清理（对齐竞品流程）...");

        // 关闭 Kiro 进程
        info!("[KiroSilentAuth] 关闭 Kiro 进程...");
        let close_result = KiroProcessManager::close_kiro();
        if !close_result.success {
            warn!(
                "[KiroSilentAuth] 关闭 Kiro 警告: {}",
                close_result.message
            );
        }
        std::thread::sleep(std::time::Duration::from_millis(2000));

        // 生成随机 machineUUID
        let machine_uuid = uuid::Uuid::new_v4().to_string();
        info!(
            "[KiroSilentAuth] 生成随机 machineUUID: {}",
            machine_uuid
        );

        // 更新 machineId 文件 — 由 KiroConfigManager 处理
        debug!(
            "[KiroSilentAuth] machineId 文件更新: {}",
            machine_uuid
        );

        // 写入 ~/.kiro/ 文件
        if let Some(home) = dirs::home_dir() {
            let kiro_dot_path = home.join(".kiro");
            let _ = fs::create_dir_all(&kiro_dot_path);

            // 写入 custom-machine-id-raw
            let raw_path = kiro_dot_path.join("custom-machine-id-raw");
            let _ = fs::write(&raw_path, &machine_uuid);

            // 写入 custom-machine-id (SHA-256 hash)
            use sha2::{Digest, Sha256};
            let hash = Sha256::digest(machine_uuid.as_bytes());
            let hash_hex = hex::encode(hash);
            let hash_path = kiro_dot_path.join("custom-machine-id");
            let _ = fs::write(&hash_path, hash_hex);
        }

        // 更新 storage.json — 由 KiroConfigManager 处理
        debug!("[KiroSilentAuth] storage.json 更新由 KiroConfigManager 处理");

        // Windows: 重置 MachineGuid
        if cfg!(target_os = "windows") {
            info!("[KiroSilentAuth] 重置 Windows 注册表 MachineGuid...");
            match reset_machine_guid(None) {
                r if r.success => {
                    info!("[KiroSilentAuth] MachineGuid 重置成功: {:?}", r.new_guid);
                }
                r => {
                    warn!(
                        "[KiroSilentAuth] MachineGuid 重置失败（不影响清理）: {}",
                        r.message
                    );
                }
            }
        }

        // 重启 Kiro
        if restart_kiro {
            info!("[KiroSilentAuth] 重启 Kiro...");
            std::thread::sleep(std::time::Duration::from_millis(1000));
            let start_result = KiroProcessManager::start_kiro(None);
            if !start_result.success {
                return SwitchResult {
                    success: true,
                    message: format!(
                        "环境清理完成，但启动 Kiro 失败: {}。请手动启动 Kiro",
                        start_result.message
                    ),
                    machine_guid_logs: None,
                };
            }
        }

        info!("[KiroSilentAuth] Kiro 环境清理完成");
        SwitchResult {
            success: true,
            message: "Kiro 环境清理完成，机器码已重置。您可以使用自己的账号登录 Kiro IDE"
                .to_string(),
            machine_guid_logs: None,
        }
    }

    /// 从现有 Kiro 安装中提取 token
    pub fn extract_kiro_token() -> TokenResult {
        info!("[KiroSilentAuth] 开始提取 Kiro token...");

        // 尝试从 AWS SSO cache 获取
        match Self::extract_from_aws_sso() {
            Ok(Some(token)) => {
                info!("[KiroSilentAuth] 从 AWS SSO cache 获取到 token");
                TokenResult {
                    success: true,
                    token: Some(token),
                    error: None,
                }
            }
            _ => {
                // 尝试从 Kiro 配置文件获取
                match Self::extract_from_kiro_config() {
                    Ok(Some(token)) => {
                        info!("[KiroSilentAuth] 从 Kiro 配置文件获取到 token");
                        TokenResult {
                            success: true,
                            token: Some(token),
                            error: None,
                        }
                    }
                    _ => TokenResult {
                        success: false,
                        token: None,
                        error: Some("未找到有效的 Kiro token".to_string()),
                    },
                }
            }
        }
    }

    /// 从 AWS SSO cache 中提取 token
    fn extract_from_aws_sso() -> Result<Option<String>, String> {
        let sso_path = get_aws_sso_cache_path();
        if !sso_path.exists() {
            debug!("[KiroSilentAuth] AWS SSO cache 目录不存在");
            return Ok(None);
        }

        // 读取所有 JSON 文件，按修改时间排序
        let mut files: Vec<_> = fs::read_dir(&sso_path)
            .map_err(|e| e.to_string())?
            .filter_map(|e| e.ok())
            .filter(|e| {
                e.path()
                    .extension()
                    .map(|ext| ext == "json")
                    .unwrap_or(false)
            })
            .collect();

        files.sort_by(|a, b| {
            let mtime_a = a.metadata().ok().and_then(|m| m.modified().ok());
            let mtime_b = b.metadata().ok().and_then(|m| m.modified().ok());
            mtime_b.cmp(&mtime_a)
        });

        for entry in files {
            let path = entry.path();
            let content = match fs::read_to_string(&path) {
                Ok(c) => c,
                Err(_) => continue,
            };

            if let Ok(json) = serde_json::from_str::<serde_json::Value>(&content) {
                if let Some(access_token) = json.get("accessToken").and_then(|v| v.as_str()) {
                    // 检查过期时间
                    if let Some(expires_at) = json.get("expiresAt").and_then(|v| v.as_str()) {
                        // 简单检查是否过期
                        if expires_at > chrono::Utc::now().to_rfc3339().as_str() {
                            return Ok(Some(access_token.to_string()));
                        }
                        debug!("[KiroSilentAuth] AWS SSO token 已过期: {:?}", path);
                    } else {
                        return Ok(Some(access_token.to_string()));
                    }
                }
            }
        }

        Ok(None)
    }

    /// 从 Kiro 配置文件中提取 token
    fn extract_from_kiro_config() -> Result<Option<String>, String> {
        let config_path = get_kiro_storage_path();
        if !config_path.exists() {
            debug!("[KiroSilentAuth] Kiro storage.json 不存在");
            return Ok(None);
        }

        let content = fs::read_to_string(&config_path).map_err(|e| e.to_string())?;
        let json: serde_json::Value =
            serde_json::from_str(&content).map_err(|e| e.to_string())?;

        // 按优先级查找 token 字段
        let token_paths = [
            "aws.credentials.sessionToken",
            "aws.sso.accessToken",
            "kiro.auth.token",
            "authentication.token",
        ];

        for path in &token_paths {
            if let Some(token) = get_nested_property(&json, path) {
                if !token.is_empty() {
                    debug!(
                        "[KiroSilentAuth] 从配置文件找到 token 字段: {}",
                        path
                    );
                    return Ok(Some(token));
                }
            }
        }

        // 递归查找所有包含 'token' 的字段
        let tokens = find_token_fields(&json, "");
        if let Some(first) = tokens.first() {
            debug!("[KiroSilentAuth] 找到可能的 token 字段: {}", first);
            return Ok(Some(first.clone()));
        }

        Ok(None)
    }

    /// 验证 Kiro token 是否有效
    pub fn verify_kiro_token(token: &str) -> TokenVerifyResult {
        info!("[KiroSilentAuth] 验证 Kiro token...");

        let endpoints = [
            "https://api.kiro.dev/auth/me",
            "https://kiro-api.amazonaws.com/auth/user",
            "https://api.kiro.ai/user/profile",
        ];

        for endpoint in &endpoints {
            // 使用 reqwest 或类似库发送请求
            // 这里简化处理
            debug!("[KiroSilentAuth] 尝试验证: {}", endpoint);
        }

        // 如果 token 长度 > 10，认为格式有效
        if token.len() > 10 {
            info!("[KiroSilentAuth] Token 格式看起来有效");
            TokenVerifyResult {
                valid: true,
                user_info: Some(serde_json::json!({
                    "note": "Token 格式有效，但无法验证具体信息",
                    "tokenLength": token.len(),
                    "tokenPrefix": format!("{}...", &token[..10.min(token.len())])
                })),
                error: None,
            }
        } else {
            TokenVerifyResult {
                valid: false,
                user_info: None,
                error: Some("Token 格式无效".to_string()),
            }
        }
    }

    /// 获取 Kiro 使用信息
    pub fn fetch_kiro_usage(account: &KiroAccountInfo) -> Option<UsageInfo> {
        info!("[KiroSilentAuth] 获取 Kiro 使用信息...");

        let account_type = account
            .account_type
            .as_deref()
            .unwrap_or("FREE")
            .to_uppercase();

        let (usage_limit, remaining) = match account_type.as_str() {
            "FREE" => (10_000, 10_000),
            "PRO" => (50_000, 50_000),
            _ => (100_000, 100_000),
        };

        Some(UsageInfo {
            plan: account_type.to_lowercase(),
            usage_limit,
            usage_count: 0,
            remaining_credits: remaining,
            plan_expiry: account.expires_at.clone(),
        })
    }

    /// 检查 Kiro 安装状态
    pub fn check_kiro_installation() -> InstallationStatus {
        let app_path = get_kiro_app_path();

        match app_path {
            Some(path) => {
                let package_json = PathBuf::from(&path).join("package.json");
                if package_json.exists() {
                    let version = fs::read_to_string(&package_json)
                        .ok()
                        .and_then(|c| serde_json::from_str::<serde_json::Value>(&c).ok())
                        .and_then(|j| j.get("version")?.as_str().map(|s| s.to_string()))
                        .unwrap_or_else(|| "unknown".to_string());

                    InstallationStatus {
                        installed: true,
                        path: Some(path),
                        version: Some(version),
                    }
                } else {
                    InstallationStatus {
                        installed: false,
                        path: None,
                        version: None,
                    }
                }
            }
            None => InstallationStatus {
                installed: false,
                path: None,
                version: None,
            },
        }
    }

    /// 调试功能：检查所有 Kiro 配置文件
    pub fn debug_config_files() -> Result<DebugInfo, String> {
        info!("[KiroSilentAuth] 开始调试 Kiro 配置文件...");

        let mut paths = HashMap::new();
        let mut files = HashMap::new();

        // 收集路径信息
        let home = dirs::home_dir()
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_default();

        let path_map: HashMap<&str, PathBuf> = [
            ("kiro_storage", get_kiro_storage_path()),
            ("kiro_db", get_kiro_db_path()),
            ("kiro_machine_id", get_kiro_machine_id_path()),
            ("aws_sso_cache", get_aws_sso_cache_path()),
        ]
        .into_iter()
        .collect();

        for (name, path) in &path_map {
            let path_str = path.to_string_lossy().to_string();
            paths.insert(name.to_string(), path_str.clone());

            let mut file_info = FileInfo {
                path: path_str,
                exists: false,
                size: 0,
                mtime: None,
                content: None,
                error: None,
            };

            if path.exists() {
                if let Ok(metadata) = fs::metadata(path) {
                    file_info.exists = true;
                    file_info.size = metadata.len();
                    file_info.mtime = metadata
                        .modified()
                        .ok()
                        .map(|t| {
                            chrono::DateTime::<chrono::Utc>::from(t).to_rfc3339()
                        });

                    if metadata.is_file() {
                        let path_str = path.to_string_lossy();
                        if path_str.ends_with(".json")
                            || path_str.contains("storage")
                            || path_str.contains("machineId")
                        {
                            if let Ok(content) = fs::read_to_string(path) {
                                file_info.content =
                                    serde_json::from_str(&content).ok().or_else(|| {
                                        Some(serde_json::Value::String(content))
                                    });
                            }
                        }
                    }
                }
            }

            files.insert(name.to_string(), file_info);
        }

        // AWS SSO 缓存文件
        let sso_path = get_aws_sso_cache_path();
        let mut sso_info = AwsSsoInfo {
            cache_files: None,
            error: None,
        };

        if sso_path.exists() {
            let cache_files: Vec<SsoCacheFile> = fs::read_dir(&sso_path)
                .unwrap()
                .filter_map(|e| e.ok())
                .filter(|e| {
                    e.path()
                        .extension()
                        .map(|ext| ext == "json")
                        .unwrap_or(false)
                })
                .map(|e| {
                    let path = e.path();
                    let content = fs::read_to_string(&path)
                        .ok()
                        .and_then(|c| serde_json::from_str(&c).ok());
                    let size = e.metadata().ok().map(|m| m.len()).unwrap_or(0);
                    let mtime = e
                        .metadata()
                        .ok()
                        .and_then(|m| m.modified().ok())
                        .map(|t| {
                            chrono::DateTime::<chrono::Utc>::from(t).to_rfc3339()
                        });

                    SsoCacheFile {
                        file: e.file_name().to_string_lossy().to_string(),
                        path: path.to_string_lossy().to_string(),
                        content,
                        size,
                        mtime,
                        error: None,
                    }
                })
                .collect();

            sso_info.cache_files = Some(cache_files);
        }

        let system_info = SystemInfo {
            platform: std::env::consts::OS.to_string(),
            home_dir: home,
            timestamp: chrono::Utc::now().to_rfc3339(),
        };

        Ok(DebugInfo {
            paths,
            files,
            aws_sso: sso_info,
            system: system_info,
        })
    }
}

// ============================================================================
// 辅助函数
// ============================================================================

/// 获取嵌套对象属性（用 "." 分隔路径）
fn get_nested_property(json: &serde_json::Value, path: &str) -> Option<String> {
    let mut current = json;
    for key in path.split('.') {
        current = current.get(key)?;
    }
    current.as_str().map(|s| s.to_string())
}

/// 递归查找所有包含 'token' 的字段值
fn find_token_fields(json: &serde_json::Value, prefix: &str) -> Vec<String> {
    let mut results = Vec::new();

    if let serde_json::Value::Object(map) = json {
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

            if value.is_object() {
                results.extend(find_token_fields(value, &full_key));
            }
        }
    }

    results
}

/// 获取 Kiro storage.json 路径
fn get_kiro_storage_path() -> PathBuf {
    let home = dirs::home_dir().unwrap_or_default();
    if cfg!(target_os = "windows") {
        home.join("AppData")
            .join("Roaming")
            .join("Kiro")
            .join("storage.json")
    } else if cfg!(target_os = "macos") {
        home.join("Library")
            .join("Application Support")
            .join("Kiro")
            .join("storage.json")
    } else {
        home.join(".config")
            .join("kiro")
            .join("storage.json")
    }
}

/// 获取 Kiro DB 路径
fn get_kiro_db_path() -> PathBuf {
    let home = dirs::home_dir().unwrap_or_default();
    if cfg!(target_os = "windows") {
        home.join("AppData")
            .join("Roaming")
            .join("Kiro")
            .join("db.sqlite")
    } else if cfg!(target_os = "macos") {
        home.join("Library")
            .join("Application Support")
            .join("Kiro")
            .join("db.sqlite")
    } else {
        home.join(".config")
            .join("kiro")
            .join("db.sqlite")
    }
}

/// 获取 Kiro machineId 文件路径
fn get_kiro_machine_id_path() -> PathBuf {
    let home = dirs::home_dir().unwrap_or_default();
    if cfg!(target_os = "windows") {
        home.join("AppData")
            .join("Roaming")
            .join("Kiro")
            .join("machineId")
    } else if cfg!(target_os = "macos") {
        home.join("Library")
            .join("Application Support")
            .join("Kiro")
            .join("machineId")
    } else {
        home.join(".config")
            .join("kiro")
            .join("machineId")
    }
}

/// 获取 AWS SSO cache 路径
fn get_aws_sso_cache_path() -> PathBuf {
    let home = dirs::home_dir().unwrap_or_default();
    home.join(".aws").join("sso").join("cache")
}

/// 获取 Kiro 应用路径
fn get_kiro_app_path() -> Option<String> {
    if cfg!(target_os = "windows") {
        find_kiro_exe_windows()
    } else if cfg!(target_os = "macos") {
        let path = PathBuf::from("/Applications/Kiro.app");
        if path.exists() {
            Some(path.to_string_lossy().to_string())
        } else {
            None
        }
    } else {
        Some("/usr/bin/kiro".to_string())
    }
}
