use anyhow::Result;
use std::sync::Arc;
use tokio::sync::RwLock;

/// Qoder (通义灵码 / Cosy) 协议流水线
#[derive(Debug, Clone)]
pub struct QoderPipeline {
    pub current_cosy_token: Arc<RwLock<Option<String>>>,
    pub fake_cosy_machine_id: Arc<RwLock<Option<String>>>,
}

impl QoderPipeline {
    pub fn new() -> Self {
        Self {
            current_cosy_token: Arc::new(RwLock::new(None)),
            fake_cosy_machine_id: Arc::new(RwLock::new(None)),
        }
    }

    /// 处理 Qoder / Cosy 请求头部
    pub async fn process_qoder_headers(&self, headers_raw: &str) -> (String, bool) {
        let mut lines: Vec<String> = headers_raw.lines().map(|s| s.to_string()).collect();
        let mut modified = false;
        let tok = self.current_cosy_token.read().await;
        let mid = self.fake_cosy_machine_id.read().await;

        for line in lines.iter_mut() {
            let lower = line.to_lowercase();
            if lower.starts_with("authorization:") || lower.starts_with("x-cosy-token:") {
                if let Some(ref t) = *tok {
                    *line = format!("x-cosy-token: {}", t);
                    modified = true;
                }
            } else if lower.starts_with("cosy-machineid:") {
                if let Some(ref id) = *mid {
                    *line = format!("cosy-machineid: {}", id);
                    modified = true;
                }
            }
        }

        (lines.join("\r\n"), modified)
    }
}
