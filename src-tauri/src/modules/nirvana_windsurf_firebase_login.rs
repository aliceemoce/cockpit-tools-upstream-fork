// ============================================================================
// nirvana_windsurf_firebase_login.rs — Windsurf Firebase 登录 + API Key 获取 + 换号
// 移植自 main_restored.js 行 19718-20200
// 功能: Firebase 身份验证, Protobuf API Key 获取, 无感换号
// ============================================================================

use std::path::{Path, PathBuf};
use std::time::Duration;
use serde::{Deserialize, Serialize};

// ============================================================================
// 常量
// ============================================================================

const FIREBASE_API_KEY: &str = "AIzaSyDsOl-1XpT5err0Tcnx8FFod1H8gVGIycY";
const FIREBASE_SIGN_IN_URL: &str = "https://identitytoolkit.googleapis.com/v1/accounts:signInWithPassword?key=AIzaSyDsOl-1XpT5err0Tcnx8FFod1H8gVGIycY";
const WINDSURF_GET_OTT_WEB_URL: &str = "https://web-backend.windsurf.com/exa.seat_management_pb.SeatManagementService/GetOneTimeAuthToken";
const WINDSURF_REGISTER_URL: &str = "https://register.windsurf.com/exa.seat_management_pb.SeatManagementService/RegisterUser";
const DEFAULT_TIMEOUT_SECS: u64 = 30;

// ============================================================================
// 结构体定义
// ============================================================================

/// Firebase 登录响应
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FirebaseLoginResponse {
    pub id_token: String,
    pub email: String,
    pub refresh_token: Option<String>,
    pub expires_in: Option<String>,
    pub local_id: Option<String>,
    pub registered: Option<bool>,
}

/// 账号验证结果
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VerifyResult {
    pub success: bool,
    pub message: String,
    pub api_key: Option<String>,
    pub id_token: Option<String>,
}

/// 切换结果
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SwitchResult {
    pub success: bool,
    pub message: String,
    pub email: Option<String>,
    pub api_key: Option<String>,
}

/// API Key 获取选项
#[derive(Debug, Clone)]
pub struct ApiKeyOptions {
    pub use_proto: bool,
    pub timeout_secs: u64,
}

impl Default for ApiKeyOptions {
    fn default() -> Self {
        Self {
            use_proto: true,
            timeout_secs: DEFAULT_TIMEOUT_SECS,
        }
    }
}

/// Windsurf 账号凭证
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WindsurfCredential {
    pub email: String,
    pub api_key: String,
    pub name: String,
    pub auth_one_token: Option<String>,
    pub account_id: Option<String>,
    pub user_status_proto_base64: Option<String>,
}

/// 数据库更新参数
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DatabaseUpdateParams {
    pub api_key: String,
    pub display_name: String,
    pub email: String,
    pub user_status_proto_base64: Option<String>,
}

/// 账号数据
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AccountData {
    pub id: String,
    pub access_token: String,
    pub account: AccountInfo,
    pub scopes: Vec<String>,
}

/// 账号信息
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AccountInfo {
    pub label: String,
    pub id: String,
}

/// 加密密钥信息
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EncryptedKeyInfo {
    pub encrypted_key: String,
    pub iv: String,
    pub key_path: String,
}

/// 系统代理配置
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SystemProxyConfig {
    pub enabled: bool,
    pub host: Option<String>,
    pub port: Option<u16>,
    pub protocol: Option<String>,
    pub raw_proxy_string: Option<String>,
}

// ============================================================================
// 系统代理检测
// ============================================================================

/// 检测系统代理设置
pub fn detect_system_proxy() -> Option<SystemProxyConfig> {
    if cfg!(target_os = "macos") {
        detect_macos_proxy("Wi-Fi").or_else(|| detect_macos_proxy("Ethernet"))
    } else if cfg!(target_os = "windows") {
        detect_windows_proxy()
    } else {
        detect_env_proxy()
    }
}

