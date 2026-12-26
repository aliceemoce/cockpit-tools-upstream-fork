use anyhow::{Context, Result};
use reqwest::Client;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::time::Duration;

/// Clash 节点信息
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClashProxyNode {
    pub name: String,
    #[serde(rename = "type")]
    pub node_type: String,
    pub udp: Option<bool>,
    pub xudp: Option<bool>,
    pub tfo: Option<bool>,
    pub history: Option<Vec<ClashDelayHistory>>,
    pub all: Option<Vec<String>>,
    pub now: Option<String>,
}

/// 延迟历史
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClashDelayHistory {
    pub time: String,
    pub delay: u32,
}

/// Clash 代理列表响应
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClashProxiesResponse {
    pub proxies: HashMap<String, ClashProxyNode>,
}

/// 节点延迟测试响应
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClashDelayResponse {
    pub delay: u32,
}

/// Clash 客户端配置
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClashConfig {
    pub api_url: String,
    pub secret: Option<String>,
    pub timeout_secs: u64,
}

impl Default for ClashConfig {
    fn default() -> Self {
        Self {
            api_url: "http://127.0.0.1:9090".to_string(),
            secret: None,
            timeout_secs: 5,
        }
    }
}

/// Clash 外部控制器客户端
#[derive(Debug, Clone)]
pub struct ClashClient {
    client: Client,
    config: ClashConfig,
}

impl ClashClient {
    pub fn new(config: ClashConfig) -> Self {
        let client = Client::builder()
            .timeout(Duration::from_secs(config.timeout_secs))
            .build()
            .unwrap_or_default();
        Self { client, config }
    }

    fn request_builder(&self, method: reqwest::Method, path: &str) -> reqwest::RequestBuilder {
        let url = format!("{}/{}", self.config.api_url.trim_end_matches('/'), path.trim_start_matches('/'));
        let mut builder = self.client.request(method, &url);
        if let Some(ref secret) = self.config.secret {
            if !secret.is_empty() {
                builder = builder.header("Authorization", format!("Bearer {}", secret));
            }
        }
        builder
    }

    /// 获取所有代理节点与策略组
    pub async fn get_proxies(&self) -> Result<HashMap<String, ClashProxyNode>> {
        let resp = self
            .request_builder(reqwest::Method::GET, "/proxies")
            .send()
            .await
            .context("Failed to request Clash /proxies")?;

        if !resp.status().is_success() {
            return Err(anyhow::anyhow!("Clash /proxies returned status {}", resp.status()));
        }

        let data: ClashProxiesResponse = resp.json().await.context("Failed to parse Clash proxies JSON")?;
        Ok(data.proxies)
    }

    /// 切换指定策略组的当前活动节点
    pub async fn select_proxy_node(&self, group_name: &str, node_name: &str) -> Result<()> {
        let encoded_group = urlencoding::encode(group_name);
        let path = format!("/proxies/{}", encoded_group);

        let body = serde_json::json!({
            "name": node_name
        });

        let resp = self
            .request_builder(reqwest::Method::PUT, &path)
            .json(&body)
            .send()
            .await
            .context(format!("Failed to switch proxy node for group '{}'", group_name))?;

        if !resp.status().is_success() && resp.status().as_u16() != 204 {
            return Err(anyhow::anyhow!(
                "Failed to switch node '{}' in group '{}', status: {}",
                node_name,
                group_name,
                resp.status()
            ));
        }

        Ok(())
    }

    /// 测速指定节点的延迟 (ms)
    pub async fn test_proxy_delay(&self, proxy_name: &str, test_url: Option<&str>, timeout_ms: Option<u64>) -> Result<u32> {
        let encoded_name = urlencoding::encode(proxy_name);
        let test_url = test_url.unwrap_or("https://api2.cursor.sh/health");
        let timeout = timeout_ms.unwrap_or(5000);
        let path = format!("/proxies/{}/delay?url={}&timeout={}", encoded_name, urlencoding::encode(test_url), timeout);

        let resp = self
            .request_builder(reqwest::Method::GET, &path)
            .send()
            .await
            .context(format!("Failed to test delay for proxy '{}'", proxy_name))?;

        if !resp.status().is_success() {
            return Err(anyhow::anyhow!(
                "Delay test failed for '{}', status: {}",
                proxy_name,
                resp.status()
            ));
        }

        let data: ClashDelayResponse = resp.json().await.context("Failed to parse delay test response")?;
        Ok(data.delay)
    }

    /// 检查 Clash 外部控制器是否在线
    pub async fn is_alive(&self) -> bool {
        self.request_builder(reqwest::Method::GET, "/version")
            .send()
            .await
            .map(|r| r.status().is_success())
            .unwrap_or(false)
    }
}
