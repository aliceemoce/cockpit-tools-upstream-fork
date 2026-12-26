// ============================================================================
// nirvana_windsurf_token_refresher.rs — Windsurf Token 刷新器
// 移植自 main_restored.js 行 19181-19425
// 功能: Protobuf 编码/解码, Windsurf gRPC API 调用
//       PostAuth / GetOTT / RegisterUser / GetCurrentUser
// ============================================================================

use std::time::Duration;
use serde::{Deserialize, Serialize};

// ============================================================================
// API 端点常量
// ============================================================================

const WINDSURF_POST_AUTH_URL: &str = "https://windsurf.com/_backend/exa.seat_management_pb.SeatManagementService/WindsurfPostAuth";
const GET_CURRENT_USER_URL: &str = "https://windsurf.com/_backend/exa.seat_management_pb.SeatManagementService/GetCurrentUser";
const GET_ONE_TIME_AUTH_URL: &str = "https://windsurf.com/_backend/exa.seat_management_pb.SeatManagementService/GetOneTimeAuthToken";
const REGISTER_USER_URL: &str = "https://register.windsurf.com/exa.seat_management_pb.SeatManagementService/RegisterUser";

const USER_AGENT_BASE: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";
const CONNECT_USER_AGENT_PREFIX: &str = "connect-go/1.18.1";
const DEFAULT_TIMEOUT_SECS: u64 = 20;

// ============================================================================
// 结构体定义
// ============================================================================

/// WindsurfPostAuth 响应
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PostAuthResult {
    pub session_token: String,
    pub auth1_token: String,
    pub account_id: String,
    pub org_id: String,
}

/// 完整刷新结果
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RefreshResult {
    pub ide_token: String,
    pub session_token: String,
    pub auth1_token: String,
    pub account_id: String,
    pub org_id: String,
    pub user_status_proto_base64: Option<String>,
}

/// 刷新选项
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RefreshOptions {
    pub use_register_user: bool,
    pub fetch_user_proto: bool,
}

impl Default for RefreshOptions {
    fn default() -> Self {
        Self {
            use_register_user: true,
            fetch_user_proto: true,
        }
    }
}

/// HTTP 响应
#[derive(Debug)]
struct HttpResponse {
    status: u16,
    body: Vec<u8>,
    headers: std::collections::HashMap<String, String>,
}

/// 刷新错误
#[derive(Debug, Clone)]
pub enum RefreshError {
    HttpError(String),
    ParseError(String),
    TimeoutError(String),
    InvalidToken(String),
    NetworkError(String),
}

impl std::fmt::Display for RefreshError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            RefreshError::HttpError(msg) => write!(f, "HTTP 错误: {}", msg),
            RefreshError::ParseError(msg) => write!(f, "解析错误: {}", msg),
            RefreshError::TimeoutError(msg) => write!(f, "超时: {}", msg),
            RefreshError::InvalidToken(msg) => write!(f, "无效 Token: {}", msg),
            RefreshError::NetworkError(msg) => write!(f, "网络错误: {}", msg),
        }
    }
}

impl std::error::Error for RefreshError {}

// ============================================================================
// Protobuf 编码
// ============================================================================

/// 编码 varint (Protocol Buffers 变长整数)
fn encode_varint(mut value: u64) -> Vec<u8> {
    let mut result = Vec::new();
    while value > 127 {
        result.push((value as u8 & 0x7f) | 0x80);
        value >>= 7;
    }
    result.push(value as u8 & 0x7f);
    result
}

/// 编码 protobuf length-delimited 字段
fn encode_field(field_number: u32, value: &str) -> Vec<u8> {
    let tag = (field_number << 3) | 2; // wire type 2 = length-delimited
    let data = value.as_bytes();
    let mut result = Vec::new();
    result.push(tag as u8);
    result.extend_from_slice(&encode_varint(data.len() as u64));
    result.extend_from_slice(data);
    result
}

/// 编码 protobuf varint 字段
fn encode_varint_field(field_number: u32, value: u64) -> Vec<u8> {
    let tag = (field_number << 3) | 0; // wire type 0 = varint
    let mut result = Vec::new();
    result.push(tag as u8);
    result.extend_from_slice(&encode_varint(value));
    result
}

// ============================================================================
// Protobuf 解码
// ============================================================================