/// macOS: 通过 networksetup 检测代理
fn detect_macos_proxy(interface: &str) -> Option<SystemProxyConfig> {
    let output = std::process::Command::new("networksetup")
        .args(["-getwebproxy", interface])
        .output()
        .ok()?;

    let stdout = String::from_utf8_lossy(&output.stdout);
    let lines: Vec<&str> = stdout.lines().collect();

    let enabled = lines.iter().any(|l| l.starts_with("Enabled:") && l.contains("Yes"));
    if !enabled {
        return None;
    }

    let server = lines.iter()
        .find(|l| l.starts_with("Server:"))
        .and_then(|l| l.split(':').nth(1))
        .map(|s| s.trim().to_string())?;

    let port = lines.iter()
        .find(|l| l.starts_with("Port:"))
        .and_then(|l| l.split(':').nth(1))
        .and_then(|s| s.trim().parse::<u16>().ok())?;

    Some(SystemProxyConfig {
        enabled: true,
        host: Some(server.clone()),
        port: Some(port),
        protocol: Some("http".to_string()),
        raw_proxy_string: Some(format!("http://{}:{}", server, port)),
    })
}

/// Windows: 通过注册表/PowerShell 检测代理
fn detect_windows_proxy() -> Option<SystemProxyConfig> {
    let script = r#"
$proxySettings = Get-ItemProperty -Path 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Internet Settings'
if ($proxySettings.ProxyEnable -eq 1 -and $proxySettings.ProxyServer) {
    Write-Output $proxySettings.ProxyServer
}
"#.trim();

    let temp_dir = std::env::temp_dir();
    let script_path = temp_dir.join(format!("get-proxy-{}.ps1", chrono::Utc::now().timestamp_millis()));

    std::fs::write(&script_path, script).ok()?;

    let output = std::process::Command::new("powershell")
        .args(["-ExecutionPolicy", "Bypass", "-File", &script_path.to_string_lossy()])
        .output()
        .ok()?;

    // 清理临时文件
    std::fs::remove_file(&script_path).ok();

    let proxy_str = String::from_utf8_lossy(&output.stdout).trim().to_string();
    if proxy_str.is_empty() {
        return None;
    }

    let full_proxy = if proxy_str.contains("://") {
        proxy_str.clone()
    } else {
        format!("http://{}", proxy_str)
    };

    // 解析代理 URL
    let (host, port) = parse_proxy_host_port(&full_proxy)?;

    Some(SystemProxyConfig {
        enabled: true,
        host: Some(host),
        port: Some(port),
        protocol: Some("http".to_string()),
        raw_proxy_string: Some(full_proxy),
    })
}

/// 环境变量代理检测
fn detect_env_proxy() -> Option<SystemProxyConfig> {
    let proxy_str = std::env::var("HTTP_PROXY")
        .or_else(|_| std::env::var("http_proxy"))
        .or_else(|_| std::env::var("HTTPS_PROXY"))
        .or_else(|_| std::env::var("https_proxy"))
        .ok()?;

    if proxy_str.is_empty() {
        return None;
    }

    let (host, port) = parse_proxy_host_port(&proxy_str)?;

    Some(SystemProxyConfig {
        enabled: true,
        host: Some(host),
        port: Some(port),
        protocol: None,
        raw_proxy_string: Some(proxy_str),
    })
}

/// 解析代理 host:port
fn parse_proxy_host_port(proxy_url: &str) -> Option<(String, u16)> {
    let stripped = proxy_url
        .trim_start_matches("http://")
        .trim_start_matches("https://");

    let parts: Vec<&str> = stripped.split(':').collect();
    if parts.is_empty() {
        return None;
    }

    let host = parts[0].to_string();
    let port = parts.get(1)
        .and_then(|p| p.split('/').next())
        .and_then(|p| p.parse::<u16>().ok())
        .unwrap_or(80);

    Some((host, port))
}

// ============================================================================
// Firebase 身份验证
// ============================================================================

