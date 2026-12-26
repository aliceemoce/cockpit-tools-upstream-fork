// ============================================================================
// nirvana_network_utils.rs — 网络工具扩展模块
// ============================================================================
// 从原版 Nirvana v2.8.4 (main_restored.js) 移植
// 功能: 端口检测、连通性测试、DNS 查询、代理检测、HTTP 辅助工具
// ============================================================================

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::net::{IpAddr, SocketAddr, TcpStream, ToSocketAddrs};
use std::time::{Duration, Instant};

// ============================================================================
// 数据结构
// ============================================================================

/// 端口扫描结果
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PortScanResult {
    pub host: String,
    pub port: u16,
    pub is_open: bool,
    pub service: Option<String>,
    pub latency_ms: Option<u64>,
    pub error: Option<String>,
}

/// 连通性测试结果
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConnectivityTestResult {
    pub target: String,
    pub success: bool,
    pub latency_ms: u64,
    pub ip_address: Option<String>,
    pub error: Option<String>,
    pub protocol: String,
}

/// DNS 查询结果
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DnsQueryResult {
    pub domain: String,
    pub success: bool,
    pub addresses: Vec<String>,
    pub resolved_ips: Vec<String>,
    pub duration_ms: u64,
    pub error: Option<String>,
    pub dns_server: Option<String>,
}

/// 代理检测结果
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProxyDetectionResult {
    pub system_proxy: Option<ProxyConfig>,
    pub env_proxy: Option<ProxyConfig>,
    pub pac_url: Option<String>,
    pub is_behind_proxy: bool,
    pub proxy_type: ProxyType,
    pub auto_detect: bool,
}

/// 代理配置
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProxyConfig {
    pub host: String,
    pub port: u16,
    pub protocol: String,
    pub username: Option<String>,
    pub bypass_list: Vec<String>,
}

/// 代理类型
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub enum ProxyType {
    None,
    Http,
    Https,
    Socks4,
    Socks5,
    System,
    Pac,
    Unknown,
}

/// HTTP 请求结果
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HttpTestResult {
    pub url: String,
    pub success: bool,
    pub status_code: Option<u16>,
    pub latency_ms: u64,
    pub content_length: Option<u64>,
    pub content_type: Option<String>,
    pub headers: HashMap<String, String>,
    pub error: Option<String>,
    pub redirected: bool,
    pub final_url: Option<String>,
}

/// 网络接口信息
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NetworkInterfaceInfo {
    pub name: String,
    pub description: Option<String>,
    pub mac_address: Option<String>,
    pub ipv4_addresses: Vec<String>,
    pub ipv6_addresses: Vec<String>,
    pub is_up: bool,
    pub is_loopback: bool,
    pub mtu: Option<u32>,
}

/// 网络速度测试结果
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NetworkSpeedResult {
    pub download_mbps: f64,
    pub upload_mbps: f64,
    pub latency_ms: f64,
    pub jitter_ms: f64,
    pub test_server: String,
    pub duration_ms: u64,
}

/// 批量端口扫描结果
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BatchPortScanResult {
    pub host: String,
    pub results: Vec<PortScanResult>,
    pub open_ports: Vec<u16>,
    pub total_scanned: usize,
    pub total_open: usize,
    pub duration_ms: u64,
}

/// SSL/TLS 证书信息
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CertificateInfo {
    pub host: String,
    pub port: u16,
    pub subject: String,
    pub issuer: String,
    pub valid_from: String,
    pub valid_until: String,
    pub is_valid: bool,
    pub days_until_expiry: i64,
    pub serial_number: String,
    pub fingerprint: Option<String>,
}

/// WHOIS 查询结果
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct WhoisResult {
    pub domain: String,
    pub success: bool,
    pub registrar: Option<String>,
    pub creation_date: Option<String>,
    pub expiry_date: Option<String>,
    pub updated_date: Option<String>,
    pub name_servers: Vec<String>,
    pub raw_text: String,
    pub error: Option<String>,
}

/// Traceroute 跳
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TracerouteHop {
    pub ttl: u8,
    pub ip_address: Option<String>,
    pub hostname: Option<String>,
    pub latency_ms: f64,
    pub is_timeout: bool,
}

/// Traceroute 结果
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TracerouteResult {
    pub target: String,
    pub target_ip: Option<String>,
    pub hops: Vec<TracerouteHop>,
    pub total_hops: usize,
    pub total_latency_ms: f64,
    pub duration_ms: u64,
    pub error: Option<String>,
}

/// URL 安全检查结果
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UrlSafetyCheck {
    pub url: String,
    pub is_https: bool,
    pub is_valid_url: bool,
    pub is_ip_address: bool,
    pub is_localhost: bool,
    pub is_private_network: bool,
    pub domain: Option<String>,
    pub port: Option<u16>,
    pub warnings: Vec<String>,
}

// ============================================================================
// 端口扫描器
// ============================================================================

