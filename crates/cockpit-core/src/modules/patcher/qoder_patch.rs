use anyhow::Result;

/// Qoder (通义灵码 / Cosy) 环境变量注入与配置检查
pub fn get_qoder_proxy_environment(proxy_port: u16) -> Vec<(String, String)> {
    vec![
        ("NIRVANA_QODER_PROXY".to_string(), format!("http://127.0.0.1:{}", proxy_port)),
        ("QODER_HTTPDNS".to_string(), "false".to_string()),
        ("NODE_TLS_REJECT_UNAUTHORIZED".to_string(), "0".to_string()),
    ]
}