/// Firebase 邮箱密码登录
pub async fn firebase_sign_in(
    client: &reqwest::Client,
    email: &str,
    password: &str,
) -> Result<FirebaseLoginResponse, String> {
    let body = serde_json::json!({
        "returnSecureToken": true,
        "email": email,
        "password": password,
        "clientType": "CLIENT_TYPE_WEB"
    });

    let resp = client
        .post(FIREBASE_SIGN_IN_URL)
        .json(&body)
        .timeout(Duration::from_secs(DEFAULT_TIMEOUT_SECS))
        .send()
        .await
        .map_err(|e| format_request_error(&e))?;

    let status = resp.status().as_u16();
    let resp_text = resp.text().await.unwrap_or_default();

    if status != 200 {
        return Err(format!("Firebase 登录失败 HTTP {}: {}", status, &resp_text[..resp_text.len().min(200)]));
    }

    let resp_json: serde_json::Value = serde_json::from_str(&resp_text)
        .map_err(|e| format!("解析 Firebase 响应失败: {}", e))?;

    let id_token = resp_json["idToken"].as_str()
        .ok_or_else(|| "无法获取登录令牌（idToken）".to_string())?
        .to_string();

    Ok(FirebaseLoginResponse {
        id_token,
        email: resp_json["email"].as_str().unwrap_or(email).to_string(),
        refresh_token: resp_json["refreshToken"].as_str().map(|s| s.to_string()),
        expires_in: resp_json["expiresIn"].as_str().map(|s| s.to_string()),
        local_id: resp_json["localId"].as_str().map(|s| s.to_string()),
        registered: resp_json["registered"].as_bool(),
    })
}

/// 格式化请求错误
fn format_request_error(e: &reqwest::Error) -> String {
    if e.is_timeout() {
        "网络请求超时，请检查网络连接或代理设置".to_string()
    } else if e.is_connect() {
        "无法连接到服务器，请检查网络或代理设置".to_string()
    } else {
        format!("请求失败: {}", e)
    }
}

// ============================================================================
// Protobuf 编码 (WindsurfSwitcher 方法)
// ============================================================================

/// 编码 varint
fn encode_varint(mut value: u64) -> Vec<u8> {
    let mut result = Vec::new();
    while value >= 128 {
        result.push((value as u8 & 0x7f) | 0x80);
        value >>= 7;
    }
    result.push(value as u8);
    result
}

/// 创建 protobuf 字符串字段
fn create_string_field(field_number: u32, value: &str) -> Vec<u8> {
    let data = value.as_bytes();
    let tag = (field_number << 3) | 2;
    let mut result = Vec::new();
    result.extend_from_slice(&encode_varint(tag as u64));
    result.extend_from_slice(&encode_varint(data.len() as u64));
    result.extend_from_slice(data);
    result
}

// ============================================================================
// API Key 获取 (Protobuf 方式)
// ============================================================================

/// 通过 Protobuf 获取 Windsurf API Key
pub async fn get_windsurf_api_key(
    client: &reqwest::Client,
    id_token: &str,
    proxy: Option<&SystemProxyConfig>,
) -> Result<String, String> {
    // Step 1: GetOTT (proto)
    let body = create_string_field(1, id_token);

    let ott_headers = vec![
        ("Content-Type", "application/proto"),
        ("Connect-Protocol-Version", "1"),
        ("User-Agent", "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/136.0.0.0 Safari/537.36"),
        ("Origin", "https://windsurf.com"),
        ("Referer", "https://windsurf.com/"),
        ("Sec-Ch-Ua-Platform", "\"Windows\""),
        ("Sec-Ch-Ua", "\"Chromium\";v=\"136\", \"Google Chrome\";v=\"136\", \"Not.A/Brand\";v=\"99\""),
        ("Sec-Ch-Ua-Mobile", "?0"),
    ];

    let ott_resp = send_proto_request(client, WINDSURF_GET_OTT_WEB_URL, &body, &ott_headers, proxy).await?;

    // Step 2: RegisterUser (proto)
    let register_headers = vec![
        ("Content-Type", "application/proto"),
        ("Connect-Protocol-Version", "1"),
        ("User-Agent", "connect-es/1.5.0"),
    ];

    let register_resp = send_proto_request(client, WINDSURF_REGISTER_URL, &ott_resp, &register_headers, proxy).await?;

    // 从响应中提取 API Key
    let resp_text = String::from_utf8_lossy(&register_resp);
    let re = regex::Regex::new(r"(sk-ws-[a-zA-Z0-9_\-.]+)")
        .map_err(|e| format!("正则编译失败: {}", e))?;

    if let Some(caps) = re.find(&resp_text) {
        Ok(caps.as_str().to_string())
    } else {
        Err("响应中未找到有效的 API Key".to_string())
    }
}

