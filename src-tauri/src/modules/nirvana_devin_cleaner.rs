// nirvana_devin_cleaner.rs — Devin/Windsurf 编辑器环境清理器
// 移植自 main_restored.js:2959-3216 (class tp / DevinCleaner)
// 功能: 清理缓存/Cookie/登录状态，支持优雅关闭进程

use std::path::{Path, PathBuf};
use std::fs;
use std::time::Duration;
use serde::{Deserialize, Serialize};

/// DevinCleaner 状态信息
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CleanerStatus {
    pub cache_size_mb: Option<f64>,
    pub has_state_db: bool,
}

/// 清理结果
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CleanResult {
    pub success: bool,
    pub message: String,
}

/// DevinCleaner — Devin/Windsurf 编辑器环境清理器
/// 负责清理缓存、Cookie、登录状态，支持优雅关闭进程
pub struct DevinCleaner {
    windsurf_path: PathBuf,
    paths_to_clean: Vec<&'static str>,
    login_keys: Vec<&'static str>,
}

impl DevinCleaner {
    /// 创建新的清理器实例
    /// `windsurf_path` — Windsurf/Devin 用户数据目录
    pub fn new(windsurf_path: PathBuf) -> Self {
        Self {
            windsurf_path,
            paths_to_clean: vec![
                "Local Storage/leveldb",
                "Session Storage",
                "Network/Cookies",
                "Network/Trust Tokens",
                "Cache",
                "Code Cache",
                "GPUCache",
                "DawnCache",
                "DawnGraphiteCache",
                "DawnWebGPUCache",
                "Service Worker",
                "blob_storage",
            ],
            login_keys: vec![
                "windsurfAuthStatus",
                "codeium.windsurf",
                "windsurfOnboarding",
                "windsurf_auth-SEP RTU-usages",
                r#"secret://{"extensionId":"codeium.windsurf","key":"windsurf_auth.sessions"}"#,
            ],
        }
    }

    /// 获取 Windsurf 路径
    pub fn get_windsurf_path(&self) -> &Path {
        &self.windsurf_path
    }

    /// 格式化错误信息
    fn format_error(e: &dyn std::fmt::Display) -> String {
        format!("{}", e)
    }

    /// 获取当前状态（缓存大小 + 是否有 state.vscdb）
    pub fn get_status(&self) -> CleanerStatus {
        if !self.windsurf_path.exists() {
            return CleanerStatus {
                cache_size_mb: None,
                has_state_db: false,
            };
        }
        let cache_size = self.get_cache_size_mb();
        let state_db = self
            .windsurf_path
            .join("User")
            .join("globalStorage")
            .join("state.vscdb");
        CleanerStatus {
            cache_size_mb: Some(cache_size),
            has_state_db: state_db.exists(),
        }
    }