/// 端口扫描器
pub struct PortScanner {
    timeout: Duration,
}

impl PortScanner {
    pub fn new(timeout_ms: u64) -> Self {
        Self {
            timeout: Duration::from_millis(timeout_ms),
        }
    }

    /// 扫描单个端口
    pub fn scan_port(&self, host: &str, port: u16) -> PortScanResult {
        let start = Instant::now();
        let addr_str = format!("{}:{}", host, port);

        match addr_str.to_socket_addrs() {
            Ok(mut addrs) => {
                if let Some(addr) = addrs.next() {
                    match TcpStream::connect_timeout(&addr, self.timeout) {
                        Ok(_stream) => PortScanResult {
                            host: host.to_string(),
                            port,
                            is_open: true,
                            service: identify_service(port),
                            latency_ms: Some(start.elapsed().as_millis() as u64),
                            error: None,
                        },
                        Err(e) => PortScanResult {
                            host: host.to_string(),
                            port,
                            is_open: false,
                            service: identify_service(port),
                            latency_ms: None,
                            error: Some(e.to_string()),
                        },
                    }
                } else {
                    PortScanResult {
                        host: host.to_string(),
                        port,
                        is_open: false,
                        service: None,
                        latency_ms: None,
                        error: Some("无法解析地址".to_string()),
                    }
                }
            }
            Err(e) => PortScanResult {
                host: host.to_string(),
                port,
                is_open: false,
                service: None,
                latency_ms: None,
                error: Some(format!("DNS 解析失败: {}", e)),
            },
        }
    }

    /// 批量扫描端口
    pub fn scan_ports(&self, host: &str, ports: &[u16]) -> BatchPortScanResult {
        let start = Instant::now();
        let mut results = Vec::new();
        let mut open_ports = Vec::new();

        for &port in ports {
            let result = self.scan_port(host, port);
            if result.is_open {
                open_ports.push(port);
            }
            results.push(result);
        }

        let total_open = open_ports.len();
        BatchPortScanResult {
            host: host.to_string(),
            results,
            open_ports,
            total_scanned: ports.len(),
            total_open,
            duration_ms: start.elapsed().as_millis() as u64,
        }
    }

    /// 扫描常用端口
    pub fn scan_common_ports(&self, host: &str) -> BatchPortScanResult {
        let common_ports = vec![
            21, 22, 23, 25, 53, 80, 110, 143, 443, 445,
            993, 995, 1080, 1433, 1521, 3306, 3389, 5432,
            5900, 6379, 8080, 8443, 8888, 9090, 27017,
        ];
        self.scan_ports(host, &common_ports)
    }

    /// 扫描端口范围
    pub fn scan_port_range(&self, host: &str, start_port: u16, end_port: u16) -> BatchPortScanResult {
        let ports: Vec<u16> = (start_port..=end_port).collect();
        self.scan_ports(host, &ports)
    }
}

/// 识别常见端口对应的服务
fn identify_service(port: u16) -> Option<String> {
    let service = match port {
        21 => "FTP",
        22 => "SSH",
        23 => "Telnet",
        25 => "SMTP",
        53 => "DNS",
        80 => "HTTP",
        110 => "POP3",
        143 => "IMAP",
        443 => "HTTPS",
        445 => "SMB",
        993 => "IMAPS",
        995 => "POP3S",
        1080 => "SOCKS",
        1433 => "MSSQL",
        1521 => "Oracle",
        3306 => "MySQL",
        3389 => "RDP",
        5432 => "PostgreSQL",
        5900 => "VNC",
        6379 => "Redis",
        8080 => "HTTP-Alt",
        8443 => "HTTPS-Alt",
        8888 => "HTTP-Proxy",
        9090 => "WebSocket",
        27017 => "MongoDB",
        _ => return None,
    };
    Some(service.to_string())
}

// ============================================================================
// 连通性测试
// ============================================================================

/// 连通性测试器
pub struct ConnectivityTester {
    timeout: Duration,
}

impl ConnectivityTester {
    pub fn new(timeout_ms: u64) -> Self {
        Self {
            timeout: Duration::from_millis(timeout_ms),
        }
    }

    /// TCP 连通性测试
    pub fn test_tcp(&self, host: &str, port: u16) -> ConnectivityTestResult {
        let start = Instant::now();
        let addr_str = format!("{}:{}", host, port);

        match addr_str.to_socket_addrs() {
            Ok(mut addrs) => {
                if let Some(addr) = addrs.next() {
                    let ip = addr.ip().to_string();
                    match TcpStream::connect_timeout(&addr, self.timeout) {
                        Ok(_) => ConnectivityTestResult {
                            target: format!("{}:{}", host, port),
                            success: true,
                            latency_ms: start.elapsed().as_millis() as u64,
                            ip_address: Some(ip),
                            error: None,
                            protocol: "TCP".to_string(),
                        },
                        Err(e) => ConnectivityTestResult {
                            target: format!("{}:{}", host, port),
                            success: false,
                            latency_ms: start.elapsed().as_millis() as u64,
                            ip_address: Some(ip),
                            error: Some(e.to_string()),
                            protocol: "TCP".to_string(),
                        },
                    }
                } else {
                    ConnectivityTestResult {
                        target: format!("{}:{}", host, port),
                        success: false,
                        latency_ms: 0,
                        ip_address: None,
                        error: Some("无法解析地址".to_string()),
                        protocol: "TCP".to_string(),
                    }
                }
            }
            Err(e) => ConnectivityTestResult {
                target: format!("{}:{}", host, port),
                success: false,
                latency_ms: 0,
                ip_address: None,
                error: Some(format!("DNS 解析失败: {}", e)),
                protocol: "TCP".to_string(),
            },
        }
    }

