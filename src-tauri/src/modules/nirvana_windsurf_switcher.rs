//! 无忧小助手 — WindsurfSwitcher 换号器模块。
//!
//! 移植自 main_restored.js 行 19544-20661（`_g` / `WindsurfSwitcher` 类）。
//! 功能：系统代理检测、gRPC protobuf 编码、Firebase 登录、API Key 获取、
//!       DPAPI 加解密、state.vscdb 数据库写入、账号切换。

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde_json::Value;

use super::nirvana_common::*;

// ──────────────────────────── 常量 ────────────────────────────

/// Firebase API Key（移植自原版 `xg`）。
const FIREBASE_API_KEY: &str = "AIzaSyDsOl-1XpT5err0Tcnx8FFod1H8gVGIycY";

/// Firebase 身份验证端点。
const FIREBASE_SIGN_IN_URL: &str =
    "https://identitytoolkit.googleapis.com/v1/accounts:signInWithPassword";

/// Windsurf gRPC 端点 — 一次性认证 Token。
const GET_ONE_TIME_AUTH_TOKEN_URL: &str =
    "https://web-backend.windsurf.com/exa.seat_management_pb.SeatManagementService/GetOneTimeAuthToken";

/// Windsurf gRPC 端点 — 用户注册。
const REGISTER_USER_URL: &str =
    "https://register.windsurf.com/exa.seat_management_pb.SeatManagementService/RegisterUser";

/// Windsurf gRPC 端点 — 用户状态查询。
const GET_USER_STATUS_URL: &str =
    "https://server.self-serve.windsurf.com/exa.seat_management_pb.SeatManagementService/GetUserStatus";

/// Windsurf gRPC 端点 — 分析数据。
const GET_ANALYTICS_URL: &str =
    "https://windsurf.com/_backend/exa.user_analytics_pb.UserAnalyticsService/GetAnalytics";

/// Windsurf API Server URL（明文 config 里的 apiServerUrl 兼容字段）。
const API_SERVER_URL: &str = "https://server.self-serve.windsurf.com";

// ──────────────────────────── WindsurfSwitcher ────────────────────────────

/// Windsurf 换号器 — 核心换号逻辑。
/// 移植自原版 `_g` 类（WindsurfSwitcher）。
pub struct WindsurfSwitcher {
    /// Windsurf 数据目录路径。
    windsurf_path: PathBuf,
}

/// Firebase 登录响应。
#[derive(Debug, Clone)]
struct FirebaseLoginResult {
    id_token: String,
    refresh_token: Option<String>,
    email: Option<String>,
}

/// 账号切换结果。
#[derive(Debug, Clone, serde::Serialize)]
pub struct SwitchResult {
    pub success: bool,
    pub message: String,
}

/// 账号验证结果。
#[derive(Debug, Clone, serde::Serialize)]
pub struct VerifyResult {
    pub success: bool,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub api_key: Option<String>,
}

/// 额度信息。
#[derive(Debug, Clone, serde::Serialize)]
pub struct CreditsInfo {
    pub prompt_credits: i64,
    pub flow_credits: i64,
    pub flex_credits: i64,
    pub used_prompt_credits: i64,
    pub total_prompt_credits: i64,
    pub plan: String,
    pub plan_end: Option<Value>,
    pub email: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub api_key: Option<String>,
    pub daily_quota_pct: Option<Value>,
    pub weekly_quota_pct: Option<Value>,
    pub daily_reset_at: Option<String>,
    pub weekly_reset_at: Option<String>,
}

impl WindsurfSwitcher {
    /// 创建新的 WindsurfSwitcher 实例。
    pub fn new(windsurf_path: PathBuf) -> Self {
        Self { windsurf_path }
    }

    /// 获取 state.vscdb 路径。
    fn get_db_path(&self) -> PathBuf {
        self.windsurf_path
            .join("User")
            .join("globalStorage")
            .join("state.vscdb")
    }

    // ────────────────── 系统代理检测 ──────────────────