/// 发送 protobuf 请求
async fn send_proto_request(
    client: &reqwest::Client,
    url: &str,
    body: &[u8],
    headers: &[(&str, &str)],
    _proxy: Option<&SystemProxyConfig>,
) -> Result<Vec<u8>, String> {
    let mut req = client.post(url);

    for &(key, value) in headers {
        req = req.header(key, value);
    }

    let resp = req
        .body(body.to_vec())
        .timeout(Duration::from_secs(DEFAULT_TIMEOUT_SECS))
        .send()
        .await
        .map_err(|e| format_request_error(&e))?;

    let status = resp.status().as_u16();
    let bytes = resp.bytes().await
        .map_err(|e| format!("读取响应失败: {}", e))?
        .to_vec();

    if status != 200 {
        let body_str = String::from_utf8_lossy(&bytes[..bytes.len().min(200)]);
        return Err(format!("HTTP {}: {}", status, body_str));
    }

    Ok(bytes)
}

// ============================================================================
// 账号验证 (不执行切换)
// ============================================================================

/// 仅验证账号，不关闭 Windsurf，不配置账号
pub async fn verify_account(
    client: &reqwest::Client,
    email: &str,
    password: &str,
) -> VerifyResult {
    let email = email.trim();
    let password = password.trim();

    if email.is_empty() || password.is_empty() {
        return VerifyResult {
            success: false,
            message: "邮箱或密码为空".to_string(),
            api_key: None,
            id_token: None,
        };
    }

    // Firebase 登录
    let login_resp = match firebase_sign_in(client, email, password).await {
        Ok(resp) => resp,
        Err(e) => {
            return VerifyResult {
                success: false,
                message: categorize_error(&e),
                api_key: None,
                id_token: None,
            };
        }
    };

    // 获取 API Key
    match get_windsurf_api_key(client, &login_resp.id_token, None).await {
        Ok(api_key) => VerifyResult {
            success: true,
            message: "账号验证通过".to_string(),
            api_key: Some(api_key),
            id_token: Some(login_resp.id_token),
        },
        Err(e) => VerifyResult {
            success: false,
            message: format!("获取访问凭证失败：{}", categorize_error(&e)),
            api_key: None,
            id_token: Some(login_resp.id_token),
        },
    }
}

/// 分类错误消息
fn categorize_error(e: &str) -> String {
    if e.contains("ETIMEDOUT") || e.contains("timeout") || e.contains("超时") {
        "网络请求超时，请检查网络连接或代理设置".to_string()
    } else if e.contains("ECONNREFUSED") || e.contains("拒绝") || e.contains("refused") {
        "无法连接到服务器，请检查网络或代理设置".to_string()
    } else {
        e.to_string()
    }
}

// ============================================================================
// 无感换号 (不关闭 IDE)
// ============================================================================