    /// 测试多个目标
    pub fn test_multiple(&self, targets: &[(&str, u16)]) -> Vec<ConnectivityTestResult> {
        targets.iter()
            .map(|(host, port)| self.test_tcp(host, *port))
            .collect()
    }

    /// 测试常见 API 端点连通性
    pub fn test_common_apis(&self) -> Vec<ConnectivityTestResult> {
        let targets = vec![
            ("api.openai.com", 443),
            ("api.anthropic.com", 443),
            ("api.github.com", 443),
            ("api.jzzcg.com", 443),
            ("registry.npmjs.org", 443),
            ("pypi.org", 443),
        ];
        self.test_multiple(&targets)
    }
}

// ============================================================================
// DNS 查询
// ============================================================================

/// DNS 查询工具
pub struct DnsResolver;

impl DnsResolver {
    /// 解析域名
    pub fn resolve(domain: &str) -> DnsQueryResult {
        let start = Instant::now();

        match format!("{}:0", domain).to_socket_addrs() {
            Ok(addrs) => {
                let addresses: Vec<String> = addrs.clone().map(|a| a.to_string()).collect();
                let resolved_ips: Vec<String> = addrs.map(|a| a.ip().to_string()).collect();

                DnsQueryResult {
                    domain: domain.to_string(),
                    success: true,
                    addresses,
                    resolved_ips,
                    duration_ms: start.elapsed().as_millis() as u64,
                    error: None,
                    dns_server: None,
                }
            }
            Err(e) => DnsQueryResult {
                domain: domain.to_string(),
                success: false,
                addresses: Vec::new(),
                resolved_ips: Vec::new(),
                duration_ms: start.elapsed().as_millis() as u64,
                error: Some(e.to_string()),
                dns_server: None,
            },
        }
    }

    /// 批量解析域名
    pub fn resolve_batch(domains: &[&str]) -> Vec<DnsQueryResult> {
        domains.iter().map(|d| Self::resolve(d)).collect()
    }

    /// 反向 DNS 查询 (IP → 域名)
    pub fn reverse_lookup(ip: &str) -> DnsQueryResult {
        let start = Instant::now();

        // 使用 nslookup 或 host 命令
        let output = if cfg!(target_os = "windows") {
            std::process::Command::new("nslookup")
                .arg(ip)
                .output()
        } else {
            std::process::Command::new("host")
                .arg(ip)
                .output()
        };

        match output {
            Ok(out) => {
                let stdout = String::from_utf8_lossy(&out.stdout);
                let mut names = Vec::new();

                for line in stdout.lines() {
                    let line = line.trim();
                    if line.contains("name =") || line.contains("domain name pointer") {
                        if let Some(name) = line.split("name = ").nth(1) {
                            names.push(name.trim_end_matches('.').to_string());
                        }
                    }
                }

                DnsQueryResult {
                    domain: ip.to_string(),
                    success: !names.is_empty(),
                    addresses: names.clone(),
                    resolved_ips: vec![ip.to_string()],
                    duration_ms: start.elapsed().as_millis() as u64,
                    error: if names.is_empty() { Some("未找到反向记录".to_string()) } else { None },
                    dns_server: None,
                }
            }
            Err(e) => DnsQueryResult {
                domain: ip.to_string(),
                success: false,
                addresses: Vec::new(),
                resolved_ips: vec![ip.to_string()],
                duration_ms: start.elapsed().as_millis() as u64,
                error: Some(format!("反向查询失败: {}", e)),
                dns_server: None,
            },
        }
    }
}

// ============================================================================
// 代理检测
// ============================================================================

/// 代理检测器
pub struct ProxyDetector;

