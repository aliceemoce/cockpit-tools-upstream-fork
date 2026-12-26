// ============================================================================
// nirvana_network_debug.rs — 移植自 network_debug_restored.js (292行)
// ============================================================================
//
// Cursor 网络调试捕获模块
// 通过创建隔离的 session 和 BrowserWindow，自动化完成 Cursor 登录流程，
// 同时捕获所有网络请求和 Cookie 变化。
//
// 原始文件: cursorNetworkDebug-CNn2gJl3_beautified.js (147 行)
// ============================================================================

use serde::{Deserialize, Serialize};
use std::collections::HashMap;

// ---------------------------------------------------------------------------
// 数据结构
// ---------------------------------------------------------------------------

/// 捕获的网络请求记录
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CapturedRequest {
    pub url: String,
    pub method: String,
    pub headers: HashMap<String, String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status_code: Option<u16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub response_headers: Option<HashMap<String, String>>,
}

/// 捕获的 Cookie
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CapturedCookie {
    pub name: String,
    pub value: String,
    pub domain: String,
}

/// 登录捕获结果
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CaptureResult {
    pub success: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub token: Option<String>,
    pub captured_requests: Vec<CapturedRequest>,
    pub cookies: Vec<CapturedCookie>,
}

// ---------------------------------------------------------------------------
// 登录并捕获请求 (Tauri 命令)
// ---------------------------------------------------------------------------

/// 执行 Cursor 登录并捕获所有网络请求
///
/// 完整流程:
///   1. 创建隔离的 session (避免与主 session 冲突)
///   2. 创建调试窗口 (1280x800, 可见)
///   3. 注册网络请求拦截器 (捕获请求头和响应头)
///   4. 监听 Cookie 变化 (捕获 WorkosCursorSessionToken)
///   5. 导航到 Cursor 登录页面
///   6. 自动填写邮箱/密码表单
///   7. 等待登录成功 (检测 URL 跳转到 dashboard/settings)
///   8. 调用 /api/usage-summary 验证 Token
///   9. 返回捕获结果
///
/// 注意: 此功能在 Tauri 中需要 WebView2 的 session 隔离支持。
///       实际实现需要使用 Tauri 的 webview API 而非 Electron 的 session API。
///       这里提供数据结构和接口定义，实际浏览器自动化需要配合 webdriver 或 CDP。
#[cfg_attr(feature = "tauri-runtime", tauri::command)]
pub async fn cmd_login_and_capture(
    email: String,
    password: String,
) -> CaptureResult {
    // 在 Tauri 环境中，这个功能需要通过以下方式实现:
    // 1. 使用 tauri::Window 创建隔离窗口
    // 2. 使用 reqwest 或类似库进行 HTTP 请求捕获
    // 3. 使用 CDP (Chrome DevTools Protocol) 进行表单自动填写
    //
    // 当前返回占位结果，实际需要集成 CDP 客户端
    println!("[NetworkDebug] 开始登录并捕获请求...");
    println!("[NetworkDebug] email: {}", email);

    CaptureResult {
        success: false,
        token: None,
        captured_requests: Vec::new(),
        cookies: Vec::new(),
    }
}

/// 获取 Cursor 登录页面的 URL
pub fn get_login_url() -> &'static str {
    "https://www.cursor.com/settings"
}

/// 检测登录成功的 URL 模式
pub fn is_login_success_url(url: &str) -> bool {
    (url.contains("dashboard") || url.contains("settings"))
        && !url.contains("authenticator")
        && url.contains("cursor.com")
}

/// 检测是否在认证/登录页面
pub fn is_auth_page_url(url: &str) -> bool {
    url.contains("authenticator.cursor.sh")
        || url.contains("authenticate.cursor.sh")
        || url.contains("/sign-in")
        || url.contains("/login")
}
