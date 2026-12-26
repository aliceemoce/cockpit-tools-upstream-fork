use anyhow::Result;
use std::sync::Arc;
use tokio::sync::RwLock;

/// Kiro (Amazon Q / CodeWhisperer) 协议流水线
#[derive(Debug, Clone)]
pub struct KiroPipeline {
    pub current_profile_arn: Arc<RwLock<Option<String>>>,
}

impl KiroPipeline {
    pub fn new() -> Self {
        Self {
            current_profile_arn: Arc::new(RwLock::new(None)),
        }
    }

    /// 处理发往 codewhisperer.us-east-1.amazonaws.com 的请求
    pub async fn process_kiro_headers(&self, headers_raw: &str) -> (String, bool) {
        let mut lines: Vec<String> = headers_raw.lines().map(|s| s.to_string()).collect();
        let mut modified = false;
        let arn = self.current_profile_arn.read().await;

        for line in lines.iter_mut() {
            let lower = line.to_lowercase();
            if lower.starts_with("x-amzn-codewhisperer-profile-arn:") {
                if let Some(ref a) = *arn {
                    *line = format!("x-amzn-codewhisperer-profile-arn: {}", a);
                    modified = true;
                }
            }
        }

        (lines.join("\r\n"), modified)
    }
}