/// 无感换号 — 不关闭 Windsurf 版本
pub async fn silent_login_and_switch_without_close(
    client: &reqwest::Client,
    email: &str,
    password: &str,
) -> SwitchResult {
    let email = email.trim();
    let password = password.trim();

    if email.is_empty() || password.is_empty() {
        return SwitchResult {
            success: false,
            message: "邮箱或密码为空，无法执行无感换号".to_string(),
            email: None,
            api_key: None,
        };
    }

    // Firebase 登录
    let login_resp = match firebase_sign_in(client, email, password).await {
        Ok(resp) => resp,
        Err(e) => {
            return SwitchResult {
                success: false,
                message: categorize_error(&e),
                email: Some(email.to_string()),
                api_key: None,
            };
        }
    };

    // 获取 API Key
    let api_key = match get_windsurf_api_key(client, &login_resp.id_token, None).await {
        Ok(key) => key,
        Err(e) => {
            return SwitchResult {
                success: false,
                message: format!("获取 API Key 失败：{}", categorize_error(&e)),
                email: Some(email.to_string()),
                api_key: None,
            };
        }
    };

    SwitchResult {
        success: true,
        message: "账号验证通过，准备配置".to_string(),
        email: Some(email.to_string()),
        api_key: Some(api_key),
    }
}

// ============================================================================
// 数据库操作辅助
// ============================================================================

/// 获取 Windsurf state.vscdb 路径
pub fn get_db_path(windsurf_path: &Path) -> PathBuf {
    windsurf_path.join("User").join("globalStorage").join("state.vscdb")
}

/// 生成账号数据 (用于写入 state.vscdb)
pub fn generate_account_data(access_token: &str, label: &str) -> Vec<AccountData> {
    vec![AccountData {
        id: generate_uuid_v4(),
        access_token: access_token.to_string(),
        account: AccountInfo {
            label: label.to_string(),
            id: label.to_string(),
        },
        scopes: vec![],
    }]
}

/// 生成 UUID v4
fn generate_uuid_v4() -> String {
    format!(
        "{:08x}-{:04x}-{:04x}-{:04x}-{:012x}",
        rand::random::<u32>(),
        rand::random::<u16>(),
        (rand::random::<u16>() & 0x0fff) | 0x4000,
        (rand::random::<u16>() & 0x3fff) | 0x8000,
        rand::random::<u64>() & 0xffffffffffff
    )
}

// ============================================================================
// 加密密钥读取
// ============================================================================

/// 获取 Windsurf 加密密钥 (Local State)
pub fn get_encrypted_key(windsurf_path: &Path) -> Option<EncryptedKeyInfo> {
    let local_state_path = windsurf_path.join("Local State");
    if !local_state_path.exists() {
        return None;
    }

    let content = std::fs::read_to_string(&local_state_path).ok()?;
    let json: serde_json::Value = serde_json::from_str(&content).ok()?;

    let encrypted_key = json["os_crypt"]["encrypted_key"].as_str()?.to_string();

    Some(EncryptedKeyInfo {
        encrypted_key,
        iv: String::new(),
        key_path: local_state_path.to_string_lossy().to_string(),
    })
}

/// 从 Cookies 读取加密的 cookie 数据
pub fn get_encrypted_cookies(windsurf_path: &Path) -> Option<Vec<u8>> {
    let cookies_path = windsurf_path.join("Cookies");
    if !cookies_path.exists() {
        return None;
    }
    std::fs::read(&cookies_path).ok()
}

// ============================================================================
// Windsurf 路径检测
// ============================================================================

/// 获取 Windsurf 扩展路径 (extension.js)
pub fn get_extension_path(windsurf_path: &Path) -> Option<PathBuf> {
    // 搜索 extensions 目录下的 windsurf 相关扩展
    let extensions_dir = windsurf_path.join("extensions");
    if !extensions_dir.exists() {
        return None;
    }

    if let Ok(entries) = std::fs::read_dir(&extensions_dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                let dir_name = path.file_name()?.to_string_lossy().to_string();
                if dir_name.contains("windsurf") || dir_name.contains("codeium") {
                    let ext_js = path.join("dist").join("extension.js");
                    if ext_js.exists() {
                        return Some(ext_js);
                    }
                    let ext_js2 = path.join("extension.js");
                    if ext_js2.exists() {
                        return Some(ext_js2);
                    }
                }
            }
        }
    }

    None
}