/// 解码 protobuf length-delimited 字段
fn decode_fields(data: &[u8]) -> std::collections::HashMap<u32, Vec<String>> {
    let mut fields: std::collections::HashMap<u32, Vec<String>> = std::collections::HashMap::new();
    let mut pos = 0;

    while pos < data.len() {
        if pos >= data.len() {
            break;
        }
        let byte = data[pos];
        pos += 1;

        let field_number = (byte >> 3) as u32;
        let wire_type = byte & 0x07;

        match wire_type {
            2 => {
                // Length-delimited
                let (length, bytes_read) = decode_varint_from(&data[pos..]);
                pos += bytes_read;
                let end = (pos + length as usize).min(data.len());
                if pos <= data.len() {
                    let field_data = &data[pos..end];
                    if let Ok(s) = String::from_utf8(field_data.to_vec()) {
                        fields.entry(field_number).or_default().push(s);
                    }
                }
                pos = end;
            }
            0 => {
                // Varint - skip
                while pos < data.len() && data[pos] & 0x80 != 0 {
                    pos += 1;
                }
                pos += 1; // skip the last byte
            }
            _ => break,
        }
    }

    fields
}

/// 从字节切片解码 varint，返回 (值, 读取字节数)
fn decode_varint_from(data: &[u8]) -> (u64, usize) {
    let mut result: u64 = 0;
    let mut shift = 0;
    let mut bytes_read = 0;

    for &byte in data {
        bytes_read += 1;
        result |= ((byte & 0x7f) as u64) << shift;
        if byte & 0x80 == 0 {
            break;
        }
        shift += 7;
    }

    (result, bytes_read)
}

// ============================================================================
// HTTP 请求工具
// ============================================================================

/// 发送 protobuf POST 请求
async fn send_proto_request(
    client: &reqwest::Client,
    url: &str,
    headers: &[(&str, &str)],
    body: Vec<u8>,
) -> Result<HttpResponse, RefreshError> {
    let mut req = client
        .post(url)
        .header("content-type", "application/proto")
        .header("connect-protocol-version", "1")
        .header("accept", "*/*")
        .header("accept-encoding", "identity")
        .header("user-agent", USER_AGENT_BASE);

    for &(key, value) in headers {
        req = req.header(key, value);
    }

    let resp = req
        .body(body)
        .timeout(Duration::from_secs(DEFAULT_TIMEOUT_SECS))
        .send()
        .await
        .map_err(|e| RefreshError::NetworkError(e.to_string()))?;

    let status = resp.status().as_u16();
    let mut resp_headers = std::collections::HashMap::new();
    for (key, value) in resp.headers() {
        if let Ok(v) = value.to_str() {
            resp_headers.insert(key.to_string(), v.to_string());
        }
    }

    let body_bytes = resp
        .bytes()
        .await
        .map_err(|e| RefreshError::HttpError(e.to_string()))?
        .to_vec();

    Ok(HttpResponse {
        status,
        body: body_bytes,
        headers: resp_headers,
    })
}

// ============================================================================
// WindsurfPostAuth
// ============================================================================

/// 调用 WindsurfPostAuth 接口
/// 输入: auth1_token
/// 输出: session_token, auth1_token, account_id, org_id
pub async fn windsurf_post_auth(
    client: &reqwest::Client,
    auth1_token: &str,
) -> Result<Option<PostAuthResult>, RefreshError> {
    let body = encode_field(1, auth1_token);

    let headers = vec![
        ("origin", "https://windsurf.com"),
        ("referer", "https://windsurf.com/account/register"),
        ("x-devin-auth1-token", auth1_token),
    ];

    let resp = send_proto_request(client, WINDSURF_POST_AUTH_URL, &headers, body).await?;

    if resp.status != 200 {
        let body_str = String::from_utf8_lossy(&resp.body[..resp.body.len().min(200)]);
        eprintln!(
            "[TokenRefresher] WindsurfPostAuth HTTP {}: {}",
            resp.status, body_str
        );
        return Ok(None);
    }

    let fields = decode_fields(&resp.body);
    let session_token = fields.get(&1).and_then(|v| v.first()).cloned();
    let auth1_resp = fields.get(&3).and_then(|v| v.first()).cloned();
    let account_id = fields.get(&4).and_then(|v| v.first()).cloned();
    let org_id = fields.get(&5).and_then(|v| v.first()).cloned();

    match session_token {
        Some(token) if token.starts_with("devin-session-token$") => Ok(Some(PostAuthResult {
            session_token: token,
            auth1_token: auth1_resp.unwrap_or_else(|| auth1_token.to_string()),
            account_id: account_id.unwrap_or_default(),
            org_id: org_id.unwrap_or_default(),
        })),
        Some(_) => {
            eprintln!("[TokenRefresher] WindsurfPostAuth 响应里没找到 session token");
            Ok(None)
        }
        None => {
            eprintln!("[TokenRefresher] WindsurfPostAuth 响应解析失败");
            Ok(None)
        }
    }
}

