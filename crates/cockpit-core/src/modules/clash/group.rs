use super::client::{ClashClient, ClashProxyNode};
use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// 策略组视图
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClashGroupView {
    pub name: String,
    pub group_type: String,
    pub current_node: String,
    pub all_nodes: Vec<String>,
}

/// 解析提取所有策略组
pub fn extract_proxy_groups(proxies: &HashMap<String, ClashProxyNode>) -> Vec<ClashGroupView> {
    let mut groups = Vec::new();
    for (name, node) in proxies {
        let ntype = node.node_type.to_uppercase();
        if ntype == "SELECTOR" || ntype == "URLTEST" || ntype == "FALLBACK" || ntype == "LOADBALANCE" {
            let current_node = node.now.clone().unwrap_or_default();
            let all_nodes = node.all.clone().unwrap_or_default();
            groups.push(ClashGroupView {
                name: name.clone(),
                group_type: node.node_type.clone(),
                current_node,
                all_nodes,
            });
        }
    }
    groups.sort_by(|a, b| a.name.cmp(&b.name));
    groups
}

/// 自动优选延迟最低的节点并切换
pub async fn auto_select_fastest_node(
    client: &ClashClient,
    group_name: &str,
    test_url: Option<&str>,
) -> Result<String> {
    let proxies = client.get_proxies().await?;
    let group = proxies
        .get(group_name)
        .ok_or_else(|| anyhow::anyhow!("Group '{}' not found in Clash", group_name))?;

    let nodes = group.all.as_ref().ok_or_else(|| {
        anyhow::anyhow!("Group '{}' has no candidate nodes", group_name)
    })?;

    let mut best_node = String::new();
    let mut min_delay = u32::MAX;

    for node_name in nodes {
        if let Ok(delay) = client.test_proxy_delay(node_name, test_url, Some(3000)).await {
            if delay > 0 && delay < min_delay {
                min_delay = delay;
                best_node = node_name.clone();
            }
        }
    }

    if !best_node.is_empty() {
        client.select_proxy_node(group_name, &best_node).await?;
        Ok(best_node)
    } else {
        Err(anyhow::anyhow!("No available nodes responded with valid delay in group '{}'", group_name))
    }
}