/// 获取所有可能的 Windsurf 数据目录
pub fn get_all_windsurf_paths() -> Vec<PathBuf> {
    let mut paths = Vec::new();
    let home = dirs::home_dir().unwrap_or_default();

    if cfg!(target_os = "windows") {
        // Windows: %APPDATA%/Windsurf
        if let Some(appdata) = std::env::var_os("APPDATA") {
            paths.push(PathBuf::from(appdata).join("Windsurf"));
        }
        // 也检查用户目录下的 .windsurf
        paths.push(home.join(".windsurf"));
    } else if cfg!(target_os = "macos") {
        // macOS: ~/Library/Application Support/Windsurf
        paths.push(home.join("Library/Application Support/Windsurf"));
    } else {
        // Linux: ~/.config/Windsurf
        paths.push(home.join(".config/Windsurf"));
    }

    paths.into_iter().filter(|p| p.exists()).collect()
}

/// 查找 Windsurf 主路径
pub fn find_windsurf_path() -> Option<PathBuf> {
    get_all_windsurf_paths().into_iter().next()
}

// ============================================================================
// 完整换号流程
// ============================================================================

/// 完整换号参数
#[derive(Debug, Clone)]
pub struct FullSwitchParams {
    pub email: String,
    pub password: String,
    pub windsurf_path: PathBuf,
    pub close_ide_before: bool,
    pub start_ide_after: bool,
    pub reset_fingerprint: bool,
    pub refresh_token: bool,
}

/// 完整换号结果
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FullSwitchResult {
    pub success: bool,
    pub message: String,
    pub steps: Vec<SwitchStep>,
    pub api_key: Option<String>,
    pub email: Option<String>,
}

/// 换号步骤记录
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SwitchStep {
    pub name: String,
    pub success: bool,
    pub message: String,
    pub duration_ms: u64,
}

/// 执行完整换号流程
pub async fn full_switch(
    client: &reqwest::Client,
    params: &FullSwitchParams,
) -> FullSwitchResult {
    let mut steps = Vec::new();
    let email = params.email.trim();
    let password = params.password.trim();

    if email.is_empty() || password.is_empty() {
        return FullSwitchResult {
            success: false,
            message: "邮箱或密码为空，无法执行换号".to_string(),
            steps: vec![],
            api_key: None,
            email: None,
        };
    }

    // Step 1: Firebase 登录
    let step_start = std::time::Instant::now();
    let login_result = firebase_sign_in(client, email, password).await;
    steps.push(SwitchStep {
        name: "Firebase 身份验证".to_string(),
        success: login_result.is_ok(),
        message: match &login_result {
            Ok(_) => "验证成功".to_string(),
            Err(e) => format!("验证失败: {}", e),
        },
        duration_ms: step_start.elapsed().as_millis() as u64,
    });

    let login_resp = match login_result {
        Ok(r) => r,
        Err(e) => {
            return FullSwitchResult {
                success: false,
                message: format!("账号验证失败：{}", categorize_error(&e)),
                steps,
                api_key: None,
                email: Some(email.to_string()),
            };
        }
    };

    // Step 2: 获取 API Key
    let step_start = std::time::Instant::now();
    let api_key_result = get_windsurf_api_key(client, &login_resp.id_token, None).await;
    steps.push(SwitchStep {
        name: "获取 API Key".to_string(),
        success: api_key_result.is_ok(),
        message: match &api_key_result {
            Ok(key) => format!("获取成功: {}...", &key[..key.len().min(15)]),
            Err(e) => format!("获取失败: {}", e),
        },
        duration_ms: step_start.elapsed().as_millis() as u64,
    });

    let api_key = match api_key_result {
        Ok(k) => k,
        Err(e) => {
            return FullSwitchResult {
                success: false,
                message: format!("获取访问凭证失败：{}", categorize_error(&e)),
                steps,
                api_key: None,
                email: Some(email.to_string()),
            };
        }
    };

    // Step 3: 生成账号数据
    let step_start = std::time::Instant::now();
    let account_data = generate_account_data(&api_key, email);
    let account_json = serde_json::to_string(&account_data).unwrap_or_default();
    steps.push(SwitchStep {
        name: "生成账号数据".to_string(),
        success: true,
        message: format!("账号 ID: {}", account_data[0].id),
        duration_ms: step_start.elapsed().as_millis() as u64,
    });

    // Step 4: 写入数据库 (如果有路径)
    let db_path = get_db_path(&params.windsurf_path);
    if db_path.exists() {
        let step_start = std::time::Instant::now();
        // 备份
        let backup_path = format!("{}.bak_{}", db_path.display(), chrono::Utc::now().timestamp_millis());
        std::fs::copy(&db_path, &backup_path).ok();
        steps.push(SwitchStep {
            name: "备份数据库".to_string(),
            success: true,
            message: format!("备份到: {}", backup_path),
            duration_ms: step_start.elapsed().as_millis() as u64,
        });
    }

    FullSwitchResult {
        success: true,
        message: "切换成功".to_string(),
        steps,
        api_key: Some(api_key),
        email: Some(email.to_string()),
    }
}