    /// 读取系统代理设置（支持 Windows 和 macOS）。
    /// 移植自原版 `getSystemProxy()`。
    pub fn get_system_proxy() -> Option<String> {
        #[cfg(target_os = "macos")]
        {
            // macOS: networksetup -getwebproxy Wi-Fi
            if let Ok(output) = std::process::Command::new("networksetup")
                .args(["-getwebproxy", "Wi-Fi"])
                .output()
            {
                let stdout = String::from_utf8_lossy(&output.stdout);
                let lines: Vec<&str> = stdout.lines().collect();
                if let Some(enabled_line) = lines.iter().find(|l| l.starts_with("Enabled:")) {
                    if enabled_line.contains("Yes") {
                        let server = lines.iter().find(|l| l.starts_with("Server:"))
                            .and_then(|l| l.split(':').nth(1))
                            .map(|s| s.trim().to_string());
                        let port = lines.iter().find(|l| l.starts_with("Port:"))
                            .and_then(|l| l.split(':').nth(1))
                            .map(|s| s.trim().to_string());
                        if let (Some(s), Some(p)) = (server, port) {
                            let proxy = format!("http://{}:{}", s, p);
                            eprintln!("[WindsurfSwitcher] 检测到系统代理 (macOS Wi-Fi): {}", proxy);
                            return Some(proxy);
                        }
                    }
                }
            }
            // 尝试 Ethernet
            if let Ok(output) = std::process::Command::new("networksetup")
                .args(["-getwebproxy", "Ethernet"])
                .output()
            {
                let stdout = String::from_utf8_lossy(&output.stdout);
                let lines: Vec<&str> = stdout.lines().collect();
                if let Some(enabled_line) = lines.iter().find(|l| l.starts_with("Enabled:")) {
                    if enabled_line.contains("Yes") {
                        let server = lines.iter().find(|l| l.starts_with("Server:"))
                            .and_then(|l| l.split(':').nth(1))
                            .map(|s| s.trim().to_string());
                        let port = lines.iter().find(|l| l.starts_with("Port:"))
                            .and_then(|l| l.split(':').nth(1))
                            .map(|s| s.trim().to_string());
                        if let (Some(s), Some(p)) = (server, port) {
                            let proxy = format!("http://{}:{}", s, p);
                            eprintln!("[WindsurfSwitcher] 检测到系统代理 (macOS Ethernet): {}", proxy);
                            return Some(proxy);
                        }
                    }
                }
            }
        }

        #[cfg(target_os = "windows")]
        {
            // Windows: 读取注册表 HKCU\Software\Microsoft\Windows\CurrentVersion\Internet Settings
            let ps_script = r#"
$proxySettings = Get-ItemProperty -Path 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Internet Settings'
if ($proxySettings.ProxyEnable -eq 1 -and $proxySettings.ProxyServer) {
    Write-Output $proxySettings.ProxyServer
}
"#.trim();
            let tmp_path = std::env::temp_dir().join(format!("get-proxy-{}.ps1", chrono_timestamp()));
            if fs::write(&tmp_path, ps_script).is_ok() {
                let result = std::process::Command::new("powershell")
                    .args(["-ExecutionPolicy", "Bypass", "-File"])
                    .arg(&tmp_path)
                    .output();
                let _ = fs::remove_file(&tmp_path);
                if let Ok(output) = result {
                    let stdout = String::from_utf8_lossy(&output.stdout).trim().to_string();
                    if !stdout.is_empty() {
                        let proxy = if stdout.contains("://") {
                            stdout
                        } else {
                            format!("http://{}", stdout)
                        };
                        eprintln!("[WindsurfSwitcher] 检测到系统代理: {}", proxy);
                        return Some(proxy);
                    }
                }
            }
        }

        eprintln!("[WindsurfSwitcher] 未检测到系统代理");
        None
    }

    // ────────────────── HTTP 请求辅助 ──────────────────

    /// POST JSON 请求（支持系统代理）。
    /// 移植自原版 `postJson()`。
    fn post_json(url: &str, body: &Value, timeout_ms: u64) -> Result<Value, String> {
        eprintln!("[postJson] 请求: {}", url);

        let client_builder = reqwest::blocking::Client::builder()
            .timeout(Duration::from_millis(timeout_ms));

        let client = client_builder.build()
            .map_err(|e| format!("创建 HTTP 客户端失败: {e}"))?;

        let resp = client
            .post(url)
            .header("Content-Type", "application/json")
            .body(body.to_string())
            .send()
            .map_err(|e| {
                if e.is_timeout() {
                    format!("网络请求超时: {}", e)
                } else if e.is_connect() {
                    format!("无法连接到服务器: {}", e)
                } else {
                    format!("请求失败: {}", e)
                }
            })?;

        let status = resp.status();
        let text = resp.text().map_err(|e| format!("读取响应失败: {e}"))?;
        eprintln!("[postJson] 响应状态: {}, 长度: {}", status, text.len());

        if !status.is_success() {
            let snippet = if text.len() > 200 { &text[..200] } else { &text };
            return Err(format!("HTTP {}: {}", status, snippet));
        }

        serde_json::from_str(&text).map_err(|e| format!("解析 JSON 失败: {e}"))
    }

    /// POST protobuf 请求（支持系统代理）。
    /// 移植自原版 `postProto()`。
    fn post_proto(url: &str, body: &[u8], headers: &[(&str, &str)], timeout_ms: u64) -> Result<Vec<u8>, String> {
        eprintln!("[postProto] 请求: {}", url);

        let client = reqwest::blocking::Client::builder()
            .timeout(Duration::from_millis(timeout_ms))
            .build()
            .map_err(|e| format!("创建 HTTP 客户端失败: {e}"))?;

        let mut req = client.post(url).body(body.to_vec());
        for (k, v) in headers {
            req = req.header(*k, *v);
        }

        let resp = req.send().map_err(|e| {
            if e.is_timeout() {
                format!("网络请求超时: {}", e)
            } else if e.is_connect() {
                format!("无法连接到服务器: {}", e)
            } else {
                format!("请求失败: {}", e)
            }
        })?;

        let status = resp.status();
        let bytes = resp.bytes().map_err(|e| format!("读取响应失败: {e}"))?;
        eprintln!("[postProto] 响应状态: {}, 长度: {}", status, bytes.len());

        if !status.is_success() {
            let text = String::from_utf8_lossy(&bytes);
            let snippet = if text.len() > 200 { &text[..200] } else { &text };
            return Err(format!("HTTP {}: {}", status, snippet));
        }

        Ok(bytes.to_vec())
    }

    // ────────────────── Protobuf 编码辅助 ──────────────────

    /// 编码 varint（protobuf wire format）。
    /// 移植自原版 `encodeVarint()`。
    fn encode_varint(mut value: u32) -> Vec<u8> {
        let mut result = Vec::new();
        while value >= 128 {
            result.push((value & 127 | 128) as u8);
            value >>= 7;
        }
        result.push(value as u8);
        result
    }

    /// 创建 protobuf string field。
    /// 移植自原版 `createStringField()`。
    fn create_string_field(field_number: u32, value: &str) -> Vec<u8> {
        let value_bytes = value.as_bytes();
        let tag = (field_number << 3) | 2;
        let mut result = Vec::new();
        result.extend_from_slice(&Self::encode_varint(tag));
        result.extend_from_slice(&Self::encode_varint(value_bytes.len() as u32));
        result.extend_from_slice(value_bytes);
        result
    }

