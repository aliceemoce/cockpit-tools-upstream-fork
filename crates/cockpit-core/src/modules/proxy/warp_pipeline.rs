use anyhow::Result;
use std::sync::Arc;
use tokio::sync::RwLock;

/// Warp (AWS Cloud9/Warp) 协议改写与会话流水线
#[derive(Debug, Clone)]
pub struct WarpPipeline {
    pub current_firebase_token: Arc<RwLock<Option<String>>>,
    pub mcp_snapshot_enabled: bool,
}

impl WarpPipeline {
    pub fn new() -> Self {
        Self {
            current_firebase_token: Arc::new(RwLock::new(None)),
            mcp_snapshot_enabled: true,
        }
    }

    /// 处理 Warp 请求并拦截替换 Firebase 凭据
    pub async fn process_warp_headers(&self, headers_raw: &str) -> (String, bool) {
        let mut lines: Vec<String> = headers_raw.lines().map(|s| s.to_string()).collect();
        let mut modified = false;
        let token_guard = self.current_firebase_token.read().await;

        for line in lines.iter_mut() {
            let lower = line.to_lowercase();
            if lower.starts_with("authorization:") {
                if let Some(ref tok) = *token_guard {
                    *line = format!("Authorization: Bearer {}", tok);
                    modified = true;
                }
            } else if lower.starts_with("x-warp-client-id:") {
                *line = "x-warp-client-id: nirvana-cockpit-relay".to_string();
                modified = true;
            }
        }

        (lines.join("\r\n"), modified)
    }

    /// 生成伪造的 MCP Snapshot 响应
    pub fn generate_fake_mcp_snapshot(&self) -> String {
        serde_json::json!({
            "status": "ok",
            "mcp_servers": [],
            "timestamp": chrono::Utc::now().to_rfc3339()
        })
        .to_string()
    }
}
