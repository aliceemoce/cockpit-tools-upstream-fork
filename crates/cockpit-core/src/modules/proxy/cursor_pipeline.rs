use anyhow::{Context, Result};
use std::sync::Arc;
use tokio::sync::RwLock;

/// Cursor 请求拦截与改写流水线
#[derive(Debug, Clone)]
pub struct CursorPipeline {
    pub current_token: Arc<RwLock<Option<String>>>,
    pub current_machine_id: Arc<RwLock<Option<String>>>,
    pub switch_on_exhaust_enabled: bool,
}

impl CursorPipeline {
    pub fn new() -> Self {
        Self {
            current_token: Arc::new(RwLock::new(None)),
            current_machine_id: Arc::new(RwLock::new(None)),
            switch_on_exhaust_enabled: true,
        }
    }

    /// 改写发往 api2.cursor.sh 的请求头部
    pub async fn process_request_headers(
        &self,
        headers_raw: &str,
    ) -> Result<(String, bool)> {
        let mut lines: Vec<String> = headers_raw.lines().map(|s| s.to_string()).collect();
        let mut modified = false;

        let token_guard = self.current_token.read().await;
        let machine_id_guard = self.current_machine_id.read().await;

        for line in lines.iter_mut() {
            let lower = line.to_lowercase();
            // 拦截替换 Authorization Bearer
            if lower.starts_with("authorization:") {
                if let Some(ref token) = *token_guard {
                    *line = format!("Authorization: Bearer {}", token.trim_start_matches("Bearer ").trim());
                    modified = true;
                }
            }
            // 拦截替换 X-Cursor-Checksum
            else if lower.starts_with("x-cursor-checksum:") {
                *line = "x-cursor-checksum: 0000000000000000000000000000000000000000000000000000000000000000".to_string();
                modified = true;
            }
            // 拦截替换 X-Machine-Id
            else if lower.starts_with("x-machine-id:") || lower.starts_with("x-cursor-client-version:") {
                if let Some(ref mid) = *machine_id_guard {
                    if lower.starts_with("x-machine-id:") {
                        *line = format!("x-machine-id: {}", mid);
                        modified = true;
                    }
                }
            }
        }

        let result = lines.join("\r\n");
        Ok((result, modified))
    }

    /// 检查上游响应是否指示配额耗尽或封禁
    pub fn inspect_response_status_and_body(
        &self,
        status_code: u16,
        body: &str,
    ) -> CursorResponseVerdict {
        if status_code == 429 || status_code == 402 {
            return CursorResponseVerdict::QuotaExceeded;
        }
        if status_code == 401 || status_code == 403 {
            if body.contains("account_banned") || body.contains("banned") || body.contains("user_not_found") {
                return CursorResponseVerdict::AccountBanned;
            }
            return CursorResponseVerdict::Unauthorized;
        }
        if body.contains("QUOTA_EXCEEDED") || body.contains("quota exceeded") || body.contains("out of credits") {
            return CursorResponseVerdict::QuotaExceeded;
        }
        CursorResponseVerdict::Normal
    }
}

/// 响应判定结果
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CursorResponseVerdict {
    Normal,
    QuotaExceeded,
    AccountBanned,
    Unauthorized,
}
