use serde::{Deserialize, Serialize};

/// Chrome 浏览器 TLS 指纹模拟配置
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChromeTlsFingerprint {
    pub ja3_hash: String,
    pub user_agent: String,
    pub alpn_protocols: Vec<String>,
    pub sec_ch_ua: String,
}

impl Default for ChromeTlsFingerprint {
    fn default() -> Self {
        Self {
            ja3_hash: "771,4865-4866-4867-49195-49199-49196-49200-52393-52392-49171-49172-156-157-47-53,0-23-65281-10-11-35-16-5-13-18-51-45-43-27-17513-21,29-23-24,0".to_string(),
            user_agent: "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/133.0.0.0 Safari/537.36".to_string(),
            alpn_protocols: vec!["h2".to_string(), "http/1.1".to_string()],
            sec_ch_ua: "\"Not(A:Brand\";v=\"99\", \"Google Chrome\";v=\"133\", \"Chromium\";v=\"133\"".to_string(),
        }
    }
}
