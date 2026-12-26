/// 拦截目标域名清单
pub const TARGET_PROXY_DOMAINS: &[&str] = &[
    "api2.cursor.sh",
    "api3.cursor.sh",
    "cursor.sh",
    "cursor.com",
    "api.windsurf.com",
    "windsurf.com",
    "app.warp.dev",
    "warp.dev",
    "codewhisperer.us-east-1.amazonaws.com",
    "qoder.aliyun.com",
];

/// 检查域名是否命中 AI IDE 拦截规则
pub fn is_target_domain(host: &str) -> bool {
    let clean_host = host.split(':').next().unwrap_or(host).trim();
    for domain in TARGET_PROXY_DOMAINS {
        if clean_host.eq_ignore_ascii_case(domain) || clean_host.ends_with(&format!(".{}", domain)) {
            return true;
        }
    }
    false
}