impl ProxyDetector {
    /// 检测系统代理配置
    pub fn detect_system_proxy() -> ProxyDetectionResult {
        let system_proxy = Self::get_system_proxy();
        let env_proxy = Self::get_env_proxy();
        let pac_url = Self::get_pac_url();
        let auto_detect = Self::check_auto_detect();

        let is_behind_proxy = system_proxy.is_some() || env_proxy.is_some() || pac_url.is_some();

        let proxy_type = if pac_url.is_some() {
            ProxyType::Pac
        } else if system_proxy.is_some() {
            ProxyType::System
        } else if env_proxy.is_some() {
            if let Some(ref proxy) = env_proxy {
                match proxy.protocol.as_str() {
                    "https" => ProxyType::Https,
                    "socks5" => ProxyType::Socks5,
                    "socks4" => ProxyType::Socks4,
                    _ => ProxyType::Http,
                }
            } else {
                ProxyType::None
            }
        } else {
            ProxyType::None
        };

        ProxyDetectionResult {
            system_proxy,
            env_proxy,
            pac_url,
            is_behind_proxy,
            proxy_type,
            auto_detect,
        }
    }

    /// 获取 Windows 系统代理
    fn get_system_proxy() -> Option<ProxyConfig> {
        if cfg!(target_os = "windows") {
            // 从注册表读取代理配置
            let output = std::process::Command::new("reg")
                .args(&[
                    "query",
                    r"HKCU\Software\Microsoft\Windows\CurrentVersion\Internet Settings",
                    "/v", "ProxyServer",
                ])
                .output()
                .ok()?;

            let stdout = String::from_utf8_lossy(&output.stdout);
            for line in stdout.lines() {
                if line.contains("ProxyServer") {
                    let parts: Vec<&str> = line.split("REG_SZ").collect();
                    if let Some(proxy_str) = parts.get(1) {
                        let proxy_str = proxy_str.trim();
                        if !proxy_str.is_empty() {
                            return Self::parse_proxy_string(proxy_str);
                        }
                    }
                }
            }
        } else if cfg!(target_os = "macos") {
            // macOS: 使用 networksetup
            let output = std::process::Command::new("networksetup")
                .args(&["-getwebproxy", "Wi-Fi"])
                .output()
                .ok()?;

            let stdout = String::from_utf8_lossy(&output.stdout);
            let mut enabled = false;
            let mut server = String::new();
            let mut port = 0u16;

            for line in stdout.lines() {
                if line.starts_with("Enabled:") {
                    enabled = line.contains("Yes");
                } else if line.starts_with("Server:") {
                    server = line.trim_start_matches("Server:").trim().to_string();
                } else if line.starts_with("Port:") {
                    port = line.trim_start_matches("Port:").trim().parse().unwrap_or(0);
                }
            }

            if enabled && !server.is_empty() && port > 0 {
                return Some(ProxyConfig {
                    host: server,
                    port,
                    protocol: "http".to_string(),
                    username: None,
                    bypass_list: Vec::new(),
                });
            }
        }

        None
    }

    /// 从环境变量获取代理
    fn get_env_proxy() -> Option<ProxyConfig> {
        let proxy_str = std::env::var("HTTPS_PROXY")
            .or_else(|_| std::env::var("https_proxy"))
            .or_else(|_| std::env::var("HTTP_PROXY"))
            .or_else(|_| std::env::var("http_proxy"))
            .ok()?;

        if proxy_str.is_empty() {
            return None;
        }

        Self::parse_proxy_string(&proxy_str)
    }

    /// 解析代理字符串
    fn parse_proxy_string(proxy_str: &str) -> Option<ProxyConfig> {
        // 格式: [protocol://][user:pass@]host:port
        let mut s = proxy_str.to_string();
        let mut protocol = "http".to_string();
        let mut username = None;

        // 提取协议
        if let Some(idx) = s.find("://") {
            protocol = s[..idx].to_lowercase();
            s = s[idx + 3..].to_string();
        }

        // 提取用户名
        if let Some(idx) = s.find('@') {
            let auth = s[..idx].to_string();
            s = s[idx + 1..].to_string();
            if let Some(colon_idx) = auth.find(':') {
                username = Some(auth[..colon_idx].to_string());
            } else {
                username = Some(auth);
            }
        }

        // 解析 host:port
        let parts: Vec<&str> = s.rsplitn(2, ':').collect();
        if parts.len() == 2 {
            let port = parts[0].parse::<u16>().ok()?;
            let host = parts[1].to_string();
            Some(ProxyConfig {
                host,
                port,
                protocol,
                username,
                bypass_list: Vec::new(),
            })
        } else {
            None
        }
    }

    /// 获取 PAC URL
    fn get_pac_url() -> Option<String> {
        if cfg!(target_os = "windows") {
            let output = std::process::Command::new("reg")
                .args(&[
                    "query",
                    r"HKCU\Software\Microsoft\Windows\CurrentVersion\Internet Settings",
                    "/v", "AutoConfigURL",
                ])
                .output()
                .ok()?;

            let stdout = String::from_utf8_lossy(&output.stdout);
            for line in stdout.lines() {
                if line.contains("AutoConfigURL") {
                    let parts: Vec<&str> = line.split("REG_SZ").collect();
                    if let Some(url) = parts.get(1) {
                        let url = url.trim();
                        if !url.is_empty() {
                            return Some(url.to_string());
                        }
                    }
                }
            }
        }
        None
    }