// ============================================================================
// GetOneTimeAuthToken (GetOTT)
// ============================================================================

/// 获取一次性认证 Token
pub async fn get_one_time_auth_token(
    client: &reqwest::Client,
    session_token: &str,
    auth1_token: &str,
    account_id: &str,
    org_id: &str,
) -> Result<Option<String>, RefreshError> {
    let body = encode_field(1, session_token);

    let headers = vec![
        ("origin", "https://windsurf.com"),
        ("referer", "https://windsurf.com/editor/auth-success"),
        ("x-auth-token", session_token),
        ("x-devin-session-token", session_token),
        ("x-devin-account-id", account_id),
        ("x-devin-primary-org-id", org_id),
        ("x-devin-auth1-token", auth1_token),
    ];

    let resp = send_proto_request(client, GET_ONE_TIME_AUTH_URL, &headers, body).await?;

    if resp.status != 200 {
        eprintln!("[TokenRefresher] GetOTT HTTP {}", resp.status);
        return Ok(None);
    }

    let fields = decode_fields(&resp.body);
    let ott = fields.get(&1).and_then(|v| v.first()).cloned();

    match ott {
        Some(token) if token.starts_with("ott$") => Ok(Some(token)),
        Some(_) => {
            eprintln!("[TokenRefresher] GetOTT 返回的 token 格式不对");
            Ok(None)
        }
        None => {
            eprintln!("[TokenRefresher] GetOTT 响应解析失败");
            Ok(None)
        }
    }
}

// ============================================================================
// RegisterUser
// ============================================================================

/// 注册新用户 (获取机器绑定版 token)
pub async fn register_user(
    client: &reqwest::Client,
    ott_token: &str,
    go_version: Option<&str>,
) -> Result<Option<String>, RefreshError> {
    let body = encode_field(1, ott_token);
    // 附加 field 2 varint=1, field 4 varint=1
    let mut full_body = body;
    full_body.extend_from_slice(&encode_varint_field(2, 1));
    full_body.extend_from_slice(&encode_varint_field(4, 1));

    let version = go_version.unwrap_or("go1.26.4");
    let user_agent = format!("{} ({})", CONNECT_USER_AGENT_PREFIX, version);

    let headers = vec![
        ("origin", "https://windsurf.com"),
        ("referer", "https://windsurf.com/"),
        ("user-agent", &user_agent),
    ];

    // 需要手动构建因为 user-agent 是动态的
    let req = client
        .post(REGISTER_USER_URL)
        .header("content-type", "application/proto")
        .header("connect-protocol-version", "1")
        .header("user-agent", &user_agent)
        .body(full_body)
        .timeout(Duration::from_secs(DEFAULT_TIMEOUT_SECS));

    let resp = req
        .send()
        .await
        .map_err(|e| RefreshError::NetworkError(e.to_string()))?;

    let status = resp.status().as_u16();
    if status != 200 {
        eprintln!("[TokenRefresher] RegisterUser HTTP {}", status);
        return Ok(None);
    }

    let body_bytes = resp
        .bytes()
        .await
        .map_err(|e| RefreshError::HttpError(e.to_string()))?;

    // 从响应二进制中查找 "devin-session-token$" 标记
    let marker = b"devin-session-token$";
    if let Some(pos) = body_bytes.windows(marker.len()).position(|w| w == marker) {
        let mut end = pos;
        while end < body_bytes.len() && body_bytes[end] >= 32 && body_bytes[end] < 127 {
            end += 1;
        }
        let token = String::from_utf8_lossy(&body_bytes[pos..end]).to_string();
        if token.starts_with("devin-session-token$") {
            return Ok(Some(token));
        }
    }

    Ok(None)
}

// ============================================================================
// GetCurrentUser
// ============================================================================