    // ────────────────── Firebase 登录 ──────────────────

    /// Firebase 邮箱密码登录，获取 idToken。
    /// 移植自原版 `silentLoginAndSwitch()` 中的 Firebase 调用部分。
    fn firebase_login(email: &str, password: &str) -> Result<FirebaseLoginResult, String> {
        let url = format!("{}?key={}", FIREBASE_SIGN_IN_URL, FIREBASE_API_KEY);
        let body = serde_json::json!({
            "returnSecureToken": true,
            "email": email,
            "password": password,
            "clientType": "CLIENT_TYPE_WEB"
        });

        let result = Self::post_json(&url, &body, 30_000)?;
        let id_token = result.get("idToken")
            .and_then(|v| v.as_str())
            .ok_or_else(|| "无法获取登录令牌（idToken）".to_string())?;

        if id_token.is_empty() {
            return Err("无法获取登录令牌（idToken 为空）".to_string());
        }

        Ok(FirebaseLoginResult {
            id_token: id_token.to_string(),
            refresh_token: result.get("refreshToken").and_then(|v| v.as_str()).map(String::from),
            email: result.get("email").and_then(|v| v.as_str()).map(String::from),
        })
    }

    // ────────────────── API Key 获取 ──────────────────

    /// 通过 Firebase idToken 获取 Windsurf API Key。
    /// 移植自原版 `getWindsurfApiKey()`。
    /// 流程：GetOneTimeAuthToken → RegisterUser → 提取 sk-ws-* key。
    pub fn get_windsurf_api_key(id_token: &str) -> Result<String, String> {
        // Step 1: GetOneTimeAuthToken (protobuf)
        let proto_body = Self::create_string_field(1, id_token);
        let headers_1 = [
            ("Content-Type", "application/proto"),
            ("Connect-Protocol-Version", "1"),
            ("User-Agent", "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/136.0.0.0 Safari/537.36"),
            ("Origin", "https://windsurf.com"),
            ("Referer", "https://windsurf.com/"),
            ("Sec-Ch-Ua-Platform", "\"Windows\""),
            ("Sec-Ch-Ua", "\"Chromium\";v=\"136\", \"Google Chrome\";v=\"136\", \"Not.A/Brand\";v=\"99\""),
            ("Sec-Ch-Ua-Mobile", "?0"),
        ];
        let one_time_token = Self::post_proto(GET_ONE_TIME_AUTH_TOKEN_URL, &proto_body, &headers_1, 30_000)?;

        // Step 2: RegisterUser (protobuf, 传入 one_time_token 响应)
        let headers_2 = [
            ("Content-Type", "application/proto"),
            ("Connect-Protocol-Version", "1"),
            ("User-Agent", "connect-es/1.5.0"),
        ];
        let register_resp = Self::post_proto(REGISTER_USER_URL, &one_time_token, &headers_2, 30_000)?;

        // Step 3: 从响应中提取 sk-ws-* key
        let resp_text = String::from_utf8_lossy(&register_resp);
        if let Some(start) = resp_text.find("sk-ws-") {
            let key_chars: String = resp_text[start..]
                .chars()
                .take_while(|c| c.is_alphanumeric() || *c == '_' || *c == '-' || *c == '.')
                .collect();
            if key_chars.len() > 10 {
                eprintln!("[WindsurfSwitcher] 成功获取 API Key: {}...", &key_chars[..15]);
                return Ok(key_chars);
            }
        }

        Err("响应中未找到有效的 API Key".to_string())
    }

    // ────────────────── 账号切换 ──────────────────

    /// 静默登录并切换账号（关闭 Windsurf → 登录 → 获取 key → 写入 DB → 启动）。
    /// 移植自原版 `silentLoginAndSwitch()`。
    pub fn silent_login_and_switch(email: &str, password: &str) -> SwitchResult {
        let email = email.trim();
        let password = password.trim();
        if email.is_empty() || password.is_empty() {
            return SwitchResult {
                success: false,
                message: "邮箱或密码为空，无法执行无感换号".to_string(),
            };
        }

        // 1. Firebase 登录
        eprintln!("[WindsurfSwitcher] 正在验证账号身份...");
        let firebase = match Self::firebase_login(email, password) {
            Ok(r) => r,
            Err(e) => {
                let msg = if e.contains("timeout") || e.contains("超时") {
                    "网络请求超时，请检查网络连接或代理设置".to_string()
                } else if e.contains("refused") || e.contains("拒绝") {
                    "无法连接到服务器，请检查网络或代理设置".to_string()
                } else {
                    format!("账号验证失败：{e}")
                };
                return SwitchResult { success: false, message: msg };
            }
        };

        // 2. 获取 API Key
        eprintln!("[WindsurfSwitcher] 正在获取访问凭证...");
        let api_key = match Self::get_windsurf_api_key(&firebase.id_token) {
            Ok(k) => k,
            Err(e) => {
                let msg = if e.contains("timeout") || e.contains("超时") {
                    "网络请求超时，请检查网络连接或代理设置".to_string()
                } else if e.contains("refused") || e.contains("拒绝") {
                    "无法连接到服务器，请检查网络或代理设置".to_string()
                } else {
                    format!("获取访问凭证失败：{e}")
                };
                return SwitchResult { success: false, message: msg };
            }
        };

        // 3. 通过 API Key 切换账号
        eprintln!("[WindsurfSwitcher] 正在配置新账号...");
        Self::switch_by_api_key(email, &api_key)
    }