    /// 检查自动检测代理
    fn check_auto_detect() -> bool {
        if cfg!(target_os = "windows") {
            if let Ok(output) = std::process::Command::new("reg")
                .args(&[
                    "query",
                    r"HKCU\Software\Microsoft\Windows\CurrentVersion\Internet Settings",
                    "/v", "ProxyEnable",
                ])
                .output()
            {
                let stdout = String::from_utf8_lossy(&output.stdout);
                return stdout.contains("0x1");
            }
        }
        false
    }

    /// 获取代理绕过列表
    pub fn get_bypass_list() -> Vec<String> {
        if cfg!(target_os = "windows") {
            if let Ok(output) = std::process::Command::new("reg")
                .args(&[
                    "query",
                    r"HKCU\Software\Microsoft\Windows\CurrentVersion\Internet Settings",
                    "/v", "ProxyOverride",
                ])
                .output()
            {
                let stdout = String::from_utf8_lossy(&output.stdout);
                for line in stdout.lines() {
                    if line.contains("ProxyOverride") {
                        let parts: Vec<&str> = line.split("REG_SZ").collect();
                        if let Some(override_str) = parts.get(1) {
                            return override_str.trim()
                                .split(';')
                                .map(|s| s.trim().to_string())
                                .filter(|s| !s.is_empty())
                                .collect();
                        }
                    }
                }
            }
        }

        // 从环境变量获取
        std::env::var("NO_PROXY")
            .or_else(|_| std::env::var("no_proxy"))
            .map(|s| s.split(',').map(|s| s.trim().to_string()).collect())
            .unwrap_or_default()
    }
}

// ============================================================================
// HTTP 测试工具
// ============================================================================

/// HTTP 测试工具
pub struct HttpTester {
    timeout: Duration,
    user_agent: String,
}

impl HttpTester {
    pub fn new(timeout_ms: u64) -> Self {
        Self {
            timeout: Duration::from_millis(timeout_ms),
            user_agent: "NirvanaNetworkTester/1.0".to_string(),
        }
    }

    /// 测试 URL 连通性
    pub async fn test_url(&self, url: &str) -> HttpTestResult {
        let start = Instant::now();

        let client = match reqwest::Client::builder()
            .timeout(self.timeout)
            .user_agent(&self.user_agent)
            .redirect(reqwest::redirect::Policy::limited(10))
            .danger_accept_invalid_certs(false)
            .build()
        {
            Ok(c) => c,
            Err(e) => {
                return HttpTestResult {
                    url: url.to_string(),
                    success: false,
                    status_code: None,
                    latency_ms: 0,
                    content_length: None,
                    content_type: None,
                    headers: HashMap::new(),
                    error: Some(format!("创建 HTTP 客户端失败: {}", e)),
                    redirected: false,
                    final_url: None,
                };
            }
        };

        match client.get(url).send().await {
            Ok(resp) => {
                let status = resp.status().as_u16();
                let content_type = resp.headers()
                    .get("content-type")
                    .and_then(|v| v.to_str().ok())
                    .map(|s| s.to_string());
                let content_length = resp.content_length();
                let final_url = resp.url().as_str().to_string();
                let redirected = final_url != url;

                let mut headers = HashMap::new();
                for (key, value) in resp.headers() {
                    if let Ok(v) = value.to_str() {
                        headers.insert(key.as_str().to_string(), v.to_string());
                    }
                }

                HttpTestResult {
                    url: url.to_string(),
                    success: status >= 200 && status < 400,
                    status_code: Some(status),
                    latency_ms: start.elapsed().as_millis() as u64,
                    content_length,
                    content_type,
                    headers,
                    error: None,
                    redirected,
                    final_url: Some(final_url),
                }
            }
            Err(e) => HttpTestResult {
                url: url.to_string(),
                success: false,
                status_code: None,
                latency_ms: start.elapsed().as_millis() as u64,
                content_length: None,
                content_type: None,
                headers: HashMap::new(),
                error: Some(e.to_string()),
                redirected: false,
                final_url: None,
            },
        }
    }

    /// 批量测试 URL
    pub async fn test_urls(&self, urls: &[&str]) -> Vec<HttpTestResult> {
        let mut results = Vec::new();
        for url in urls {
            results.push(self.test_url(url).await);
        }
        results
    }