/// 获取当前用户状态 (protobuf 原始数据)
pub async fn get_current_user_proto(
    client: &reqwest::Client,
    ide_token: &str,
    auth1_token: &str,
    account_id: &str,
    org_id: &str,
    go_version: Option<&str>,
) -> Result<Option<Vec<u8>>, RefreshError> {
    let body = encode_field(1, ide_token);
    let mut full_body = body;
    full_body.extend_from_slice(&encode_varint_field(2, 1));
    full_body.extend_from_slice(&encode_varint_field(4, 1));

    let version = go_version.unwrap_or("go1.18.1");
    let user_agent = format!("{} ({})", CONNECT_USER_AGENT_PREFIX, version);

    let resp = client
        .post(GET_CURRENT_USER_URL)
        .header("content-type", "application/proto")
        .header("connect-protocol-version", "1")
        .header("origin", "https://windsurf.com")
        .header("referer", "https://windsurf.com/")
        .header("user-agent", &user_agent)
        .header("x-auth-token", ide_token)
        .header("x-devin-session-token", ide_token)
        .header("x-devin-account-id", account_id)
        .header("x-devin-primary-org-id", org_id)
        .header("x-devin-auth1-token", auth1_token)
        .body(full_body)
        .timeout(Duration::from_secs(DEFAULT_TIMEOUT_SECS))
        .send()
        .await
        .map_err(|e| RefreshError::NetworkError(e.to_string()))?;

    let status = resp.status().as_u16();
    if status != 200 {
        eprintln!("[TokenRefresher] GetCurrentUser HTTP {}", status);
        return Ok(None);
    }

    let body_bytes = resp
        .bytes()
        .await
        .map_err(|e| RefreshError::HttpError(e.to_string()))?
        .to_vec();

    Ok(Some(body_bytes))
}

// ============================================================================
// 完整刷新流程
// ============================================================================

/// 从 auth1 token 完整刷新流程
/// 对应 JS 的 refreshFromAuth1() 函数
pub async fn refresh_from_auth1(
    client: &reqwest::Client,
    auth1_token: &str,
    options: Option<RefreshOptions>,
    go_version: Option<&str>,
) -> Result<Option<RefreshResult>, RefreshError> {
    let opts = options.unwrap_or_default();

    // 1. WindsurfPostAuth
    let post_auth = match windsurf_post_auth(client, auth1_token).await? {
        Some(r) => r,
        None => return Ok(None),
    };

    let mut ide_token = post_auth.session_token.clone();

    // 2. 可选: GetOTT + RegisterUser (获取机器绑定版 token)
    if opts.use_register_user {
        match get_one_time_auth_token(
            client,
            &post_auth.session_token,
            &post_auth.auth1_token,
            &post_auth.account_id,
            &post_auth.org_id,
        )
        .await?
        {
            Some(ott) => {
                match register_user(client, &ott, go_version).await? {
                    Some(registered_token) => {
                        ide_token = registered_token;
                        eprintln!("[TokenRefresher] RegisterUser 成功，IDE token 已换为机器绑定版");
                    }
                    None => {
                        eprintln!("[TokenRefresher] RegisterUser 失败，降级用 PostAuth session");
                    }
                }
            }
            None => {
                eprintln!("[TokenRefresher] GetOTT 失败，降级用 PostAuth session");
            }
        }
    }

    // 3. 可选: GetCurrentUser (获取用户状态 proto)
    let user_status_proto_base64 = if opts.fetch_user_proto {
        match get_current_user_proto(
            client,
            &ide_token,
            &post_auth.auth1_token,
            &post_auth.account_id,
            &post_auth.org_id,
            go_version,
        )
        .await?
        {
            Some(proto_bytes) => Some(base64::Engine::encode(
                &base64::engine::general_purpose::STANDARD,
                &proto_bytes,
            )),
            None => None,
        }
    } else {
        None
    };

    Ok(Some(RefreshResult {
        ide_token,
        session_token: post_auth.session_token,
        auth1_token: post_auth.auth1_token,
        account_id: post_auth.account_id,
        org_id: post_auth.org_id,
        user_status_proto_base64,
    }))
}

// ============================================================================
// Windsurf API 端点定义 (用于外部引用)
// ============================================================================

/// Windsurf API 端点
pub struct WindsurfEndpoints;

impl WindsurfEndpoints {
    pub const POST_AUTH: &'static str = WINDSURF_POST_AUTH_URL;
    pub const GET_CURRENT_USER: &'static str = GET_CURRENT_USER_URL;
    pub const GET_OTT: &'static str = GET_ONE_TIME_AUTH_URL;
    pub const REGISTER_USER: &'static str = REGISTER_USER_URL;
}

/// Windsurf Firebase 配置
pub struct WindsurfFirebaseConfig;

impl WindsurfFirebaseConfig {
    pub const API_KEY: &'static str = "AIzaSyDsOl-1XpT5err0Tcnx8FFod1H8gVGIycY";

    pub fn sign_in_url() -> String {
        format!(
            "https://identitytoolkit.googleapis.com/v1/accounts:signInWithPassword?key={}",
            Self::API_KEY
        )
    }
}