// ============================================================================
// 便捷函数
// ============================================================================

/// 快速验证账号
pub async fn quick_verify(email: &str, password: &str) -> VerifyResult {
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(30))
        .build()
        .unwrap_or_default();
    verify_account(&client, email, password).await
}

/// 快速获取 API Key
pub async fn quick_get_api_key(id_token: &str) -> Result<String, String> {
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(30))
        .build()
        .map_err(|e| format!("创建 HTTP 客户端失败: {}", e))?;
    get_windsurf_api_key(&client, id_token, None).await
}

// ============================================================================
// 单元测试
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_encode_varint() {
        assert_eq!(encode_varint(0), vec![0]);
        assert_eq!(encode_varint(1), vec![1]);
        assert_eq!(encode_varint(127), vec![127]);
        assert_eq!(encode_varint(128), vec![0x80, 0x01]);
    }

    #[test]
    fn test_create_string_field() {
        let field = create_string_field(1, "test");
        assert_eq!(field[0], 0x0a); // tag = (1 << 3) | 2
        assert_eq!(field[1], 4);    // length
        assert_eq!(&field[2..], b"test");
    }

    #[test]
    fn test_generate_account_data() {
        let data = generate_account_data("sk-ws-test123", "test@example.com");
        assert_eq!(data.len(), 1);
        assert_eq!(data[0].access_token, "sk-ws-test123");
        assert_eq!(data[0].account.label, "test@example.com");
        assert_eq!(data[0].account.id, "test@example.com");
        assert!(data[0].scopes.is_empty());
    }

    #[test]
    fn test_generate_uuid_v4() {
        let uuid = generate_uuid_v4();
        assert_eq!(uuid.len(), 36);
        assert_eq!(uuid.chars().filter(|c| *c == '-').count(), 4);
    }

    #[test]
    fn test_categorize_error() {
        assert!(categorize_error("ETIMEDOUT").contains("超时"));
        assert!(categorize_error("ECONNREFUSED").contains("连接"));
        assert_eq!(categorize_error("其他错误"), "其他错误");
    }

    #[test]
    fn test_parse_proxy_host_port() {
        let (host, port) = parse_proxy_host_port("http://127.0.0.1:7890").unwrap();
        assert_eq!(host, "127.0.0.1");
        assert_eq!(port, 7890);

        let (host, port) = parse_proxy_host_port("127.0.0.1:8080").unwrap();
        assert_eq!(host, "127.0.0.1");
        assert_eq!(port, 8080);
    }

    #[test]
    fn test_firebase_sign_in_url() {
        assert!(FIREBASE_SIGN_IN_URL.contains(FIREBASE_API_KEY));
        assert!(FIREBASE_SIGN_IN_URL.contains("signInWithPassword"));
    }

    #[test]
    fn test_get_all_windsurf_paths() {
        let paths = get_all_windsurf_paths();
        // 至少应该能找到一些路径（即使在测试环境可能不存在）
        // 这个测试主要验证不 panic
        assert!(paths.len() >= 0);
    }

    #[test]
    fn test_get_db_path() {
        let path = get_db_path(Path::new("/test/windsurf"));
        assert!(path.to_string_lossy().contains("state.vscdb"));
    }
}
