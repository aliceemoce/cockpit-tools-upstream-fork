use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;

/// 同步到代理账号池的结构
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProxyPoolAccountEntry {
    pub email: String,
    pub token: String,
    pub refresh_token: Option<String>,
    pub account_type: String,
    pub status: String,
    pub last_used_at: i64,
}

/// 账号池同步器
pub struct ProxyAccountPoolSynchronizer;

impl ProxyAccountPoolSynchronizer {
    /// 获取本地账号池共享同步文件路径
    pub fn get_pool_sync_file_path() -> PathBuf {
        dirs::home_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join(".antigravity_cockpit")
            .join("proxy_account_pool.json")
    }

    /// 将 Cockpit 本地管理的账号推送到代理池
    pub fn push_accounts_to_proxy_pool(
        accounts: Vec<ProxyPoolAccountEntry>,
    ) -> Result<usize> {
        let path = Self::get_pool_sync_file_path();
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }

        let json_data = serde_json::to_string_pretty(&accounts)
            .context("Failed to serialize proxy pool accounts")?;

        fs::write(&path, json_data)
            .context(format!("Failed to write proxy pool accounts to {:?}", path))?;

        let count = accounts.len();
        tracing::info!(
            "Successfully synchronized {} accounts from Cockpit to Nirvana Proxy pool",
            count
        );
        Ok(count)
    }

    /// 读取当前代理池账号快照
    pub fn read_proxy_pool_snapshot() -> Result<Vec<ProxyPoolAccountEntry>> {
        let path = Self::get_pool_sync_file_path();
        if !path.exists() {
            return Ok(Vec::new());
        }

        let content = fs::read_to_string(&path)?;
        let entries: Vec<ProxyPoolAccountEntry> = serde_json::from_str(&content)?;
        Ok(entries)
    }
}