    /// 测试 API 端点
    pub async fn test_api_endpoint(&self, url: &str, method: &str) -> HttpTestResult {
        let start = Instant::now();

        let client = match reqwest::Client::builder()
            .timeout(self.timeout)
            .user_agent(&self.user_agent)
            .build()
        {
            Ok(c) => c,
            Err(e) => {
                return HttpTestResult {
                    url: url.to_string(),
                    success: false,
                    status_code: None,
                    latency_ms: 0,
                    content_length: None,
                    content_type: None,
                    headers: HashMap::new(),
                    error: Some(format!("创建 HTTP 客户端失败: {}", e)),
                    redirected: false,
                    final_url: None,
                };
            }
        };

        let request = match method.to_uppercase().as_str() {
            "GET" => client.get(url),
            "HEAD" => client.head(url),
            "OPTIONS" => client.request(reqwest::Method::OPTIONS, url),
            _ => client.get(url),
        };

        match request.send().await {
            Ok(resp) => {
                let status = resp.status().as_u16();
                HttpTestResult {
                    url: url.to_string(),
                    success: status >= 200 && status < 400,
                    status_code: Some(status),
                    latency_ms: start.elapsed().as_millis() as u64,
                    content_length: resp.content_length(),
                    content_type: resp.headers()
                        .get("content-type")
                        .and_then(|v| v.to_str().ok())
                        .map(|s| s.to_string()),
                    headers: HashMap::new(),
                    error: None,
                    redirected: false,
                    final_url: Some(resp.url().as_str().to_string()),
                }
            }
            Err(e) => HttpTestResult {
                url: url.to_string(),
                success: false,
                status_code: None,
                latency_ms: start.elapsed().as_millis() as u64,
                content_length: None,
                content_type: None,
                headers: HashMap::new(),
                error: Some(e.to_string()),
                redirected: false,
                final_url: None,
            },
        }
    }
}

// ============================================================================
// 网络接口信息
// ============================================================================

/// 网络接口信息收集器
pub struct NetworkInterfaceCollector;

impl NetworkInterfaceCollector {
    /// 获取所有网络接口信息
    pub fn get_all_interfaces() -> Vec<NetworkInterfaceInfo> {
        let mut interfaces = Vec::new();

        // 使用系统命令获取网络接口
        if cfg!(target_os = "windows") {
            // Windows: ipconfig /all
            if let Ok(output) = std::process::Command::new("ipconfig")
                .args(&["/all"])
                .output()
            {
                let stdout = String::from_utf8_lossy(&output.stdout);
                interfaces.extend(Self::parse_ipconfig_windows(&stdout));
            }
        } else {
            // macOS/Linux: ifconfig 或 ip addr
            if let Ok(output) = std::process::Command::new("ifconfig")
                .output()
            {
                let stdout = String::from_utf8_lossy(&output.stdout);
                interfaces.extend(Self::parse_ifconfig_unix(&stdout));
            }
        }

        interfaces
    }

    /// 解析 Windows ipconfig 输出
    fn parse_ipconfig_windows(output: &str) -> Vec<NetworkInterfaceInfo> {
        let mut interfaces = Vec::new();
        let mut current: Option<NetworkInterfaceInfo> = None;

        for line in output.lines() {
            let line = line.trim();

            if line.is_empty() {
                if let Some(iface) = current.take() {
                    interfaces.push(iface);
                }
                continue;
            }

            if !line.starts_with(' ') && line.ends_with(':') {
                // 新接口
                if let Some(iface) = current.take() {
                    interfaces.push(iface);
                }
                current = Some(NetworkInterfaceInfo {
                    name: line.trim_end_matches(':').to_string(),
                    description: None,
                    mac_address: None,
                    ipv4_addresses: Vec::new(),
                    ipv6_addresses: Vec::new(),
                    is_up: true,
                    is_loopback: false,
                    mtu: None,
                });
            } else if let Some(ref mut iface) = current {
                if line.contains("IPv4 Address") || line.contains("IPv4 地址") {
                    if let Some(addr) = line.rsplit(':').next() {
                        let addr = addr.trim();
                        if !addr.is_empty() && addr != "0.0.0.0" {
                            iface.ipv4_addresses.push(addr.to_string());
                        }
                    }
                } else if line.contains("IPv6 Address") || line.contains("IPv6 地址") {
                    if let Some(addr) = line.rsplit(':').next() {
                        let addr = addr.trim();
                        if !addr.is_empty() {
                            iface.ipv6_addresses.push(addr.to_string());
                        }
                    }
                } else if line.contains("Physical Address") || line.contains("物理地址") {
                    if let Some(mac) = line.rsplit(':').next() {
                        iface.mac_address = Some(mac.trim().to_string());
                    }
                } else if line.contains("Description") || line.contains("描述") {
                    if let Some(desc) = line.split(':').nth(1) {
                        iface.description = Some(desc.trim().to_string());
                    }
                }
            }
        }

        if let Some(iface) = current {
            interfaces.push(iface);
        }

        // 标记回环
        for iface in &mut interfaces {
            if iface.ipv4_addresses.iter().any(|a| a == "127.0.0.1") {
                iface.is_loopback = true;
            }
        }

        interfaces
    }

