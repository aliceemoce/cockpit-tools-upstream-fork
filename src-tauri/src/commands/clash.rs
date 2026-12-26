use cockpit_core::modules::clash::{
    auto_select_fastest_node, extract_proxy_groups, ClashClient, ClashConfig, ClashGroupView,
    ClashProxyNode,
};
use std::collections::HashMap;

#[tauri::command]
pub async fn get_clash_proxies(api_url: Option<String>, secret: Option<String>) -> Result<HashMap<String, ClashProxyNode>, String> {
    let config = ClashConfig {
        api_url: api_url.unwrap_or_else(|| "http://127.0.0.1:9090".to_string()),
        secret,
        timeout_secs: 5,
    };
    let client = ClashClient::new(config);
    client.get_proxies().await.map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn get_clash_groups(api_url: Option<String>, secret: Option<String>) -> Result<Vec<ClashGroupView>, String> {
    let config = ClashConfig {
        api_url: api_url.unwrap_or_else(|| "http://127.0.0.1:9090".to_string()),
        secret,
        timeout_secs: 5,
    };
    let client = ClashClient::new(config);
    let proxies = client.get_proxies().await.map_err(|e| e.to_string())?;
    Ok(extract_proxy_groups(&proxies))
}

#[tauri::command]
pub async fn select_clash_proxy_node(
    group_name: String,
    node_name: String,
    api_url: Option<String>,
    secret: Option<String>,
) -> Result<(), String> {
    let config = ClashConfig {
        api_url: api_url.unwrap_or_else(|| "http://127.0.0.1:9090".to_string()),
        secret,
        timeout_secs: 5,
    };
    let client = ClashClient::new(config);
    client
        .select_proxy_node(&group_name, &node_name)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn test_clash_proxy_delay(
    proxy_name: String,
    test_url: Option<String>,
    api_url: Option<String>,
    secret: Option<String>,
) -> Result<u32, String> {
    let config = ClashConfig {
        api_url: api_url.unwrap_or_else(|| "http://127.0.0.1:9090".to_string()),
        secret,
        timeout_secs: 5,
    };
    let client = ClashClient::new(config);
    client
        .test_proxy_delay(&proxy_name, test_url.as_deref(), Some(4000))
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn auto_select_fastest_clash_node(
    group_name: String,
    test_url: Option<String>,
    api_url: Option<String>,
    secret: Option<String>,
) -> Result<String, String> {
    let config = ClashConfig {
        api_url: api_url.unwrap_or_else(|| "http://127.0.0.1:9090".to_string()),
        secret,
        timeout_secs: 5,
    };
    let client = ClashClient::new(config);
    auto_select_fastest_node(&client, &group_name, test_url.as_deref())
        .await
        .map_err(|e| e.to_string())
}