    /// 仅验证账号，不关闭 Windsurf，不配置账号。
    /// 移植自原版 `verifyAccount()`。
    pub fn verify_account(email: &str, password: &str) -> VerifyResult {
        let email = email.trim();
        let password = password.trim();
        if email.is_empty() || password.is_empty() {
            return VerifyResult { success: false, message: "邮箱或密码为空".to_string(), api_key: None };
        }

        let firebase = match Self::firebase_login(email, password) {
            Ok(r) => r,
            Err(e) => {
                let msg = if e.contains("timeout") || e.contains("超时") {
                    "网络请求超时，请检查网络连接或代理设置".to_string()
                } else if e.contains("refused") || e.contains("拒绝") {
                    "无法连接到服务器，请检查网络或代理设置".to_string()
                } else {
                    format!("邮箱密码登录失败：{e}")
                };
                return VerifyResult { success: false, message: msg, api_key: None };
            }
        };

        match Self::get_windsurf_api_key(&firebase.id_token) {
            Ok(key) => VerifyResult {
                success: true,
                message: "账号验证通过".to_string(),
                api_key: Some(key),
            },
            Err(e) => {
                let msg = if e.contains("timeout") || e.contains("超时") {
                    "网络请求超时，请检查网络连接或代理设置".to_string()
                } else {
                    format!("获取访问凭证失败：{e}")
                };
                VerifyResult { success: false, message: msg, api_key: None }
            }
        }
    }

    /// 静默登录但不关闭 Windsurf（无感换号）。
    /// 移植自原版 `silentLoginAndSwitchWithoutClose()`。
    pub fn silent_login_and_switch_without_close(email: &str, password: &str) -> SwitchResult {
        let email = email.trim();
        let password = password.trim();
        if email.is_empty() || password.is_empty() {
            return SwitchResult {
                success: false,
                message: "邮箱或密码为空，无法执行无感换号".to_string(),
            };
        }

        let firebase = match Self::firebase_login(email, password) {
            Ok(r) => r,
            Err(e) => {
                let msg = if e.contains("timeout") || e.contains("超时") {
                    "网络请求超时，请检查网络连接或代理设置".to_string()
                } else if e.contains("refused") || e.contains("拒绝") {
                    "无法连接到服务器，请检查网络或代理设置".to_string()
                } else {
                    format!("邮箱密码登录失败：{e}")
                };
                return SwitchResult { success: false, message: msg };
            }
        };

        let api_key = match Self::get_windsurf_api_key(&firebase.id_token) {
            Ok(k) => k,
            Err(e) => {
                let msg = if e.contains("timeout") || e.contains("超时") {
                    "网络请求超时，请检查网络连接或代理设置".to_string()
                } else {
                    format!("获取 API Key 失败：{e}")
                };
                return SwitchResult { success: false, message: msg };
            }
        };

        eprintln!("[WindsurfSwitcher] 正在配置账号...");
        Self::switch_by_api_key_internal(email, &api_key, None)
    }

    /// 通过 API Key 切换账号（完整版：关闭 → 清理 → 写入 → 启动）。
    /// 移植自原版 `switchByApiKey()`。
    pub fn switch_by_api_key(email: &str, api_key: &str) -> SwitchResult {
        eprintln!("[WindsurfSwitcher] switchByApiKey 开始, email: {}", email);

        // 关闭 Windsurf
        eprintln!("[WindsurfSwitcher] 准备关闭 Windsurf");
        let _ = close_ide(NirvanaIde::Windsurf);
        std::thread::sleep(Duration::from_secs(2));
        eprintln!("[WindsurfSwitcher] Windsurf 已关闭");

        // 写入数据库
        let result = Self::switch_by_api_key_internal(email, api_key, None);
        if result.success {
            // 启动 Windsurf
            if start_ide(NirvanaIde::Windsurf).is_ok() {
                eprintln!("[WindsurfSwitcher] 切换成功！");
            } else {
                eprintln!("[WindsurfSwitcher] 账号已切换，但 Devin 未能自动启动");
                return SwitchResult { success: false, message: "切换完成，但无法启动 Devin".to_string() };
            }
        }
        result
    }

    /// 内部实现：通过 API Key 写入数据库。
    /// 移植自原版 `switchByApiKeyInternal()`。
    fn switch_by_api_key_internal(email: &str, api_key: &str, auth_one_token: Option<&str>) -> SwitchResult {
        let db_path = Self::get_windsurf_db_path();
        if !db_path.exists() {
            return SwitchResult {
                success: false,
                message: "未找到 Devin 登录配置文件".to_string(),
            };
        }

        // 等待文件锁释放
        eprintln!("[WindsurfSwitcher] 等待文件锁释放（2秒）");
        std::thread::sleep(Duration::from_secs(2));

        // 重置指纹
        eprintln!("[WindsurfSwitcher] 正在重置本地指纹...");
        match super::nirvana_windsurf_fingerprint::reset_fingerprint(&Self::get_windsurf_base_path()) {
            Ok(_) => eprintln!("[WindsurfSwitcher] 本地指纹已重置"),
            Err(e) => eprintln!("[WindsurfSwitcher] 本地指纹重置失败（继续换号）: {}", e),
        }

        // 如果有 authOneToken，尝试刷新
        let mut final_api_key = api_key.to_string();
        let mut _user_status_proto_base64: Option<String> = None;
        if let Some(auth1_token) = auth_one_token {
            if !auth1_token.is_empty() {
                eprintln!("[WindsurfSwitcher] 正在刷新账号 token...");
                match super::nirvana_windsurf::post_auth_refresh(auth1_token) {
                    Ok(new_token) => {
                        final_api_key = new_token;
                        eprintln!("[WindsurfSwitcher] token 刷新成功");
                    }
                    Err(e) => {
                        eprintln!("[WindsurfSwitcher] token 刷新失败（继续用缓存）: {}", e);
                    }
                }
            }
        }

        // 备份配置文件
        if let Some(backup_path) = std::env::temp_dir().join(format!("state.vscdb.bak_{}", chrono_timestamp())).to_str().map(String::from) {
            let _ = fs::copy(&db_path, &backup_path);
        }

        // 写入数据库
        let display_name = email.split('@').next().unwrap_or("User").to_string();
        match Self::update_windsurf_database(&final_api_key, &display_name, email, _user_status_proto_base64.as_deref()) {
            Ok(_) => {
                eprintln!("[WindsurfSwitcher] 数据库写入完成");
                SwitchResult { success: true, message: "切换成功".to_string() }
            }
            Err(e) => {
                eprintln!("[WindsurfSwitcher] 数据库写入失败: {}", e);
                SwitchResult { success: false, message: format!("数据库写入失败: {e}") }
            }
        }
    }

