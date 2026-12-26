use anyhow::{Context, Result};
use std::fs;
use std::path::PathBuf;

/// Windows Hosts 文件管理
pub struct HostsManager;

impl HostsManager {
    #[cfg(target_os = "windows")]
    fn get_hosts_path() -> PathBuf {
        let win_dir = std::env::var("WINDIR").unwrap_or_else(|_| "C:\\Windows".to_string());
        PathBuf::from(win_dir).join("System32\\drivers\\etc\\hosts")
    }

    #[cfg(not(target_os = "windows"))]
    fn get_hosts_path() -> PathBuf {
        PathBuf::from("/etc/hosts")
    }

    /// 向 Hosts 添加拦截重定向条目
    pub fn add_intercept_rules(domains: &[&str], target_ip: &str) -> Result<()> {
        let hosts_path = Self::get_hosts_path();
        if !hosts_path.exists() {
            return Err(anyhow::anyhow!("hosts file not found at {:?}", hosts_path));
        }

        let content = fs::read_to_string(&hosts_path).context("Failed to read hosts file")?;

        // 移除旧规则
        let cleaned = Self::remove_existing_block(&content);

        let mut block = String::from("\n# <<< nirvana-proxy cockpit-tools START <<<\n");
        for domain in domains {
            block.push_str(&format!("{} {}\n", target_ip, domain));
        }
        block.push_str("# <<< nirvana-proxy cockpit-tools END <<<\n");

        let mut new_content = cleaned;
        new_content.push_str(&block);

        fs::write(&hosts_path, new_content).context("Failed to write to hosts file (Administrator privilege required)")?;
        Ok(())
    }

    /// 移除 Cockpit 注入的 Hosts 规则
    pub fn remove_intercept_rules() -> Result<()> {
        let hosts_path = Self::get_hosts_path();
        if !hosts_path.exists() {
            return Ok(());
        }

        let content = fs::read_to_string(&hosts_path).context("Failed to read hosts file")?;
        let cleaned = Self::remove_existing_block(&content);

        if cleaned != content {
            fs::write(&hosts_path, cleaned).context("Failed to clean hosts file")?;
        }
        Ok(())
    }

    fn remove_existing_block(content: &str) -> String {
        let start_marker = "# <<< nirvana-proxy cockpit-tools START <<<";
        let end_marker = "# <<< nirvana-proxy cockpit-tools END <<<";

        if let Some(start_idx) = content.find(start_marker) {
            if let Some(end_idx) = content.find(end_marker) {
                let end_pos = end_idx + end_marker.len();
                let mut result = String::new();
                result.push_str(&content[..start_idx].trim_end());
                result.push('\n');
                if end_pos < content.len() {
                    result.push_str(&content[end_pos..].trim_start());
                }
                return result;
            }
        }
        content.to_string()
    }
}