    /// 执行清理操作
    /// 1. 关闭 Windsurf 进程
    /// 2. 等待 2 秒
    /// 3. 清理缓存目录/文件
    /// 4. 备份 state.vscdb 并清除登录键
    pub async fn clean_cache(&self) -> CleanResult {
        if !self.windsurf_path.exists() {
            return CleanResult {
                success: false,
                message: "未找到 Devin 缓存目录".to_string(),
            };
        }

        tracing::info!("[cleaner] 正在关闭 Windsurf...");
        self.close_windsurf().await;
        tracing::info!("[cleaner] Windsurf 已关闭，等待 2 秒...");
        tokio::time::sleep(Duration::from_secs(2)).await;

        let mut cleaned = Vec::new();
        let mut failed = Vec::new();

        // 清理缓存路径
        for path_rel in &self.paths_to_clean {
            let full_path = self.windsurf_path.join(path_rel);
            if full_path.exists() {
                match if full_path.is_file() {
                    fs::remove_file(&full_path)
                } else {
                    fs::remove_dir_all(&full_path)
                } {
                    Ok(_) => cleaned.push(path_rel.to_string()),
                    Err(e) => failed.push(format!("{}: {}", path_rel, Self::format_error(&e))),
                }
            }
        }

        // 备份并清理 state.vscdb 中的登录键
        let state_db_path = self
            .windsurf_path
            .join("User")
            .join("globalStorage")
            .join("state.vscdb");

        if state_db_path.exists() {
            // 备份 state.vscdb
            let timestamp = chrono::Utc::now()
                .format("%Y%m%dT%H%M%S")
                .to_string()
                .replace('-', "")
                .replace(':', "");
            let backup_path = state_db_path
                .parent()
                .unwrap_or(&state_db_path)
                .join(format!("state.vscdb.auth_clean_bak_{}", timestamp));

            if let Err(e) = fs::copy(&state_db_path, &backup_path) {
                failed.push(format!("state.vscdb 备份失败: {}", e));
            }

            // 用 rusqlite 清除登录键
            match rusqlite::Connection::open(&state_db_path) {
                Ok(conn) => {
                    for key in &self.login_keys {
                        match conn.execute(
                            "DELETE FROM ItemTable WHERE key = ?1",
                            rusqlite::params![key],
                        ) {
                            Ok(changes) => {
                                if changes > 0 {
                                    cleaned.push(format!("login:{}", key));
                                }
                            }
                            Err(e) => failed.push(format!("login:{}: {}", key, e)),
                        }
                    }
                }
                Err(e) => {
                    failed.push(format!("login_state_db: {}", e));
                }
            }
        }

        // 构建结果消息
        if failed.is_empty() {
            CleanResult {
                success: true,
                message: format!(
                    "清理完成！（已保留历史记录与工作区设置）\n\n已清理 {} 项",
                    cleaned.len()
                ),
            }
        } else {
            CleanResult {
                success: true,
                message: format!(
                    "清理完成！（已尽量保留历史记录与工作区设置）\n\n已清理 {} 项\n失败 {} 项\n\n失败详情：\n{}",
                    cleaned.len(),
                    failed.len(),
                    failed.join("\n")
                ),
            }
        }
    }

    /// 计算缓存大小 (MB)
    pub fn get_cache_size_mb(&self) -> f64 {
        let mut total_bytes: u64 = 0;
        for path_rel in &self.paths_to_clean {
            let full_path = self.windsurf_path.join(path_rel);
            if !full_path.exists() {
                continue;
            }
            if full_path.is_file() {
                if let Ok(meta) = fs::metadata(&full_path) {
                    total_bytes += meta.len();
                }
            } else if full_path.is_dir() {
                Self::walk_dir_size(&full_path, &mut total_bytes);
            }
        }
        total_bytes as f64 / (1024.0 * 1024.0)
    }

    /// 递归计算目录大小
    fn walk_dir_size(dir: &Path, total: &mut u64) {
        let entries = match fs::read_dir(dir) {
            Ok(e) => e,
            Err(_) => return,
        };
        for entry in entries {
            match entry {
                Ok(e) => {
                    let path = e.path();
                    if path.is_dir() {
                        Self::walk_dir_size(&path, total);
                    } else if path.is_file() {
                        if let Ok(meta) = fs::metadata(&path) {
                            *total += meta.len();
                        }
                    }
                }
                Err(_) => continue,
            }
        }
    }

    /// 启动 Windsurf/Devin 进程
    pub fn start_windsurf(&self) -> CleanResult {
        #[cfg(target_os = "macos")]
        {
            // macOS: open -a Devin 或 open -a <自定义路径>
            let app_name = if self.windsurf_path.to_string_lossy().contains("Devin") {
                "Devin"
            } else {
                "Windsurf"
            };
            match std::process::Command::new("open")
                .args(["-a", app_name])
                .spawn()
            {
                Ok(_) => CleanResult {
                    success: true,
                    message: format!("编辑器已在 macOS 上启动 ({})", app_name),
                },
                Err(e) => CleanResult {
                    success: false,
                    message: format!("在 macOS 上启动失败: {}", e),
                },
            }
        }

        #[cfg(target_os = "windows")]
        {
            // Windows: explorer.exe <path>
            let path_str = self.windsurf_path.to_string_lossy();
            if path_str.is_empty() {
                return CleanResult {
                    success: false,
                    message: "未找到 Devin 安装路径，请在拉号页面手动选择".to_string(),
                };
            }
            match std::process::Command::new("explorer.exe")
                .arg(self.windsurf_path.as_path())
                .spawn()
            {
                Ok(_) => CleanResult {
                    success: true,
                    message: format!("编辑器已启动: {} (via explorer.exe)", path_str),
                },
                Err(e) => CleanResult {
                    success: false,
                    message: format!("启动失败: {}", e),
                },
            }
        }

        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        {
            CleanResult {
                success: false,
                message: "不支持的平台".to_string(),
            }
        }
    }