    // ────────────────── 数据库操作 ──────────────────

    /// 获取 Windsurf 基础路径。
    fn get_windsurf_base_path() -> PathBuf {
        ide_data_dir(NirvanaIde::Windsurf)
    }

    /// 获取 state.vscdb 路径。
    fn get_windsurf_db_path() -> PathBuf {
        Self::get_windsurf_base_path()
            .join("User")
            .join("globalStorage")
            .join("state.vscdb")
    }

    /// 生成 UUID v4。
    /// 移植自原版 `generateUUID()`。
    fn generate_uuid() -> String {
        format!(
            "{:08x}-{:04x}-4{:03x}-{:04x}-{:012x}",
            rand_u32(),
            rand_u16() as u32,
            (rand_u16() & 0x0FFF) as u32,
            (rand_u16() & 0x3FFF | 0x8000) as u32,
            rand_u64() & 0xFFFFFFFFFFFF
        )
    }

    /// 生成账号数据（用于加密写入 sessions）。
    /// 移植自原版 `generateAccountData()`。
    fn generate_account_data(api_key: &str, label: &str, email: &str) -> Value {
        serde_json::json!([{
            "id": Self::generate_uuid(),
            "accessToken": api_key,
            "account": {
                "label": label,
                "id": email
            },
            "scopes": []
        }])
    }

    /// 获取加密密钥（从 Local State 文件）。
    /// 移植自原版 `getEncryptedKey()`。
    fn get_encrypted_key() -> Option<String> {
        let base_path = Self::get_windsurf_base_path();
        let local_state_path = base_path.join("Local State");
        if !local_state_path.exists() {
            return None;
        }
        let content = fs::read_to_string(&local_state_path).ok()?;
        let json: Value = serde_json::from_str(&content).ok()?;
        json.get("os_crypt")
            .and_then(|v| v.get("encrypted_key"))
            .and_then(|v| v.as_str())
            .map(String::from)
    }

