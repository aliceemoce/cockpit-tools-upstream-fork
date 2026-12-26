use anyhow::{Context, Result};
use std::path::PathBuf;
use std::process::{Child, Command};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::Arc;
use tokio::sync::RwLock;

#[cfg(target_os = "windows")]
use std::os::windows::process::CommandExt;

/// Sidecar 代理引擎状态
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct SidecarStatus {
    pub is_running: bool,
    pub pid: Option<u32>,
    pub binary_path: String,
    pub proxy_port: u16,
    pub auto_linked_accounts_count: usize,
    pub last_error: Option<String>,
}

/// Nirvana 代理原生 Sidecar 引擎管理器
pub struct SidecarManager {
    child: Arc<RwLock<Option<Child>>>,
    is_running: Arc<AtomicBool>,
    pid: Arc<AtomicU32>,
    proxy_port: u16,
    binary_path: PathBuf,
}

impl SidecarManager {
    pub fn new(proxy_port: Option<u16>) -> Self {
        let binary_path = Self::get_default_binary_path();
        Self {
            child: Arc::new(RwLock::new(None)),
            is_running: Arc::new(AtomicBool::new(false)),
            pid: Arc::new(AtomicU32::new(0)),
            proxy_port: proxy_port.unwrap_or(18080),
            binary_path,
        }
    }

    /// 获取 Sidecar 二进制路径
    pub fn get_default_binary_path() -> PathBuf {
        dirs::home_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join(".antigravity_cockpit")
            .join("bin")
            .join("nirvana-proxy.exe")
    }

    /// 启动 Sidecar 代理引擎并静默无窗运行
    pub async fn start(&self) -> Result<SidecarStatus> {
        if self.is_running.load(Ordering::SeqCst) {
            return self.get_status().await;
        }

        if !self.binary_path.exists() {
            return Err(anyhow::anyhow!(
                "Nirvana proxy binary not found at {:?}",
                self.binary_path
            ));
        }

        let mut cmd = Command::new(&self.binary_path);

        #[cfg(target_os = "windows")]
        {
            // CREATE_NO_WINDOW = 0x08000000 (完全静默后台运行)
            cmd.creation_flags(0x08000000);
        }

        // 启动子进程
        let child = cmd
            .spawn()
            .context(format!("Failed to spawn {:?}", self.binary_path))?;

        let pid = child.id();
        self.pid.store(pid, Ordering::SeqCst);
        self.is_running.store(true, Ordering::SeqCst);

        {
            let mut guard = self.child.write().await;
            *guard = Some(child);
        }

        tracing::info!(
            "Nirvana Proxy Sidecar launched successfully (PID: {})",
            pid
        );

        self.get_status().await
    }

    /// 停止 Sidecar 代理引擎
    pub async fn stop(&self) -> Result<()> {
        self.is_running.store(false, Ordering::SeqCst);
        self.pid.store(0, Ordering::SeqCst);

        let mut guard = self.child.write().await;
        if let Some(mut child) = guard.take() {
            let _ = child.kill();
            let _ = child.wait();
            tracing::info!("Nirvana Proxy Sidecar stopped");
        }
        Ok(())
    }

    /// 获取当前 Sidecar 状态与联动指标
    pub async fn get_status(&self) -> Result<SidecarStatus> {
        let is_running = self.is_running.load(Ordering::SeqCst);
        let pid_val = self.pid.load(Ordering::SeqCst);
        let pid = if is_running && pid_val > 0 {
            Some(pid_val)
        } else {
            None
        };

        Ok(SidecarStatus {
            is_running,
            pid,
            binary_path: self.binary_path.to_string_lossy().to_string(),
            proxy_port: self.proxy_port,
            auto_linked_accounts_count: 0,
            last_error: None,
        })
    }
}