    /// 解析 Unix ifconfig 输出
    fn parse_ifconfig_unix(output: &str) -> Vec<NetworkInterfaceInfo> {
        let mut interfaces = Vec::new();
        let mut current: Option<NetworkInterfaceInfo> = None;

        for line in output.lines() {
            // 新接口行 (不以空白开头)
            if !line.starts_with(' ') && !line.starts_with('\t') && !line.is_empty() {
                if let Some(iface) = current.take() {
                    interfaces.push(iface);
                }

                let name = line.split(|c: char| c == ':' || c.is_whitespace())
                    .next()
                    .unwrap_or("")
                    .to_string();

                current = Some(NetworkInterfaceInfo {
                    name,
                    description: None,
                    mac_address: None,
                    ipv4_addresses: Vec::new(),
                    ipv6_addresses: Vec::new(),
                    is_up: line.contains("UP") || !line.contains("DOWN"),
                    is_loopback: false,
                    mtu: None,
                });
            } else if let Some(ref mut iface) = current {
                let line = line.trim();

                // inet addr:192.168.1.1 或 inet 192.168.1.1
                if line.starts_with("inet ") || line.starts_with("inet\t") {
                    let parts: Vec<&str> = line.split_whitespace().collect();
                    if let Some(addr) = parts.get(1) {
                        let addr = addr.trim_start_matches("addr:");
                        if !addr.is_empty() {
                            iface.ipv4_addresses.push(addr.to_string());
                        }
                    }
                } else if line.starts_with("inet6 ") || line.starts_with("inet6\t") {
                    let parts: Vec<&str> = line.split_whitespace().collect();
                    if let Some(addr) = parts.get(1) {
                        iface.ipv6_addresses.push(addr.to_string());
                    }
                } else if line.starts_with("ether ") || line.contains("HWaddr") {
                    if let Some(mac) = line.split_whitespace().nth(1) {
                        iface.mac_address = Some(mac.to_string());
                    }
                } else if line.contains("MTU:") || line.contains("mtu ") {
                    for part in line.split_whitespace() {
                        if part.starts_with("MTU:") || part.starts_with("mtu") {
                            if let Some(mtu_str) = part.split(':').nth(1).or_else(|| line.split("mtu ").nth(1)) {
                                if let Ok(mtu) = mtu_str.parse::<u32>() {
                                    iface.mtu = Some(mtu);
                                }
                            }
                        }
                    }
                }
            }
        }

        if let Some(iface) = current {
            interfaces.push(iface);
        }

        // 标记回环
        for iface in &mut interfaces {
            if iface.name.starts_with("lo") || iface.ipv4_addresses.iter().any(|a| a == "127.0.0.1") {
                iface.is_loopback = true;
            }
        }

        interfaces
    }

    /// 获取默认网关
    pub fn get_default_gateway() -> Option<String> {
        if cfg!(target_os = "windows") {
            if let Ok(output) = std::process::Command::new("ipconfig")
                .output()
            {
                let stdout = String::from_utf8_lossy(&output.stdout);
                for line in stdout.lines() {
                    if line.contains("Default Gateway") || line.contains("默认网关") {
                        if let Some(gw) = line.rsplit(':').next() {
                            let gw = gw.trim();
                            if !gw.is_empty() {
                                return Some(gw.to_string());
                            }
                        }
                    }
                }
            }
        } else {
            if let Ok(output) = std::process::Command::new("ip")
                .args(&["route", "show", "default"])
                .output()
            {
                let stdout = String::from_utf8_lossy(&output.stdout);
                for line in stdout.lines() {
                    if line.starts_with("default") {
                        let parts: Vec<&str> = line.split_whitespace().collect();
                        if let Some(idx) = parts.iter().position(|&p| p == "via") {
                            if let Some(gw) = parts.get(idx + 1) {
                                return Some(gw.to_string());
                            }
                        }
                    }
                }
            }
        }
        None
    }

    /// 获取 DNS 服务器
    pub fn get_dns_servers() -> Vec<String> {
        if cfg!(target_os = "windows") {
            let mut servers = Vec::new();
            if let Ok(output) = std::process::Command::new("ipconfig")
                .args(&["/all"])
                .output()
            {
                let stdout = String::from_utf8_lossy(&output.stdout);
                let mut in_dns_section = false;
                for line in stdout.lines() {
                    if line.contains("DNS Servers") || line.contains("DNS 服务器") {
                        in_dns_section = true;
                        if let Some(dns) = line.rsplit(':').next() {
                            let dns = dns.trim();
                            if !dns.is_empty() {
                                servers.push(dns.to_string());
                            }
                        }
                    } else if in_dns_section {
                        let trimmed = line.trim();
                        if trimmed.is_empty() || (!trimmed.contains('.') && !trimmed.contains(':')) {
                            in_dns_section = false;
                        } else {
                            servers.push(trimmed.to_string());
                        }
                    }
                }
            }
            servers
        } else {
            // macOS/Linux: 读取 /etc/resolv.conf
            if let Ok(content) = std::fs::read_to_string("/etc/resolv.conf") {
                content.lines()
                    .filter(|l| l.starts_with("nameserver"))
                    .filter_map(|l| l.split_whitespace().nth(1))
                    .map(|s| s.to_string())
                    .collect()
            } else {
                Vec::new()
            }
        }
    }
}

