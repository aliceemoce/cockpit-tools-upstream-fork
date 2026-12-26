use serde::{Deserialize, Serialize};

/// 上游代理配置
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpstreamProxyConfig {
    pub enabled: bool,
    pub proxy_url: String, // e.g. "http://127.0.0.1:7890" or "socks5://127.0.0.1:7890"
    pub bypass_domains: Vec<String>,
}

impl Default for UpstreamProxyConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            proxy_url: "http://127.0.0.1:7890".to_string(),
            bypass_domains: vec!["localhost".to_string(), "127.0.0.1".to_string()],
        }
    }
}
