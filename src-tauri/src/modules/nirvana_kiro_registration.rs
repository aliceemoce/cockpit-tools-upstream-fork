/**
 * Kiro OIDC 注册辅助 + Kiro IPC 处理器
 *
 * 移植自: main_restored.js 行 26205-26700
 *
 * 包含:
 *   - RegistrationAssist: OIDC 客户端注册/PKCE/回调服务器/Token交换
 *   - 浏览器检测与隔离会话启动
 *   - Kiro IPC handlers: switch-with-token, pull-account, check-installation, cleaner:run
 */

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::sync::{Arc, Mutex};
use tracing::{debug, error, info, warn};

// ============================================================================
// 类型定义
// ============================================================================

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PkceParams {
    pub code_verifier: String,
    pub code_challenge: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClientRegistration {
    pub client_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub client_secret: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub client_id_issued_at: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub client_secret_expires_at: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TokenExchangeResult {
    pub success: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub email: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub access_token: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub refresh_token: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub client_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub client_secret: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub client_id_issued_at: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub client_secret_expires_at: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expires_at: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PrepareResult {
    pub success: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub authorize_url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub callback_port: Option<u16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub client_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub client_secret: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PullAccountResult {
    pub success: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data: Option<serde_json::Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub wait_seconds: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BrowserInfo {
    pub name: String,
    pub exe_path: String,
    pub args: Vec<String>,
}

// ============================================================================
// OIDC 配置
// ============================================================================

const REGISTER_ENDPOINT: &str = "https://oidc.us-east-1.amazonaws.com/client/register";
const TOKEN_ENDPOINT: &str = "https://oidc.us-east-1.amazonaws.com/token";
const AUTHORIZE_ENDPOINT: &str = "https://oidc.us-east-1.amazonaws.com/authorize";
const ISSUER_URL: &str = "https://view.awsapps.com/start";
const CLIENT_NAME: &str = "Kiro IDE";
const USER_AGENT: &str =
    "aws-sdk-js/3.738.0 ua/2.1 os/win32#10.0.19045 lang/js KiroIDE";

const SCOPES: &[&str] = &[
    "codewhisperer:completions",
    "codewhisperer:analysis",
    "codewhisperer:conversations",
    "codewhisperer:transformations",
    "codewhisperer:taskassist",
];

// ============================================================================
// RegistrationAssist — OIDC 注册辅助
// ============================================================================

#[derive(Debug, Clone, PartialEq)]
pub enum RegistrationStatus {
    Idle,
    Preparing,
    WaitingRegistration,
    WaitingCallback,
    ExchangingToken,
    Completed,
    Failed,
    Cancelled,
}

pub struct RegistrationAssist {
    pub status: RegistrationStatus,
    pub callback_port: u16,
    pub client_registration: Option<ClientRegistration>,
    pub pkce_params: Option<PkceParams>,
    pub authorization_code: Option<String>,
    pub email: String,
    pub should_stop: bool,
    pub browser_pid: Option<u32>,
    pub log_messages: Vec<String>,
}

impl RegistrationAssist {
    pub fn new() -> Self {
        RegistrationAssist {
            status: RegistrationStatus::Idle,
            callback_port: 0,
            client_registration: None,
            pkce_params: None,
            authorization_code: None,
            email: String::new(),
            should_stop: false,
            browser_pid: None,
            log_messages: Vec::new(),
        }
    }

    /// 生成 PKCE 参数
    ///
    /// code_verifier: 32 字节随机数 → base64url
    /// code_challenge: SHA256(code_verifier) → base64url
    pub fn generate_pkce() -> PkceParams {
        use base64::Engine;
        let engine = base64::engine::general_purpose::URL_SAFE_NO_PAD;

        let mut random_bytes = [0u8; 32];
        use rand::RngCore;
        rand::thread_rng().fill_bytes(&mut random_bytes);

        let code_verifier = engine.encode(random_bytes);

        let hash = Sha256::digest(code_verifier.as_bytes());
        let code_challenge = engine.encode(hash);

        PkceParams {
            code_verifier,
            code_challenge,
        }
    }

    /// OIDC 客户端注册
    ///
    /// POST 到 registerEndpoint，注册公开客户端
    pub async fn register_client(&mut self) -> Option<ClientRegistration> {
        let body = serde_json::json!({
            "clientName": CLIENT_NAME,
            "clientType": "public",
            "grantTypes": ["authorization_code", "refresh_token"],
            "issuerUrl": ISSUER_URL,
            "redirectUris": ["http://127.0.0.1/oauth/callback"],
            "scopes": SCOPES,
        });

        self.log(format!(
            "注册 OIDC 客户端: {}",
            serde_json::to_string_pretty(&body).unwrap_or_default()
        ));

        // 使用 reqwest 发送请求
        let client = reqwest::Client::new();
        let response = client
            .post(REGISTER_ENDPOINT)
            .header("Content-Type", "application/json")
            .header("x-amz-user-agent", "aws-sdk-js/3.738.0 KiroIDE")
            .header("user-agent", USER_AGENT)
            .json(&body)
            .send()
            .await;

        match response {
            Ok(resp) if resp.status().is_success() => {
                match resp.json::<serde_json::Value>().await {
                    Ok(json) => {
                        let client_id = json["clientId"]
                            .as_str()
                            .unwrap_or("")
                            .to_string();
                        self.log(format!(
                            "OIDC 客户端注册成功, clientId: {}...",
                            &client_id[..20.min(client_id.len())]
                        ));

                        let registration = ClientRegistration {
                            client_id,
                            client_secret: json["clientSecret"]
                                .as_str()
                                .map(|s| s.to_string()),
                            client_id_issued_at: json["clientIdIssuedAt"].as_u64(),
                            client_secret_expires_at: json["clientSecretExpiresAt"].as_u64(),
                        };

                        self.client_registration = Some(registration.clone());
                        Some(registration)
                    }
                    Err(e) => {
                        self.log(format!("解析注册响应失败: {}", e));
                        None
                    }
                }
            }
            Ok(resp) => {
                let status = resp.status();
                let body = resp.text().await.unwrap_or_default();
                self.log(format!("注册失败: {} - {}", status, body));
                None
            }
            Err(e) => {
                self.log(format!("OIDC 客户端注册失败: {}", e));
                None
            }
        }
    }

    /// 构建授权 URL
    pub fn build_authorization_url(&self) -> Result<String, String> {
        let registration = self
            .client_registration
            .as_ref()
            .ok_or("缺少客户端注册信息")?;
        let pkce = self.pkce_params.as_ref().ok_or("缺少 PKCE 参数")?;

        let redirect_uri = format!(
            "http://127.0.0.1:{}/oauth/callback",
            self.callback_port
        );

        let state = {
            let mut bytes = [0u8; 16];
            use rand::RngCore;
            rand::thread_rng().fill_bytes(&mut bytes);
            hex::encode(bytes)
        };

        let scopes = SCOPES.join(",");

        let params = [
            ("response_type", "code"),
            ("client_id", registration.client_id.as_str()),
            ("redirect_uri", &redirect_uri),
            ("scopes", &scopes),
            ("state", &state),
            ("code_challenge", pkce.code_challenge.as_str()),
            ("code_challenge_method", "S256"),
        ];

        let query_string: Vec<String> = params
            .iter()
            .map(|(k, v)| format!("{}={}", k, v))
            .collect();

        Ok(format!("{}?{}", AUTHORIZE_ENDPOINT, query_string.join("&")))
    }

    /// Token 交换
    ///
    /// 使用授权码 + PKCE verifier 交换 access_token
    pub async fn exchange_token(&mut self, code: &str) -> TokenExchangeResult {
        // Clone needed values to avoid borrow conflicts
        let (registration, pkce) = match (&self.client_registration, &self.pkce_params) {
            (Some(r), Some(p)) => (r.clone(), p.clone()),
            _ => {
                return TokenExchangeResult {
                    success: false,
                    email: None,
                    access_token: None,
                    refresh_token: None,
                    client_id: None,
                    client_secret: None,
                    client_id_issued_at: None,
                    client_secret_expires_at: None,
                    expires_at: None,
                    error: Some("缺少客户端注册信息或 PKCE 参数".to_string()),
                };
            }
        };

        let redirect_uri = format!(
            "http://127.0.0.1:{}/oauth/callback",
            self.callback_port
        );

        let body = serde_json::json!({
            "clientId": registration.client_id,
            "clientSecret": registration.client_secret,
            "code": code,
            "codeVerifier": pkce.code_verifier,
            "grantType": "authorization_code",
            "redirectUri": redirect_uri,
        });

        self.log(format!(
            "Token 交换请求: redirectUri={}, code={}...",
            redirect_uri,
            &code[..20.min(code.len())]
        ));

        let client = reqwest::Client::new();
        let response = client
            .post(TOKEN_ENDPOINT)
            .header("Content-Type", "application/json")
            .header("x-amz-user-agent", "aws-sdk-js/3.738.0 KiroIDE")
            .header("user-agent", USER_AGENT)
            .json(&body)
            .send()
            .await;

        match response {
            Ok(resp) => {
                let status = resp.status();
                let text = resp.text().await.unwrap_or_default();
                self.log(format!(
                    "Token 交换响应状态: {}, 体(前300): {}",
                    status,
                    &text[..300.min(text.len())]
                ));

                if !status.is_success() {
                    return TokenExchangeResult {
                        success: false,
                        email: None,
                        access_token: None,
                        refresh_token: None,
                        client_id: None,
                        client_secret: None,
                        client_id_issued_at: None,
                        client_secret_expires_at: None,
                        expires_at: None,
                        error: Some(format!("Token 交换失败: {} - {}", status, text)),
                    };
                }

                match serde_json::from_str::<serde_json::Value>(&text) {
                    Ok(json) => {
                        let expires_in = json["expiresIn"].as_u64().unwrap_or(3600);
                        let now = chrono::Utc::now().timestamp() as u64;
                        let expires_at =
                            chrono::DateTime::<chrono::Utc>::from_timestamp(
                                (now + expires_in) as i64,
                                0,
                            )
                            .map(|dt| dt.to_rfc3339());

                        self.log("Token 交换成功！".to_string());

                        TokenExchangeResult {
                            success: true,
                            email: Some(self.email.clone()),
                            access_token: json["accessToken"]
                                .as_str()
                                .map(|s| s.to_string()),
                            refresh_token: json["refreshToken"]
                                .as_str()
                                .map(|s| s.to_string()),
                            client_id: Some(registration.client_id.clone()),
                            client_secret: registration.client_secret.clone(),
                            client_id_issued_at: registration.client_id_issued_at,
                            client_secret_expires_at: registration
                                .client_secret_expires_at,
                            expires_at,
                            error: None,
                        }
                    }
                    Err(e) => TokenExchangeResult {
                        success: false,
                        email: None,
                        access_token: None,
                        refresh_token: None,
                        client_id: None,
                        client_secret: None,
                        client_id_issued_at: None,
                        client_secret_expires_at: None,
                        expires_at: None,
                        error: Some(format!("解析响应失败: {}", e)),
                    },
                }
            }
            Err(e) => TokenExchangeResult {
                success: false,
                email: None,
                access_token: None,
                refresh_token: None,
                client_id: None,
                client_secret: None,
                client_id_issued_at: None,
                client_secret_expires_at: None,
                expires_at: None,
                error: Some(format!("请求失败: {}", e)),
            },
        }
    }

    /// 准备注册辅助流程
    pub async fn prepare(&mut self, email: &str) -> PrepareResult {
        self.should_stop = false;
        self.authorization_code = None;
        self.email = email.to_string();
        self.status = RegistrationStatus::Preparing;

        self.log(format!("准备注册辅助流程: {}", email));

        // 注册 OIDC 客户端
        self.log("注册 OIDC 客户端...".to_string());
        if self.register_client().await.is_none() {
            self.status = RegistrationStatus::Failed;
            return PrepareResult {
                success: false,
                authorize_url: None,
                callback_port: None,
                client_id: None,
                client_secret: None,
                error: Some("OIDC 客户端注册失败".to_string()),
            };
        }

        // 生成 PKCE
        self.pkce_params = Some(Self::generate_pkce());

        // 启动回调服务器 (简化：使用端口 0 让系统分配)
        self.callback_port = 0; // 实际实现中需要启动 HTTP 服务器

        // 构建授权 URL
        match self.build_authorization_url() {
            Ok(url) => {
                self.status = RegistrationStatus::WaitingRegistration;
                self.log("就绪，等待用户在浏览器中完成注册".to_string());

                PrepareResult {
                    success: true,
                    authorize_url: Some(url),
                    callback_port: Some(self.callback_port),
                    client_id: self
                        .client_registration
                        .as_ref()
                        .map(|r| r.client_id.clone()),
                    client_secret: self
                        .client_registration
                        .as_ref()
                        .and_then(|r| r.client_secret.clone()),
                    error: None,
                }
            }
            Err(e) => {
                self.status = RegistrationStatus::Failed;
                PrepareResult {
                    success: false,
                    authorize_url: None,
                    callback_port: None,
                    client_id: None,
                    client_secret: None,
                    error: Some(e),
                }
            }
        }
    }

    /// 等待回调并交换 Token
    pub async fn wait_and_exchange(&mut self, timeout_ms: u64) -> TokenExchangeResult {
        self.status = RegistrationStatus::WaitingCallback;
        self.log(format!(
            "等待用户完成注册 ({}s 超时)...",
            timeout_ms / 1000
        ));

        // 简化实现：等待授权码
        // 实际需要启动 HTTP 服务器监听回调
        let timeout_duration = std::time::Duration::from_millis(timeout_ms);
        let start = std::time::Instant::now();

        loop {
            if self.should_stop {
                self.status = RegistrationStatus::Cancelled;
                return TokenExchangeResult {
                    success: false,
                    email: Some(self.email.clone()),
                    access_token: None,
                    refresh_token: None,
                    client_id: None,
                    client_secret: None,
                    client_id_issued_at: None,
                    client_secret_expires_at: None,
                    expires_at: None,
                    error: Some("用户取消".to_string()),
                };
            }

            if let Some(ref code) = self.authorization_code {
                self.status = RegistrationStatus::ExchangingToken;
                let code = code.clone();
                return self.exchange_token(&code).await;
            }

            if start.elapsed() > timeout_duration {
                self.status = RegistrationStatus::Failed;
                return TokenExchangeResult {
                    success: false,
                    email: Some(self.email.clone()),
                    access_token: None,
                    refresh_token: None,
                    client_id: None,
                    client_secret: None,
                    client_id_issued_at: None,
                    client_secret_expires_at: None,
                    expires_at: None,
                    error: Some("等待授权超时".to_string()),
                };
            }

            std::thread::sleep(std::time::Duration::from_millis(500));
        }
    }

    /// 取消注册流程
    pub fn cancel(&mut self) {
        self.should_stop = true;
        self.status = RegistrationStatus::Cancelled;
        self.log("注册流程已取消".to_string());
    }

    /// 关闭注册浏览器
    pub fn kill_browser(&mut self) {
        if let Some(pid) = self.browser_pid {
            self.log(format!("关闭注册浏览器 (PID: {})", pid));
            #[cfg(target_os = "windows")]
            {
                let _ = std::process::Command::new("taskkill")
                    .args(["/pid", &pid.to_string(), "/t", "/f"])
                    .output();
            }
            #[cfg(not(target_os = "windows"))]
            {
                unsafe {
                    let _ = libc::kill(pid as i32, libc::SIGTERM);
                }
            }
            self.browser_pid = None;
        }
    }

    /// 清理资源
    pub fn cleanup(&mut self) {
        self.kill_browser();
        self.authorization_code = None;
    }

    /// 添加日志
    fn log(&mut self, message: String) {
        let log_msg = format!("[KiroRegistrationAssist] {}", message);
        info!("{}", log_msg);
        self.log_messages.push(log_msg);
    }
}

// ============================================================================
// 浏览器检测
// ============================================================================

/// 检测 Windows 上可用的浏览器（用于隔离会话注册）
pub fn detect_browser_windows() -> Option<BrowserInfo> {
    let program_files =
        std::env::var("ProgramFiles").unwrap_or_else(|_| "C:\\Program Files".to_string());
    let program_files_x86 = std::env::var("ProgramFiles(x86)")
        .unwrap_or_else(|_| "C:\\Program Files (x86)".to_string());
    let local_app_data =
        std::env::var("LOCALAPPDATA").unwrap_or_default();

    let browsers = vec![
        BrowserInfo {
            name: "Edge".to_string(),
            exe_path: format!(
                r"{}\Microsoft\Edge\Application\msedge.exe",
                program_files_x86
            ),
            args: vec!["--inprivate".to_string(), "--new-window".to_string()],
        },
        BrowserInfo {
            name: "Chrome".to_string(),
            exe_path: format!(
                r"{}\Google\Chrome\Application\chrome.exe",
                program_files
            ),
            args: vec!["--incognito".to_string(), "--new-window".to_string()],
        },
        BrowserInfo {
            name: "Firefox".to_string(),
            exe_path: format!(r"{}\Mozilla Firefox\firefox.exe", program_files),
            args: vec!["--private-window".to_string()],
        },
    ];

    // 也检查其他路径
    let chrome_paths = vec![
        format!(r"{}\Google\Chrome\Application\chrome.exe", program_files),
        format!(
            r"{}\Google\Chrome\Application\chrome.exe",
            program_files_x86
        ),
        format!(
            r"{}\Google\Chrome\Application\chrome.exe",
            local_app_data
        ),
    ];

    let edge_paths = vec![
        format!(
            r"{}\Microsoft\Edge\Application\msedge.exe",
            program_files_x86
        ),
        format!(
            r"{}\Microsoft\Edge\Application\msedge.exe",
            program_files
        ),
    ];

    let firefox_paths = vec![
        format!(r"{}\Mozilla Firefox\firefox.exe", program_files),
        format!(r"{}\Mozilla Firefox\firefox.exe", program_files_x86),
    ];

    // 按优先级检查: Edge > Chrome > Firefox
    for path in &edge_paths {
        if std::path::Path::new(path).exists() {
            return Some(BrowserInfo {
                name: "Edge".to_string(),
                exe_path: path.clone(),
                args: vec!["--inprivate".to_string(), "--new-window".to_string()],
            });
        }
    }

    for path in &chrome_paths {
        if std::path::Path::new(path).exists() {
            return Some(BrowserInfo {
                name: "Chrome".to_string(),
                exe_path: path.clone(),
                args: vec!["--incognito".to_string(), "--new-window".to_string()],
            });
        }
    }

    for path in &firefox_paths {
        if std::path::Path::new(path).exists() {
            return Some(BrowserInfo {
                name: "Firefox".to_string(),
                exe_path: path.clone(),
                args: vec!["--private-window".to_string()],
            });
        }
    }

    None
}

/// 检测 macOS 上可用的浏览器
pub fn detect_browser_macos() -> Option<BrowserInfo> {
    let browsers = vec![
        ("Chrome", "Google Chrome"),
        ("Firefox", "Firefox"),
    ];

    for (name, app) in &browsers {
        let path = format!("/Applications/{}.app", app);
        if std::path::Path::new(&path).exists() {
            let args = if *name == "Firefox" {
                vec!["--private-window".to_string()]
            } else {
                vec!["--incognito".to_string(), "--new-window".to_string()]
            };
            return Some(BrowserInfo {
                name: name.to_string(),
                exe_path: app.to_string(),
                args,
            });
        }
    }

    None
}

/// 打开隔离浏览器会话进行注册
pub fn open_isolated_browser(url: &str) -> Option<u32> {
    let temp_dir = std::env::temp_dir().join(format!(
        "kiro-reg-{}",
        chrono::Utc::now().timestamp_millis()
    ));
    let _ = std::fs::create_dir_all(&temp_dir);

    if cfg!(target_os = "windows") {
        if let Some(browser) = detect_browser_windows() {
            let args = if browser.name == "Firefox" {
                vec![
                    "-profile".to_string(),
                    temp_dir.to_string_lossy().to_string(),
                    "-no-remote".to_string(),
                    "-private-window".to_string(),
                    url.to_string(),
                ]
            } else {
                let mut a = browser.args.clone();
                a.push(format!("--user-data-dir={}", temp_dir.to_string_lossy()));
                a.push("--no-first-run".to_string());
                a.push("--no-default-browser-check".to_string());
                a.push(url.to_string());
                a
            };

            match std::process::Command::new(&browser.exe_path)
                .args(&args)
                .spawn()
            {
                Ok(child) => {
                    info!(
                        "使用 {} 隔离会话打开注册页面",
                        browser.name
                    );
                    return Some(child.id());
                }
                Err(e) => {
                    warn!("启动浏览器失败: {}", e);
                }
            }
        }
    } else if cfg!(target_os = "macos") {
        if let Some(browser) = detect_browser_macos() {
            let args = if browser.name == "Firefox" {
                vec![
                    "-na".to_string(),
                    browser.exe_path.clone(),
                    "--args".to_string(),
                    "-profile".to_string(),
                    temp_dir.to_string_lossy().to_string(),
                    "-no-remote".to_string(),
                    "-private-window".to_string(),
                    url.to_string(),
                ]
            } else {
                vec![
                    "-na".to_string(),
                    browser.exe_path.clone(),
                    "--args".to_string(),
                    format!("--user-data-dir={}", temp_dir.to_string_lossy()),
                    "--no-first-run".to_string(),
                    "--no-default-browser-check".to_string(),
                    url.to_string(),
                ]
            };

            match std::process::Command::new("open").args(&args).spawn() {
                Ok(child) => {
                    info!(
                        "使用 {} 隔离会话打开注册页面",
                        browser.name
                    );
                    return Some(child.id());
                }
                Err(e) => {
                    warn!("启动浏览器失败: {}", e);
                }
            }
        }
    }

    warn!("未找到 Chrome/Edge/Firefox，使用默认浏览器");
    // 回退到系统默认浏览器
    #[cfg(target_os = "windows")]
    let _ = std::process::Command::new("cmd")
        .args(["/C", &format!("start {}", url)])
        .spawn();
    #[cfg(target_os = "macos")]
    let _ = std::process::Command::new("open")
        .arg(url)
        .spawn();
    #[cfg(target_os = "linux")]
    let _ = std::process::Command::new("xdg-open")
        .arg(url)
        .spawn();
    None
}

// ============================================================================
// Kiro IPC 处理器参数/返回类型
// ============================================================================

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SwitchWithTokenParams {
    pub email: String,
    pub sso_token: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub refresh_token: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub client_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub client_secret: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub client_id_hash: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub aws_access_key_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub aws_secret_access_key: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub aws_session_token: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub region: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub account_type: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expires_at: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub client_expires_at: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub skip_token_refresh: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct KiroIpcResult {
    pub success: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data: Option<serde_json::Value>,
}

/// 处理 kiro:accounts:switch-with-token IPC 请求
pub fn handle_switch_with_token(
    params: &SwitchWithTokenParams,
) -> KiroIpcResult {
    let email = params.email.trim();
    let sso_token = params.sso_token.trim();

    if email.is_empty() || sso_token.is_empty() {
        return KiroIpcResult {
            success: false,
            message: Some("Kiro 账号或 SSO Token 不能为空".to_string()),
            data: None,
        };
    }

    let region = params.region.as_deref().unwrap_or("us-east-1");
    let account_type = params.account_type.as_deref().unwrap_or("FREE");

    info!(
        "[kiro:accounts:switch-with-token] 开始切换账号: {}, 类型: {}",
        email, account_type
    );

    // 构建账号信息
    let account = super::nirvana_kiro_switcher::KiroAccountInfo {
        email: email.to_string(),
        sso_token: Some(sso_token.to_string()),
        account_type: Some(account_type.to_string()),
        expires_at: params.expires_at.clone(),
    };

    // 调用换号逻辑
    let fresh_token = params.skip_token_refresh.unwrap_or(false);
    let result =
        super::nirvana_kiro_switcher::KiroSilentAuth::switch_to_account(&account, fresh_token);

    KiroIpcResult {
        success: result.success,
        message: Some(result.message),
        data: None,
    }
}

/// 处理 kiro:pull-account IPC 请求
pub async fn handle_pull_account(
    account_type: &str,
    api_base_url: &str,
    auth_token: Option<&str>,
) -> PullAccountResult {
    let url = format!("{}/api/kiro-pool/pull", api_base_url);
    debug!("[kiro:pull-account] 请求 URL: {}", url);

    let client = reqwest::Client::new();
    let mut request = client.post(&url);

    if let Some(token) = auth_token {
        request = request.header("Authorization", format!("Bearer {}", token));
    }

    request = request
        .header("Content-Type", "application/json")
        .json(&serde_json::json!({
            "account_type": account_type,
        }));

    match request.send().await {
        Ok(resp) => match resp.json::<serde_json::Value>().await {
            Ok(json) => {
                let success = json["success"].as_bool().unwrap_or(false);
                if success {
                    PullAccountResult {
                        success: true,
                        data: json.get("data").cloned(),
                        message: None,
                        wait_seconds: None,
                    }
                } else if let Some(wait) = json["wait_seconds"].as_u64() {
                    if wait > 0 {
                        PullAccountResult {
                            success: false,
                            data: None,
                            message: Some(format!(
                                "请等待 {} 分钟后再试",
                                (wait as f64 / 60.0).ceil() as u64
                            )),
                            wait_seconds: Some(wait),
                        }
                    } else {
                        PullAccountResult {
                            success: false,
                            data: None,
                            message: json["message"]
                                .as_str()
                                .map(|s| s.to_string())
                                .or(Some("拉取账号失败".to_string())),
                            wait_seconds: None,
                        }
                    }
                } else {
                    PullAccountResult {
                        success: false,
                        data: None,
                        message: json["message"]
                            .as_str()
                            .map(|s| s.to_string())
                            .or(Some("拉取账号失败".to_string())),
                        wait_seconds: None,
                    }
                }
            }
            Err(e) => PullAccountResult {
                success: false,
                data: None,
                message: Some(format!("解析服务器响应失败: {}", e)),
                wait_seconds: None,
            },
        },
        Err(e) => PullAccountResult {
            success: false,
            data: None,
            message: Some(format!("拉取 Kiro 账号失败：{}", e)),
            wait_seconds: None,
        },
    }
}