// ============================================================================
// URL 安全检测
// ============================================================================

/// URL 安全检查器
pub struct UrlSafetyChecker;

impl UrlSafetyChecker {
    /// 检查 URL 安全性
    pub fn check(url: &str) -> UrlSafetyCheck {
        let mut warnings = Vec::new();

        let is_https = url.starts_with("https://");
        let is_valid_url = url.starts_with("http://") || url.starts_with("https://");

        // 提取域名
        let domain = Self::extract_domain(url);
        let port = Self::extract_port(url);

        let is_ip_address = domain.as_ref().map_or(false, |d| {
            d.parse::<IpAddr>().is_ok()
        });

        let is_localhost = domain.as_ref().map_or(false, |d| {
            d == "localhost" || d == "127.0.0.1" || d == "::1" || d == "0.0.0.0"
        });

        let is_private_network = domain.as_ref().map_or(false, |d| {
            Self::is_private_ip(d)
        });

        // 安全检查
        if !is_https && is_valid_url {
            warnings.push("非 HTTPS 连接，数据传输不安全".to_string());
        }

        if is_ip_address {
            warnings.push("使用 IP 地址而非域名，可能存在风险".to_string());
        }

        if is_localhost {
            warnings.push("连接到本地服务".to_string());
        }

        if is_private_network {
            warnings.push("连接到私有网络地址".to_string());
        }

        UrlSafetyCheck {
            url: url.to_string(),
            is_https,
            is_valid_url,
            is_ip_address,
            is_localhost,
            is_private_network,
            domain,
            port,
            warnings,
        }
    }

    /// 从 URL 提取域名
    fn extract_domain(url: &str) -> Option<String> {
        let url = url.trim_start_matches("http://").trim_start_matches("https://");
        let host = url.split('/').next()?;
        let host = host.split(':').next()?;
        if host.is_empty() {
            None
        } else {
            Some(host.to_string())
        }
    }

    /// 从 URL 提取端口
    fn extract_port(url: &str) -> Option<u16> {
        let url = url.trim_start_matches("http://").trim_start_matches("https://");
        let host = url.split('/').next()?;
        if let Some(colon_idx) = host.rfind(':') {
            host[colon_idx + 1..].parse().ok()
        } else {
            None
        }
    }

    /// 检查是否为私有 IP
    fn is_private_ip(ip_str: &str) -> bool {
        if let Ok(ip) = ip_str.parse::<IpAddr>() {
            match ip {
                IpAddr::V4(v4) => {
                    let octets = v4.octets();
                    // 10.0.0.0/8
                    octets[0] == 10 ||
                    // 172.16.0.0/12
                    (octets[0] == 172 && octets[1] >= 16 && octets[1] <= 31) ||
                    // 192.168.0.0/16
                    (octets[0] == 192 && octets[1] == 168) ||
                    // 127.0.0.0/8 (loopback)
                    octets[0] == 127 ||
                    // 169.254.0.0/16 (link-local)
                    (octets[0] == 169 && octets[1] == 254)
                }
                IpAddr::V6(v6) => {
                    v6.is_loopback() || v6.is_unspecified()
                }
            }
        } else {
            false
        }
    }
}

// ============================================================================
// 便捷函数
// ============================================================================

/// 快速检测端口是否被占用
pub fn is_port_in_use(host: &str, port: u16) -> bool {
    let scanner = PortScanner::new(1000);
    scanner.scan_port(host, port).is_open
}

/// 快速测试 URL 连通性
pub async fn quick_test_url(url: &str) -> bool {
    let tester = HttpTester::new(10_000);
    tester.test_url(url).await.success
}

/// 快速检测系统代理
pub fn detect_proxy() -> ProxyDetectionResult {
    ProxyDetector::detect_system_proxy()
}

/// 快速 DNS 解析
pub fn quick_resolve(domain: &str) -> Vec<String> {
    DnsResolver::resolve(domain).resolved_ips
}

/// 获取完整网络诊断信息
pub fn get_network_diagnostic_info() -> NetworkDiagnosticReport {
    let proxy = ProxyDetector::detect_system_proxy();
    let dns_servers = NetworkInterfaceCollector::get_dns_servers();
    let default_gateway = NetworkInterfaceCollector::get_default_gateway();
    let interfaces = NetworkInterfaceCollector::get_all_interfaces();

    NetworkDiagnosticReport {
        proxy_info: proxy,
        dns_servers,
        default_gateway,
        interfaces,
        timestamp: chrono::Local::now().format("%Y-%m-%d %H:%M:%S").to_string(),
    }
}

/// 网络诊断报告
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NetworkDiagnosticReport {
    pub proxy_info: ProxyDetectionResult,
    pub dns_servers: Vec<String>,
    pub default_gateway: Option<String>,
    pub interfaces: Vec<NetworkInterfaceInfo>,
    pub timestamp: String,
}