/// Windsurf Web 后端端点
pub struct WindsurfWebEndpoints;

impl WindsurfWebEndpoints {
    pub fn get_ott() -> String {
        "https://web-backend.windsurf.com/exa.seat_management_pb.SeatManagementService/GetOneTimeAuthToken".to_string()
    }

    pub fn register_user() -> String {
        "https://register.windsurf.com/exa.seat_management_pb.SeatManagementService/RegisterUser".to_string()
    }

    pub fn get_user_status() -> String {
        "https://server.self-serve.windsurf.com/exa.seat_management_pb.SeatManagementService/GetUserStatus".to_string()
    }

    pub fn get_analytics() -> String {
        "https://windsurf.com/_backend/exa.user_analytics_pb.UserAnalyticsService/GetAnalytics".to_string()
    }
}

// ============================================================================
// 便捷函数
// ============================================================================

/// 快速刷新 token (使用默认选项)
pub async fn quick_refresh(
    auth1_token: &str,
) -> Result<Option<RefreshResult>, RefreshError> {
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(30))
        .build()
        .map_err(|e| RefreshError::NetworkError(e.to_string()))?;
    
    refresh_from_auth1(&client, auth1_token, None, None).await
}

/// 仅执行 PostAuth (不注册新用户)
pub async fn quick_post_auth(
    auth1_token: &str,
) -> Result<Option<PostAuthResult>, RefreshError> {
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(30))
        .build()
        .map_err(|e| RefreshError::NetworkError(e.to_string()))?;
    
    windsurf_post_auth(&client, auth1_token).await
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
        assert_eq!(encode_varint(300), vec![0xac, 0x02]);
    }

    #[test]
    fn test_encode_field() {
        let encoded = encode_field(1, "hello");
        assert_eq!(encoded[0], 0x0a); // tag = (1 << 3) | 2 = 10
        assert_eq!(encoded[1], 5);    // length = 5
        assert_eq!(&encoded[2..], b"hello");
    }

    #[test]
    fn test_decode_fields() {
        let encoded = encode_field(1, "test_value");
        let fields = decode_fields(&encoded);
        assert_eq!(fields.get(&1).unwrap()[0], "test_value");
    }

    #[test]
    fn test_decode_fields_multiple() {
        let mut data = encode_field(1, "first");
        data.extend_from_slice(&encode_field(3, "second"));
        data.extend_from_slice(&encode_field(4, "third"));

        let fields = decode_fields(&data);
        assert_eq!(fields.get(&1).unwrap()[0], "first");
        assert_eq!(fields.get(&3).unwrap()[0], "second");
        assert_eq!(fields.get(&4).unwrap()[0], "third");
    }

    #[test]
    fn test_decode_varint_from() {
        let (val, bytes) = decode_varint_from(&[0x01]);
        assert_eq!(val, 1);
        assert_eq!(bytes, 1);

        let (val, bytes) = decode_varint_from(&[0x80, 0x01]);
        assert_eq!(val, 128);
        assert_eq!(bytes, 2);
    }

    #[test]
    fn test_encode_varint_field() {
        let encoded = encode_varint_field(2, 1);
        assert_eq!(encoded[0], 0x10); // tag = (2 << 3) | 0 = 16
        assert_eq!(encoded[1], 0x01); // value = 1
    }

    #[test]
    fn test_firebase_sign_in_url() {
        let url = WindsurfFirebaseConfig::sign_in_url();
        assert!(url.contains("AIzaSyDsOl-1XpT5err0Tcnx8FFod1H8gVGIycY"));
        assert!(url.contains("signInWithPassword"));
    }

    #[test]
    fn test_web_endpoints() {
        assert!(WindsurfWebEndpoints::get_ott().contains("GetOneTimeAuthToken"));
        assert!(WindsurfWebEndpoints::register_user().contains("RegisterUser"));
        assert!(WindsurfWebEndpoints::get_user_status().contains("GetUserStatus"));
        assert!(WindsurfWebEndpoints::get_analytics().contains("GetAnalytics"));
    }

    #[test]
    fn test_refresh_options_default() {
        let opts = RefreshOptions::default();
        assert!(opts.use_register_user);
        assert!(opts.fetch_user_proto);
    }

    #[test]
    fn test_roundtrip_encode_decode() {
        let original = "devin-session-token$abc123xyz";
        let encoded = encode_field(1, original);
        let fields = decode_fields(&encoded);
        let decoded = fields.get(&1).unwrap().first().unwrap();
        assert_eq!(decoded, original);
    }
}