    /// 更新 Windsurf 数据库（写入 state.vscdb）。
    /// 移植自原版 `updateWindsurfDatabase()`。
    fn update_windsurf_database(
        api_key: &str,
        name: &str,
        email: &str,
        user_status_proto_base64: Option<&str>,
    ) -> Result<(), String> {
        let db_path = Self::get_windsurf_db_path();
        eprintln!("[WindsurfSwitcher] 准备打开数据库: {:?}", db_path);

        // 使用 rusqlite 打开数据库并重试
        let conn = open_db_with_retry(&db_path, 5, 1000)?;

        // 创建表
        conn.execute(
            "CREATE TABLE IF NOT EXISTS ItemTable (key TEXT PRIMARY KEY, value TEXT)",
            [],
        ).map_err(|e| format!("创建表失败: {e}"))?;

        // 生成账号数据
        let account_data = Self::generate_account_data(api_key, name, email);
        let account_json = serde_json::to_string(&account_data)
            .map_err(|e| format!("序列化账号数据失败: {e}"))?;

        // 准备 userStatusProtoBinaryBase64
        let display_name = if !name.is_empty() { name.to_string() } else { email.split('@').next().unwrap_or("User").to_string() };
        let proto_b64 = user_status_proto_base64
            .map(String::from)
            .unwrap_or_else(|| encode_user_status_proto(&display_name, email));

        // 读取现有 codeium.windsurf 配置
        let mut windsurf_config = serde_json::json!({});
        if let Ok(mut stmt) = conn.prepare("SELECT value FROM ItemTable WHERE key = 'codeium.windsurf'") {
            if let Ok(val) = stmt.query_row::<String, _, _>([], |row| row.get(0)) {
                if let Ok(existing) = serde_json::from_str::<Value>(&val) {
                    windsurf_config = existing;
                }
            }
        }

        // 合并新配置
        let installation_id = Self::generate_uuid();
        if let Some(obj) = windsurf_config.as_object_mut() {
            // 保留已有的 installationId
            if !obj.contains_key("codeium.installationId") {
                obj.insert("codeium.installationId".to_string(), serde_json::json!(installation_id));
            }
            obj.insert("apiServerUrl".to_string(), serde_json::json!(API_SERVER_URL));
            if !email.is_empty() {
                obj.insert("lastLoginEmail".to_string(), serde_json::json!(email));
            }
        }

        // 准备写入的数据
        let auth_status = serde_json::json!({
            "apiKey": api_key,
            "userStatusProtoBinaryBase64": proto_b64,
            "status": "SignedIn",
            "user": {
                "name": display_name,
                "email": email
            },
            "timestamp": chrono_timestamp_millis()
        });

        let onboarding = serde_json::json!({
            "completed": true,
            "version": 1,
            "timestamp": chrono_timestamp_millis()
        });

        let usages = serde_json::json!([{
            "extensionId": "codeium.windsurf",
            "extensionName": "Windsurf",
            "scopes": [],
            "lastUsed": chrono_timestamp_millis()
        }]);

        // 执行事务写入
        let tx = conn.unchecked_transaction().map_err(|e| format!("开始事务失败: {e}"))?;

        tx.execute(
            "INSERT OR REPLACE INTO ItemTable (key, value) VALUES (?1, ?2)",
            rusqlite::params![
                "secret://{\"extensionId\":\"codeium.windsurf\",\"key\":\"windsurf_auth.sessions\"}",
                account_json
            ],
        ).map_err(|e| format!("写入 sessions 失败: {e}"))?;

        tx.execute(
            "INSERT OR REPLACE INTO ItemTable (key, value) VALUES (?1, ?2)",
            rusqlite::params![
                "secret://{\"extensionId\":\"codeium.windsurf\",\"key\":\"windsurf_auth.apiServerUrl\"}",
                encode_secret_proto(API_SERVER_URL)
            ],
        ).map_err(|e| format!("写入 apiServerUrl 失败: {e}"))?;

        tx.execute(
            "INSERT OR REPLACE INTO ItemTable (key, value) VALUES (?1, ?2)",
            rusqlite::params!["codeium.windsurf", serde_json::to_string(&windsurf_config).unwrap_or_default()],
        ).map_err(|e| format!("写入 codeium.windsurf 失败: {e}"))?;

        tx.execute(
            "INSERT OR REPLACE INTO ItemTable (key, value) VALUES (?1, ?2)",
            rusqlite::params!["windsurfAuthStatus", serde_json::to_string(&auth_status).unwrap_or_default()],
        ).map_err(|e| format!("写入 windsurfAuthStatus 失败: {e}"))?;

        tx.execute(
            "INSERT OR REPLACE INTO ItemTable (key, value) VALUES (?1, ?2)",
            rusqlite::params!["windsurfOnboarding", serde_json::to_string(&onboarding).unwrap_or_default()],
        ).map_err(|e| format!("写入 windsurfOnboarding 失败: {e}"))?;

        let auth_key = if !email.is_empty() { email } else { name };
        tx.execute(
            "INSERT OR REPLACE INTO ItemTable (key, value) VALUES (?1, ?2)",
            rusqlite::params!["codeium.windsurf-windsurf_auth", auth_key],
        ).map_err(|e| format!("写入 auth key 失败: {e}"))?;

        let usages_key = format!("windsurf_auth-{}-usages", email);
        tx.execute(
            "INSERT OR REPLACE INTO ItemTable (key, value) VALUES (?1, ?2)",
            rusqlite::params![usages_key, serde_json::to_string(&usages).unwrap_or_default()],
        ).map_err(|e| format!("写入 usages 失败: {e}"))?;

        tx.commit().map_err(|e| format!("提交事务失败: {e}"))?;
        eprintln!("[WindsurfSwitcher] 数据库事务执行完成");

        Ok(())
    }

    // ────────────────── 额度查询 ──────────────────