    /// 优雅关闭 Windsurf 进程
    pub async fn close_windsurf(&self) {
        #[cfg(target_os = "macos")]
        {
            // macOS: 尝试 osascript quit → pkill -9
            let app_names = vec!["Devin", "Windsurf"];
            for app in &app_names {
                // 检查进程是否存在
                let pgrep = tokio::process::Command::new("pgrep")
                    .args(["-f", app])
                    .output()
                    .await;
                if pgrep.is_err() || !pgrep.unwrap().status.success() {
                    continue;
                }

                // 尝试优雅退出
                let _ = tokio::process::Command::new("osascript")
                    .args(["-e", &format!("tell application \"{}\" to quit", app)])
                    .output()
                    .await;
                tracing::info!("[cleaner] macOS: 已请求 {} 优雅退出", app);

                tokio::time::sleep(Duration::from_secs(2)).await;

                // 检查是否还在运行，强制关闭
                let pgrep2 = tokio::process::Command::new("pgrep")
                    .args(["-f", app])
                    .output()
                    .await;
                if let Ok(output) = pgrep2 {
                    if output.status.success() && !output.stdout.is_empty() {
                        let _ = tokio::process::Command::new("pkill")
                            .args(["-9", "-f", app])
                            .output()
                            .await;
                        tracing::info!("[cleaner] macOS: 强制关闭 {}", app);
                        tokio::time::sleep(Duration::from_millis(1500)).await;
                    }
                }
            }
        }

        #[cfg(target_os = "windows")]
        {
            // Windows: taskkill → taskkill /F
            let process_names = vec!["Devin.exe", "Windsurf.exe"];
            let mut found = false;

            for proc_name in &process_names {
                let tasklist = tokio::process::Command::new("tasklist")
                    .args(["/FI", &format!("IMAGENAME eq {}", proc_name), "/NH"])
                    .output()
                    .await;

                if let Ok(output) = tasklist {
                    let stdout = String::from_utf8_lossy(&output.stdout);
                    if !stdout.to_lowercase().contains(&proc_name.to_lowercase()) {
                        continue;
                    }
                } else {
                    continue;
                }

                found = true;
                tracing::info!(
                    "[cleaner] 检测到 {} 正在运行，正在关闭...",
                    proc_name
                );

                // 尝试正常关闭
                let _ = tokio::process::Command::new("taskkill")
                    .args(["/IM", proc_name])
                    .output()
                    .await;

                tokio::time::sleep(Duration::from_millis(1500)).await;

                // 检查是否还在运行
                let tasklist2 = tokio::process::Command::new("tasklist")
                    .args(["/FI", &format!("IMAGENAME eq {}", proc_name), "/NH"])
                    .output()
                    .await;

                if let Ok(output) = tasklist2 {
                    let stdout = String::from_utf8_lossy(&output.stdout);
                    if stdout.to_lowercase().contains(&proc_name.to_lowercase()) {
                        tracing::info!("[cleaner] 强制关闭 {}...", proc_name);
                        let _ = tokio::process::Command::new("taskkill")
                            .args(["/IM", proc_name, "/F"])
                            .output()
                            .await;
                        tokio::time::sleep(Duration::from_millis(1500)).await;
                    }
                }
                tracing::info!("[cleaner] ✓ {} 已关闭", proc_name);
            }

            if !found {
                tracing::info!("[cleaner] Devin/Windsurf 未运行");
            }
        }
    }
}
