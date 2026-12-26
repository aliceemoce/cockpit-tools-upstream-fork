use anyhow::Result;
use std::sync::Arc;
use tokio::sync::RwLock;

/// Windsurf / Devin 请求改写流水线
#[derive(Debug, Clone)]
pub struct WindsurfPipeline {
    pub current_token: Arc<RwLock<Option<String>>>,
    pub fake_installation_id: Arc<RwLock<Option<String>>>,
}

impl WindsurfPipeline {
    pub fn new() -> Self {
        Self {
            current_token: Arc::new(RwLock::new(None)),
            fake_installation_id: Arc::new(RwLock::new(None)),
        }
    }

    /// 处理发往 *.windsurf.com 的请求
    pub async fn process_windsurf_headers(&self, headers_raw: &str) -> (String, bool) {
        let mut lines: Vec<String> = headers_raw.lines().map(|s| s.to_string()).collect();
        let mut modified = false;
        let tok = self.current_token.read().await;
        let iid = self.fake_installation_id.read().await;

        for line in lines.iter_mut() {
            let lower = line.to_lowercase();
            if lower.starts_with("authorization:") {
                if let Some(ref t) = *tok {
                    *line = format!("Authorization: Bearer {}", t);
                    modified = true;
                }
            } else if lower.starts_with("x-installation-id:") {
                if let Some(ref id) = *iid {
                    *line = format!("x-installation-id: {}", id);
                    modified = true;
                }
            }
        }

        (lines.join("\r\n"), modified)
    }
}