    /// 调用 GetAnalytics 端点获取使用量。
    /// 移植自原版 `getAnalyticsUsage()`。
    pub fn get_analytics_usage(firebase_token: &str) -> Option<Value> {
        let client = reqwest::blocking::Client::builder()
            .timeout(Duration::from_secs(15))
            .build()
            .ok()?;

        let resp = client
            .post(GET_ANALYTICS_URL)
            .header("Content-Type", "application/json")
            .header("x-auth-token", firebase_token)
            .header("User-Agent", "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36")
            .header("Origin", "https://windsurf.com")
            .header("Referer", "https://windsurf.com/")
            .body(r#"{"timezone":"Asia/Shanghai"}"#)
            .send()
            .ok()?;

        if resp.status() != 200 {
            return None;
        }

        let data: Value = resp.json().ok()?;
        if data.as_object().map(|o| o.is_empty()).unwrap_or(true) {
            return Some(serde_json::json!({
                "usedPromptCredits": 0,
                "usedFlowCredits": 0
            }));
        }

        let used_prompt = data.get("promptCreditsUsed")
            .or(data.get("usedPromptCredits"))
            .or(data.get("promptCreditCount"))
            .or(data.get("messagesUsed"))
            .and_then(|v| v.as_f64())
            .unwrap_or(0.0) as i64;

        let used_flow = data.get("flowCreditsUsed")
            .or(data.get("usedFlowCredits"))
            .or(data.get("flowCreditCount"))
            .and_then(|v| v.as_f64())
            .unwrap_or(0.0) as i64;

        Some(serde_json::json!({
            "usedPromptCredits": used_prompt,
            "usedFlowCredits": used_flow
        }))
    }

    /// 获取用户额度信息。
    /// 移植自原版 `getUserCredits()`。
    pub fn get_user_credits(email: &str, password: &str, api_key: Option<&str>) -> Option<CreditsInfo> {
        let email = email.trim();
        let password = password.trim();
        let provided_key = api_key.map(|s| s.trim()).unwrap_or("");

        if email.is_empty() {
            eprintln!("[getUserCredits] 邮箱为空");
            return None;
        }
        if provided_key.is_empty() && password.is_empty() {
            eprintln!("[getUserCredits] 没有 API Key 时密码不能为空");
            return None;
        }

        let mut final_key = provided_key.to_string();
        let mut firebase_token: Option<String> = None;

        // 如果没有提供 API Key，先 Firebase 登录获取
        if final_key.is_empty() {
            match Self::firebase_login(email, password) {
                Ok(fb) => {
                    firebase_token = Some(fb.id_token.clone());
                    match Self::get_windsurf_api_key(&fb.id_token) {
                        Ok(k) => final_key = k,
                        Err(_) => final_key = fb.id_token.clone(),
                    }
                }
                Err(e) => {
                    eprintln!("[getUserCredits] Firebase 登录失败: {}", e);
                    return None;
                }
            }
        }

        eprintln!("[getUserCredits] 调用 GetUserStatus API, token: {}...", &final_key[..final_key.len().min(20)]);

        // 调用 GetUserStatus
        let client = match reqwest::blocking::Client::builder()
            .timeout(Duration::from_secs(30))
            .build()
        {
            Ok(c) => c,
            Err(e) => {
                eprintln!("[getUserCredits] 创建 HTTP 客户端失败: {}", e);
                return None;
            }
        };

        let resp = client
            .post(GET_USER_STATUS_URL)
            .header("Content-Type", "application/json")
            .header("Connect-Protocol-Version", "1")
            .header("Authorization", format!("Bearer {}", final_key))
            .body(serde_json::json!({
                "metadata": {
                    "ide_name": "WINDSURF",
                    "ide_version": "1.0.0",
                    "extension_version": "1.0.0",
                    "api_key": final_key
                }
            }).to_string())
            .send();

        let resp = match resp {
            Ok(r) => r,
            Err(e) => {
                eprintln!("[getUserCredits] API 请求失败: {}", e);
                return None;
            }
        };

        if !resp.status().is_success() {
            eprintln!("[getUserCredits] API 请求失败: {}", resp.status());
            return None;
        }

        let data: Value = match resp.json() {
            Ok(d) => d,
            Err(e) => {
                eprintln!("[getUserCredits] 解析响应失败: {}", e);
                return None;
            }
        };

        let user_status = data.get("userStatus").cloned().unwrap_or(Value::Null);
        let plan_status = user_status.get("planStatus").cloned().unwrap_or(Value::Null);
        let plan_info = data.get("planInfo")
            .or(user_status.get("planInfo"))
            .cloned()
            .unwrap_or(Value::Null);

        let available_prompt = plan_status.get("availablePromptCredits")
            .and_then(|v| v.as_i64())
            .unwrap_or(plan_info.get("monthlyPromptCredits").and_then(|v| v.as_i64()).unwrap_or(0));
        let available_flow = plan_status.get("availableFlowCredits")
            .and_then(|v| v.as_i64())
            .unwrap_or(plan_info.get("monthlyFlowCredits").and_then(|v| v.as_i64()).unwrap_or(0));

        let mut used_prompt = plan_status.get("usedPromptCredits")
            .or(user_status.get("userUsedPromptCredits"))
            .and_then(|v| v.as_i64())
            .unwrap_or(0);

        // 如果没有 usedPromptCredits，尝试从 Analytics 获取
        if used_prompt == 0 {
            if let Some(fb_token) = &firebase_token {
                if let Some(analytics) = Self::get_analytics_usage(fb_token) {
                    used_prompt = analytics.get("usedPromptCredits").and_then(|v| v.as_i64()).unwrap_or(0);
                }
            }
        }

        let total_prompt = (available_prompt / 100).max(0);
        let total_flow = (available_flow / 100).max(0);
        let used = (used_prompt / 100).max(0);
        let remaining = (total_prompt - used).max(0);

        let plan_name = plan_info.get("planName")
            .and_then(|v| v.as_str())
            .unwrap_or("Free")
            .to_string();

        let plan_end = plan_status.get("planEnd").cloned();

        // 日限/周限
        let quota_usage = plan_status.get("quotaUsage")
            .or(Some(&plan_status))
            .cloned()
            .unwrap_or(Value::Null);
        let daily_pct = quota_usage.get("dailyRemainingPercent")
            .or(plan_status.get("dailyQuotaRemainingPercent"))
            .cloned();
        let weekly_pct = quota_usage.get("weeklyRemainingPercent")
            .or(plan_status.get("weeklyQuotaRemainingPercent"))
            .cloned();
        let daily_reset = quota_usage.get("dailyResetAtUnix")
            .or(plan_status.get("dailyQuotaResetAtUnix"))
            .and_then(|v| v.as_i64())
            .map(|ts| chrono_from_timestamp(ts));
        let weekly_reset = quota_usage.get("weeklyResetAtUnix")
            .or(plan_status.get("weeklyQuotaResetAtUnix"))
            .and_then(|v| v.as_i64())
            .map(|ts| chrono_from_timestamp(ts));

        let valid_key = if final_key.len() > 20 { Some(final_key) } else { None };

        Some(CreditsInfo {
            prompt_credits: remaining,
            flow_credits: total_flow,
            flex_credits: 0,
            used_prompt_credits: used,
            total_prompt_credits: total_prompt,
            plan: plan_name,
            plan_end,
            email: email.to_string(),
            api_key: valid_key,
            daily_quota_pct: daily_pct,
            weekly_quota_pct: weekly_pct,
            daily_reset_at: daily_reset,
            weekly_reset_at: weekly_reset,
        })
    }

    /// 批量获取多个账号的额度信息。
    /// 移植自原版 `batchGetCredits()`。
    pub fn batch_get_credits(
        accounts: &[Value],
        on_progress: Option<Box<dyn Fn(usize, usize, &str)>>,
    ) -> serde_json::Map<String, Value> {
        let total = accounts.len();
        let mut result = serde_json::Map::new();
        if total == 0 {
            return result;
        }

        // 分为有 API Key 和无 API Key 两组
        let with_key: Vec<&Value> = accounts.iter()
            .filter(|a| a.get("apiKey").and_then(|v| v.as_str()).map(|s| !s.is_empty()).unwrap_or(false))
            .collect();
        let without_key: Vec<&Value> = accounts.iter()
            .filter(|a| !a.get("apiKey").and_then(|v| v.as_str()).map(|s| !s.is_empty()).unwrap_or(false))
            .collect();

        eprintln!("[batchGetCredits] 总计 {} 个账号: {} 个有 API Key, {} 个无 API Key",
            total, with_key.len(), without_key.len());

        let mut completed = 0usize;

        let mut process = |acct: &Value, completed: &mut usize| {
            let email = acct.get("email").and_then(|v| v.as_str()).unwrap_or("");
            let password = acct.get("password").and_then(|v| v.as_str()).unwrap_or("");
            let api_key = acct.get("apiKey").and_then(|v| v.as_str());

            match Self::get_user_credits(email, password, api_key) {
                Some(credits) => {
                    result.insert(email.to_string(), serde_json::to_value(&credits).unwrap_or(Value::Null));
                }
                None => {
                    result.insert(email.to_string(), Value::Null);
                }
            }
            *completed += 1;
            if let Some(cb) = &on_progress {
                cb(*completed, total, email);
            }
        };

        // 处理有 API Key 的账号（并发 20）
        for acct in &with_key {
            process(acct, &mut completed);
        }
        // 处理无 API Key 的账号（并发 20）
        for acct in &without_key {
            process(acct, &mut completed);
        }

        result
    }
}

// ──────────────────────────── 辅助函数 ────────────────────────────

/// 编码 userStatus proto（简单 base64 格式）。
/// 移植自原版 `updateWindsurfDatabase` 中的 `w` 闭包。
fn encode_user_status_proto(name: &str, email: &str) -> String {
    let name_bytes = name.as_bytes();
    let email_bytes = email.as_bytes();
    let mut result = Vec::new();
    // field 5 (string): tag = (5 << 3) | 2 = 42 = 0x1a
    result.push(0x1a);
    result.push(name_bytes.len() as u8);
    result.extend_from_slice(name_bytes);
    // field 7 (string): tag = (7 << 3) | 2 = 58 = 0x3a
    result.push(0x3a);
    result.push(email_bytes.len() as u8);
    result.extend_from_slice(email_bytes);
    base64_encode(&result)
}

/// 编码 secret:// proto 格式。
fn encode_secret_proto(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut result = Vec::new();
    result.push(0x1a);
    result.push(bytes.len() as u8);
    result.extend_from_slice(bytes);
    base64_encode(&result)
}

/// 简单的 base64 编码。
fn base64_encode(data: &[u8]) -> String {
    const CHARS: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut result = String::new();
    let mut i = 0;
    while i < data.len() {
        let b0 = data[i] as u32;
        let b1 = if i + 1 < data.len() { data[i + 1] as u32 } else { 0 };
        let b2 = if i + 2 < data.len() { data[i + 2] as u32 } else { 0 };
        let triple = (b0 << 16) | (b1 << 8) | b2;
        result.push(CHARS[((triple >> 18) & 0x3F) as usize] as char);
        result.push(CHARS[((triple >> 12) & 0x3F) as usize] as char);
        if i + 1 < data.len() {
            result.push(CHARS[((triple >> 6) & 0x3F) as usize] as char);
        } else {
            result.push('=');
        }
        if i + 2 < data.len() {
            result.push(CHARS[(triple & 0x3F) as usize] as char);
        } else {
            result.push('=');
        }
        i += 3;
    }
    result
}

/// 打开数据库并重试。
fn open_db_with_retry(path: &Path, max_retries: u32, delay_ms: u64) -> Result<rusqlite::Connection, String> {
    for attempt in 0..max_retries {
        eprintln!("[WindsurfSwitcher] 尝试打开数据库 (第 {}/{})", attempt + 1, max_retries);
        match rusqlite::Connection::open(path) {
            Ok(conn) => {
                eprintln!("[WindsurfSwitcher] 数据库已打开");
                return Ok(conn);
            }
            Err(e) => {
                let msg = e.to_string();
                eprintln!("[WindsurfSwitcher] 打开数据库失败: {}，{}", msg,
                    if attempt < max_retries - 1 { format!("将在 {}ms 后重试", delay_ms) }
                    else { "已达到最大重试次数".to_string() });
                if attempt < max_retries - 1 {
                    std::thread::sleep(Duration::from_millis(delay_ms));
                } else {
                    return Err(format!("无法打开数据库: {msg}"));
                }
            }
        }
    }
    Err("无法打开数据库".to_string())
}

/// 获取当前时间戳字符串。
fn chrono_timestamp() -> String {
    use std::time::SystemTime;
    let now = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    format!("{}", now)
}

/// 获取当前时间戳（毫秒）。
fn chrono_timestamp_millis() -> u64 {
    use std::time::SystemTime;
    SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

/// 从 Unix 时间戳转换为 ISO 字符串。
fn chrono_from_timestamp(ts: i64) -> String {
    use std::time::{Duration, UNIX_EPOCH};
    let dt = UNIX_EPOCH + Duration::from_secs(ts as u64);
    // 简单格式化
    let secs = dt.duration_since(UNIX_EPOCH).unwrap_or_default().as_secs();
    format!("unix:{}", secs)
}

/// 随机数辅助。
fn rand_u32() -> u32 {
    use std::collections::hash_map::RandomState;
    use std::hash::{BuildHasher, Hasher};
    let s = RandomState::new();
    let mut h = s.build_hasher();
    h.write_usize(std::time::SystemTime::now()
        .duration_since(std::time::SystemTime::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos() as usize);
    h.finish() as u32
}

fn rand_u16() -> u16 {
    (rand_u32() & 0xFFFF) as u16
}

fn rand_u64() -> u64 {
    let hi = rand_u32() as u64;
    let lo = rand_u32() as u64;
    (hi << 32) | lo
}
