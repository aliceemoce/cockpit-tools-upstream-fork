use super::ca::CaManager;
use super::dns_interceptor::is_target_domain;
use super::tlsfp::ChromeTlsFingerprint;
use crate::modules::clash::UpstreamProxyConfig;
use crate::modules::patcher::generate_deterministic_machine_ids;
use anyhow::{Context, Result};
use std::net::SocketAddr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::RwLock;

/// 代理引擎运行状态与统计
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct ProxyEngineStats {
    pub is_running: bool,
    pub listen_port: u16,
    pub intercepted_requests_count: u64,
    pub active_connections: usize,
    pub current_active_token_email: Option<String>,
}

/// 代理规则与动态配置
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct ProxyEngineConfig {
    pub listen_port: u16,
    pub enable_tls_spoof: bool,
    pub enable_auto_rotate_on_exhaust: bool,
    pub current_bearer_token: Option<String>,
    pub current_email: Option<String>,
    pub upstream_proxy: UpstreamProxyConfig,
}

impl Default for ProxyEngineConfig {
    fn default() -> Self {
        Self {
            listen_port: 18080,
            enable_tls_spoof: true,
            enable_auto_rotate_on_exhaust: true,
            current_bearer_token: None,
            current_email: None,
            upstream_proxy: UpstreamProxyConfig::default(),
        }
    }
}

/// Cockpit MITM 代理服务器引擎
pub struct ProxyEngine {
    pub config: Arc<RwLock<ProxyEngineConfig>>,
    pub ca_manager: Arc<CaManager>,
    pub is_running: Arc<AtomicBool>,
    pub stats: Arc<RwLock<ProxyEngineStats>>,
}

impl ProxyEngine {
    pub fn new(config: ProxyEngineConfig, ca_manager: CaManager) -> Self {
        let port = config.listen_port;
        Self {
            config: Arc::new(RwLock::new(config)),
            ca_manager: Arc::new(ca_manager),
            is_running: Arc::new(AtomicBool::new(false)),
            stats: Arc::new(RwLock::new(ProxyEngineStats {
                is_running: false,
                listen_port: port,
                intercepted_requests_count: 0,
                active_connections: 0,
                current_active_token_email: None,
            })),
        }
    }

    /// 启动代理服务器监听
    pub async fn start(&self) -> Result<()> {
        if self.is_running.load(Ordering::SeqCst) {
            return Ok(());
        }

        let port = self.config.read().await.listen_port;
        let addr = SocketAddr::from(([127, 0, 0, 1], port));
        let listener = TcpListener::bind(addr)
            .await
            .context(format!("Failed to bind proxy listener on port {}", port))?;

        self.is_running.store(true, Ordering::SeqCst);
        {
            let mut s = self.stats.write().await;
            s.is_running = true;
            s.listen_port = port;
        }

        let is_running_clone = self.is_running.clone();
        let config_clone = self.config.clone();
        let stats_clone = self.stats.clone();

        tokio::spawn(async move {
            tracing::info!("Cockpit MITM Proxy Server started on 127.0.0.1:{}", port);
            while is_running_clone.load(Ordering::SeqCst) {
                match listener.accept().await {
                    Ok((stream, client_addr)) => {
                        let cfg = config_clone.clone();
                        let st = stats_clone.clone();
                        tokio::spawn(async move {
                            if let Err(e) = Self::handle_client_connection(stream, client_addr, cfg, st).await {
                                tracing::debug!("Proxy connection error: {:?}", e);
                            }
                        });
                    }
                    Err(e) => {
                        if !is_running_clone.load(Ordering::SeqCst) {
                            break;
                        }
                        tracing::error!("Proxy accept error: {:?}", e);
                    }
                }
            }
            tracing::info!("Cockpit MITM Proxy Server stopped");
        });

        Ok(())
    }

    /// 停止代理服务器
    pub async fn stop(&self) {
        self.is_running.store(false, Ordering::SeqCst);
        let mut s = self.stats.write().await;
        s.is_running = false;
    }

    /// 处理客户端单个 TCP 连接
    async fn handle_client_connection(
        mut client_stream: TcpStream,
        _client_addr: SocketAddr,
        config: Arc<RwLock<ProxyEngineConfig>>,
        stats: Arc<RwLock<ProxyEngineStats>>,
    ) -> Result<()> {
        let mut buffer = [0u8; 4096];
        let n = client_stream.read(&mut buffer).await?;
        if n == 0 {
            return Ok(());
        }

        let request_str = String::from_utf8_lossy(&buffer[..n]);
        let mut lines = request_str.lines();
        let first_line = lines.next().unwrap_or("");

        // HTTP CONNECT 隧道代理 (HTTPS 拦截入口)
        if first_line.starts_with("CONNECT ") {
            let parts: Vec<&str> = first_line.split_whitespace().collect();
            if parts.len() >= 2 {
                let target_host = parts[1];
                let is_intercept = is_target_domain(target_host);

                // 统计拦截请求计数
                if is_intercept {
                    let mut s = stats.write().await;
                    s.intercepted_requests_count += 1;
                }

                // 建立与真实目标服务器或 Clash 上游的连接
                let upstream_config = { config.read().await.upstream_proxy.clone() };
                let upstream_stream = if upstream_config.enabled && !target_host.starts_with("127.0.0.1") {
                    let proxy_host = upstream_config.proxy_url.trim_start_matches("http://").trim_start_matches("https://");
                    TcpStream::connect(proxy_host).await?
                } else {
                    let addr = if target_host.contains(':') {
                        target_host.to_string()
                    } else {
                        format!("{}:443", target_host)
                    };
                    TcpStream::connect(addr).await?
                };

                // 向客户端回应 200 Connection Established
                client_stream
                    .write_all(b"HTTP/1.1 200 Connection Established\r\n\r\n")
                    .await?;

                // 双向流拷贝通道
                let (mut c_read, mut c_write) = client_stream.into_split();
                let (mut u_read, mut u_write) = upstream_stream.into_split();

                tokio::select! {
                    _ = tokio::io::copy(&mut c_read, &mut u_write) => {},
                    _ = tokio::io::copy(&mut u_read, &mut c_write) => {},
                }
            }
        } else {
            // 普通 HTTP 请求转发
            let parts: Vec<&str> = first_line.split_whitespace().collect();
            if parts.len() >= 2 {
                let mut target_host = "";
                for line in lines {
                    if line.to_lowercase().starts_with("host:") {
                        target_host = line[5..].trim();
                        break;
                    }
                }

                if !target_host.is_empty() {
                    let addr = if target_host.contains(':') {
                        target_host.to_string()
                    } else {
                        format!("{}:80", target_host)
                    };

                    if let Ok(mut server_stream) = TcpStream::connect(&addr).await {
                        server_stream.write_all(&buffer[..n]).await?;
                        let (mut c_read, mut c_write) = client_stream.into_split();
                        let (mut u_read, mut u_write) = server_stream.into_split();
                        tokio::select! {
                            _ = tokio::io::copy(&mut c_read, &mut u_write) => {},
                            _ = tokio::io::copy(&mut u_read, &mut c_write) => {},
                        }
                    }
                }
            }
        }

        Ok(())
    }
}
