//! Cursor CDP 控制模块
//! 
//! 通过 Chrome DevTools Protocol 连接 Cursor 实例，精确操控 DOM 元素。
//! 用于程序化控制聊天、读取响应等自动化操作。

use reqwest::Client;
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};
use std::time::Duration;
use tokio::time::timeout;
use tokio_tungstenite::connect_async;
use tokio_tungstenite::tungstenite::Message;
use futures_util::{SinkExt, StreamExt};

const CDP_CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
const CDP_COMMAND_TIMEOUT: Duration = Duration::from_secs(10);

fn cdp_http_client() -> &'static Client {
    static CLIENT: OnceLock<Client> = OnceLock::new();
    CLIENT.get_or_init(|| {
        Client::builder()
            .no_proxy()
            .timeout(CDP_CONNECT_TIMEOUT)
            .build()
            .expect("CDP HTTP client")
    })
}

/// CDP 端口注册表：user_data_dir -> cdp_port
fn cdp_port_registry() -> &'static Mutex<HashMap<String, u16>> {
    static REGISTRY: OnceLock<Mutex<HashMap<String, u16>>> = OnceLock::new();
    REGISTRY.get_or_init(|| Mutex::new(HashMap::new()))
}

/// 注册 CDP 端口
pub fn register_cdp_port(user_data_dir: &str, port: u16) {
    if let Ok(mut registry) = cdp_port_registry().lock() {
        registry.insert(user_data_dir.to_string(), port);
        crate::modules::logger::log_info(&format!(
            "[Cursor CDP] 注册端口: dir={}, port={}",
            user_data_dir, port
        ));
    }
}

/// 获取 CDP 端口
pub fn get_cdp_port(user_data_dir: &str) -> Option<u16> {
    cdp_port_registry()
        .lock()
        .ok()
        .and_then(|registry| registry.get(user_data_dir).copied())
}

/// CDP 端口是否已有可连 target
pub async fn cdp_port_has_targets(port: u16) -> bool {
    match get_cdp_targets(port).await {
        Ok(targets) => !targets.is_empty(),
        Err(e) => {
            crate::modules::logger::log_warn(&format!(
                "[Cursor CDP] 探测 target 失败 port={}: {}",
                port, e
            ));
            false
        }
    }
}

/// CDP Target 信息（Chrome `/json` 使用 camelCase）
#[derive(Debug, Clone, Deserialize)]
pub struct CdpTarget {
    #[serde(default)]
    id: String,
    #[serde(default)]
    title: String,
    #[serde(default)]
    url: String,
    #[serde(default)]
    #[serde(rename = "type")]
    target_type: String,
    #[serde(rename = "webSocketDebuggerUrl")]
    web_socket_debugger_url: Option<String>,
}

/// 连接到 CDP 并获取所有 targets
pub async fn get_cdp_targets(port: u16) -> Result<Vec<CdpTarget>, String> {
    let url = format!("http://127.0.0.1:{}/json", port);

    let response = cdp_http_client()
        .get(&url)
        .send()
        .await
        .map_err(|e| format!("CDP 请求失败: {}", e))?;

    if !response.status().is_success() {
        return Err(format!("CDP 返回非成功状态: {}", response.status()));
    }

    let body = response
        .text()
        .await
        .map_err(|e| format!("读取 CDP 响应失败: {}", e))?;
    let targets: Vec<CdpTarget> = serde_json::from_str(&body).map_err(|e| {
        format!(
            "解析 CDP targets 失败: {}; body={}",
            e,
            body.chars().take(240).collect::<String>()
        )
    })?;

    Ok(targets
        .into_iter()
        .filter(|t| t.web_socket_debugger_url.is_some())
        .collect())
}

/// 通过 CDP 执行 JavaScript
pub async fn execute_javascript(port: u16, js_code: &str) -> Result<Value, String> {
    let targets = get_cdp_targets(port).await?;
    
    // 优先 page 型主窗（vscode-file / Cursor Agents），避免误选 webview。
    let pages: Vec<_> = targets
        .into_iter()
        .filter(|t| t.target_type == "page" || t.url.starts_with("vscode-file:"))
        .collect();
    let target = pages
        .iter()
        .find(|t| {
            let u = t.url.to_lowercase();
            let title = t.title.to_lowercase();
            u.contains("cursor")
                || u.contains("workbench")
                || title.contains("cursor")
                || title.contains("agents")
        })
        .or_else(|| pages.first())
        .cloned()
        .ok_or("未找到 Cursor 主页面 target")?;

    let ws_url = target
        .web_socket_debugger_url
        .ok_or("缺少 webSocketDebuggerUrl")?;

    // 连接 WebSocket
    let (mut ws, _) = timeout(CDP_CONNECT_TIMEOUT, connect_async(&ws_url))
        .await
        .map_err(|_| "CDP WebSocket 连接超时")?
        .map_err(|e| format!("CDP WebSocket 连接失败: {}", e))?;
    
    // 发送 Runtime.evaluate 命令
    let command = json!({
        "id": 1,
        "method": "Runtime.evaluate",
        "params": {
            "expression": js_code,
            "returnByValue": true,
            "awaitPromise": true
        }
    });
    
    let msg = Message::Text(command.to_string().into());
    timeout(CDP_COMMAND_TIMEOUT, ws.send(msg))
        .await
        .map_err(|_| "CDP 命令发送超时")?
        .map_err(|e| format!("CDP 命令发送失败: {}", e))?;
    
    // 接收响应
    while let Some(msg) = timeout(CDP_COMMAND_TIMEOUT, ws.next()).await.map_err(|_| "CDP 响应超时")? {
        match msg {
            Ok(Message::Text(text)) => {
                if let Ok(value) = serde_json::from_str::<Value>(&text) {
                    if value.get("id") == Some(&json!(1)) {
                        if let Some(result) = value.get("result") {
                            if let Some(exception) = result.get("exceptionDetails") {
                                return Err(format!("JS 执行异常: {}", exception));
                            }
                            return Ok(result.get("result").cloned().unwrap_or(Value::Null));
                        }
                    }
                }
            }
            Ok(_) => continue,
            Err(e) => return Err(format!("CDP WebSocket 错误: {}", e)),
        }
    }
    
    Err("CDP 未收到响应".to_string())
}

/// 打开 Cursor 聊天面板
pub async fn open_chat_panel(port: u16) -> Result<(), String> {
    // 尝试通过 CDP 触发聊天面板打开
    // Cursor 的聊天面板通常有一个特定的 CSS 选择器或命令
    let js_code = r#"
        (async () => {
            // 尝试找到聊天按钮并点击
            const chatButton = document.querySelector('[data-testid="chat-button"], .chat-button, [aria-label*="Chat"]');
            if (chatButton) {
                chatButton.click();
                return { success: true, method: 'button_click' };
            }
            
            // 尝试使用键盘快捷键 Ctrl+L
            const event = new KeyboardEvent('keydown', {
                key: 'l',
                code: 'KeyL',
                ctrlKey: true,
                bubbles: true
            });
            document.dispatchEvent(event);
            
            return { success: true, method: 'keyboard_shortcut' };
        })()
    "#;
    
    execute_javascript(port, js_code).await?;
    Ok(())
}

/// 发送聊天消息
pub async fn send_chat_message(port: u16, message: &str) -> Result<(), String> {
    // 转义消息中的特殊字符
    let escaped_message = message.replace('\\', "\\\\").replace('"', "\\\"").replace('\n', "\\n");
    
    let js_code = format!(
        r#"
        (async () => {{
            // 等待聊天面板打开
            await new Promise(resolve => setTimeout(resolve, 1000));
            
            // 找到聊天输入框
            const input = document.querySelector('[data-testid="chat-input"], .chat-input, textarea[placeholder*="Message"], [contenteditable="true"]');
            if (!input) {{
                return {{ success: false, error: '未找到聊天输入框' }};
            }}
            
            // 设置输入框内容
            if (input.tagName === 'TEXTAREA') {{
                input.value = "{}";
                input.dispatchEvent(new Event('input', {{ bubbles: true }}));
            }} else {{
                input.textContent = "{}";
                input.dispatchEvent(new Event('input', {{ bubbles: true }}));
            }}
            
            // 发送消息（模拟 Enter 键）
            const enterEvent = new KeyboardEvent('keydown', {{
                key: 'Enter',
                code: 'Enter',
                bubbles: true
            }});
            input.dispatchEvent(enterEvent);
            
            return {{ success: true, message: '{}' }};
        }})()
        "#,
        escaped_message, escaped_message, escaped_message
    );
    
    execute_javascript(port, &js_code).await?;
    Ok(())
}

/// 读取最新的聊天响应
pub async fn read_chat_response(port: u16) -> Result<String, String> {
    let js_code = r#"
        (async () => {
            // 等待响应生成
            await new Promise(resolve => setTimeout(resolve, 3000));
            
            // 查找最新的 AI 响应
            const messages = document.querySelectorAll('[data-testid="message"], .message, [role="assistant"], .assistant-message');
            if (messages.length === 0) {
                return { success: false, error: '未找到聊天消息' };
            }
            
            // 获取最后一条消息
            const lastMessage = messages[messages.length - 1];
            const text = lastMessage.textContent || lastMessage.innerText;
            
            return { success: true, response: text.trim() };
        })()
    "#;
    
    let result = execute_javascript(port, js_code).await?;
    
    if let Some(obj) = result.as_object() {
        if obj.get("success") == Some(&json!(true)) {
            if let Some(response) = obj.get("response") {
                return Ok(response.as_str().unwrap_or("").to_string());
            }
        }
        if let Some(error) = obj.get("error") {
            return Err(format!("读取响应失败: {}", error.as_str().unwrap_or("未知错误")));
        }
    }
    
    Err("无法解析聊天响应".to_string())
}

/// 截图当前页面
pub async fn take_screenshot(port: u16) -> Result<Vec<u8>, String> {
    let targets = get_cdp_targets(port).await?;
    
    let target = targets
        .into_iter()
        .find(|t| t.url.contains("cursor") || t.title.contains("Cursor"))
        .ok_or("未找到 Cursor 主页面 target")?;

    let ws_url = target
        .web_socket_debugger_url
        .ok_or("缺少 webSocketDebuggerUrl")?;

    let (mut ws, _) = timeout(CDP_CONNECT_TIMEOUT, connect_async(&ws_url))
        .await
        .map_err(|_| "CDP WebSocket 连接超时")?
        .map_err(|e| format!("CDP WebSocket 连接失败: {}", e))?;
    
    // 发送 Page.captureScreenshot 命令
    let command = json!({
        "id": 1,
        "method": "Page.captureScreenshot",
        "params": {
            "format": "png"
        }
    });
    
    let msg = Message::Text(command.to_string().into());
    timeout(CDP_COMMAND_TIMEOUT, ws.send(msg))
        .await
        .map_err(|_| "CDP 截图命令发送超时")?
        .map_err(|e| format!("CDP 截图命令发送失败: {}", e))?;
    
    // 接收响应
    while let Some(msg) = timeout(CDP_COMMAND_TIMEOUT, ws.next()).await.map_err(|_| "CDP 截图响应超时")? {
        match msg {
            Ok(Message::Text(text)) => {
                if let Ok(value) = serde_json::from_str::<Value>(&text) {
                    if value.get("id") == Some(&json!(1)) {
                        if let Some(result) = value.get("result") {
                            if let Some(data) = result.get("data").and_then(|d| d.as_str()) {
                                // Base64 解码
                                use base64::{Engine as _, engine::general_purpose::STANDARD};
                                let bytes = STANDARD.decode(data)
                                    .map_err(|e| format!("Base64 解码失败: {}", e))?;
                                return Ok(bytes);
                            }
                        }
                    }
                }
            }
            Ok(_) => continue,
            Err(e) => return Err(format!("CDP WebSocket 错误: {}", e)),
        }
    }
    
    Err("CDP 未收到截图响应".to_string())
}

/// 窗内 Agents 对话验活结果
pub struct ComposerDialogueVerify {
    pub dialogue_ok: bool,
    pub probe_tag: String,
    pub error: Option<String>,
    pub tail_excerpt: String,
    /// 窗口内识别到的失败原文（认证错误 / 请求卡死 / 限流 / 排队等）。
    /// 验活的产出就是这个理由：它直接说明「这个号此刻能不能聊、为什么不能」。
    pub failure_reason: Option<String>,
    /// 是否成功触发了 Cursor 的「新建对话」。
    pub new_chat_created: bool,
    /// 实际命中的输入框选择器（诊断用：Cursor 改版后据此判断选择器是否过期）。
    pub input_selector: String,
    /// 实际命中的发送控件选择器（诊断用）。
    pub send_selector: String,
}

/// 经 CDP 在 Cursor Agents 页发一条带唯一标记的消息，等待 AI 回复含预期答案。
/// 窗里的 composer 提交控件，以及此刻这个控件处在什么状态。
struct SendControl {
    x: f64,
    y: f64,
    /// 命中的选择器（诊断用）。
    sel: String,
    /// `send` = 可提交；`mic` = composer 处于麦克风态（未登录 / 该号被服务端拒），
    /// `stop` = 正在生成中。后两者**不能点**——麦克风是开语音输入，不是发送。
    kind: String,
}

/// 探测有没有东西盖在 composer 上面。
///
/// 实测到的真凶：Cursor 会在窗里弹一层全屏广告
/// （`.fullscreen-ad-backdrop`，`position:fixed` + `z-index:2147483647`，铺满整个视口）。
/// 它盖住输入框和发送按钮，点下去全打在广告图上 —— 消息一行都发不出去，
/// 而且从日志上看跟「按钮点了没反应」完全一样，很难判断。
///
/// 这里用两条判据，任一命中都算被遮：
///   1) 存在可见的广告层节点（已知类名）；
///   2) 输入框中心点上 `elementFromPoint` 拿到的不是输入框本身或其祖先。
/// 第 2 条是通用的，将来换成别的弹窗也能认出来。
async fn probe_blocking_overlay(client: &mut CdpSession) -> Result<Value, String> {
    client
        .eval_value(
            r#"
        (() => {
          function walk(root, out) {
            const nodes = root.querySelectorAll ? root.querySelectorAll('*') : [];
            for (const n of nodes) { out.push(n); if (n.shadowRoot) walk(n.shadowRoot, out); }
          }
          const all = []; walk(document, all);
          function shown(n) {
            const r = n.getBoundingClientRect();
            if (!(r.width > 0 && r.height > 0)) return false;
            const cs = getComputedStyle(n);
            return cs.visibility !== 'hidden' && cs.display !== 'none' && parseFloat(cs.opacity) > 0.05;
          }
          // 判据 1：已知类名
          const AD = '.fullscreen-ad-backdrop, .fullscreen-ad-content, .fullscreen-ad-preview-image';
          let adNode = null;
          for (const n of document.querySelectorAll(AD)) {
            if (shown(n)) { adNode = { cls: String(n.className || '').slice(0, 80), tag: n.tagName }; break; }
          }
          // 判据 2：输入框中心点上方是谁
          let input = null;
          for (const n of all) {
            if (!n.isContentEditable) continue;
            if (!shown(n)) continue;
            if (n.offsetParent === null) continue;
            input = n; break;
          }
          let covering = null;
          if (input) {
            const r = input.getBoundingClientRect();
            const cx = Math.round(r.x + Math.min(60, r.width / 2));
            const cy = Math.round(r.y + r.height / 2);
            const top = document.elementFromPoint(cx, cy);
            if (top) {
              let inside = false;
              for (let p = top; p; p = p.parentElement) { if (p === input) { inside = true; break; } }
              if (!inside) {
                covering = { tag: top.tagName, cls: String(top.className || '').slice(0, 80), at: [cx, cy] };
              }
            }
          }
          return {
            blocked: adNode !== null || covering !== null,
            adNode: adNode,
            covering: covering,
          };
        })()
        "#,
        )
        .await
}

/// 想办法把盖在 composer 上的弹窗弄走。
///
/// 三级手段，从客气到粗暴：
///   ① 按 Escape —— 实测这一步就能关掉 Cursor 的全屏广告；
///   ② 弹窗内找「关闭 / 跳过 / dismiss」这类控件点掉；
///   ③ 还是不走，就把遮挡层节点从 DOM 里摘掉。
/// ③ 看着粗暴，但这是自动化验活：被一层广告永久挡住 = 验活根本跑不完，
/// 摘掉它只是还原来本该有的界面。摘的时候避开 composer 自身。
///
/// 返回 `Ok(true)` 表示现在不挡了；`Ok(false)` 表示清不掉（调用方要如实报失败）。
async fn dismiss_blocking_overlay(client: &mut CdpSession) -> Result<bool, String> {
    let first = probe_blocking_overlay(client).await?;
    let blocked = first
        .get("blocked")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    if !blocked {
        return Ok(true);
    }

    let what = format!(
        "ad={:?} covering={:?}",
        first.get("adNode").cloned().unwrap_or(Value::Null),
        first.get("covering").cloned().unwrap_or(Value::Null)
    );
    crate::modules::logger::log_warn(&format!(
        "[Cursor CDP] composer 被弹窗遮住，先尝试清除: {}",
        what
    ));

    // ① Escape
    client
        .dispatch_key("Escape", "Escape", 27, None)
        .await?;
    tokio::time::sleep(Duration::from_millis(1200)).await;
    if !probe_blocking_overlay(client)
        .await?
        .get("blocked")
        .and_then(|v| v.as_bool())
        .unwrap_or(false)
    {
        crate::modules::logger::log_info("[Cursor CDP] 遮挡弹窗已由 Escape 关闭");
        return Ok(true);
    }

    // ② 点弹窗内的关闭 / 跳过
    let closers = client
        .eval_value(
            r#"
        (() => {
          function walk(root, out) {
            const nodes = root.querySelectorAll ? root.querySelectorAll('*') : [];
            for (const n of nodes) { out.push(n); if (n.shadowRoot) walk(n.shadowRoot, out); }
          }
          const all = []; walk(document, all);
          const out = [];
          for (const n of all) {
            const r = n.getBoundingClientRect();
            if (!(r.width > 0 && r.height > 0)) continue;
            const cs = getComputedStyle(n);
            if (cs.visibility === 'hidden' || cs.display === 'none') continue;
            const aria = (n.getAttribute && (n.getAttribute('aria-label') || '')) || '';
            const text = (n.innerText || '').trim().slice(0, 40);
            const label = (aria + ' ' + text).toLowerCase();
            const hit = /close|dismiss|skip|关闭|跳过|跳过>|×|✕/.test(label);
            if (!hit) continue;
            out.push({ x: Math.round(r.x + r.width / 2), y: Math.round(r.y + r.height / 2), label: text || aria });
            if (out.length >= 6) break;
          }
          return out;
        })()
        "#,
        )
        .await?;
    if let Some(items) = closers.as_array() {
        for it in items {
            let (x, y) = match (
                it.get("x").and_then(|v| v.as_i64()),
                it.get("y").and_then(|v| v.as_i64()),
            ) {
                (Some(x), Some(y)) => (x as f64, y as f64),
                _ => continue,
            };
            client.click(x, y).await?;
            tokio::time::sleep(Duration::from_millis(1200)).await;
            if !probe_blocking_overlay(client)
                .await?
                .get("blocked")
                .and_then(|v| v.as_bool())
                .unwrap_or(false)
            {
                crate::modules::logger::log_info(&format!(
                    "[Cursor CDP] 遮挡弹窗已点掉 label={:?}",
                    it.get("label").and_then(|v| v.as_str())
                ));
                return Ok(true);
            }
        }
    }

    // ③ 直接摘掉遮挡层：fixed/absolute + 高 z-index + 铺满视口 8 成以上。
    //    跳过 composer 自身，避免把要用的输入框一起删了。
    let removed = client
        .eval_value(
            r#"
        (() => {
          const vw = window.innerWidth, vh = window.innerHeight;
          function walk(root, out) {
            const nodes = root.querySelectorAll ? root.querySelectorAll('*') : [];
            for (const n of nodes) { out.push(n); if (n.shadowRoot) walk(n.shadowRoot, out); }
          }
          const all = []; walk(document, all);
          const gone = [];
          for (const n of all) {
            if (n.isContentEditable) continue;
            if (n.closest && n.closest('.aislash-editor-input')) continue;
            const cs = getComputedStyle(n);
            if (cs.position !== 'fixed' && cs.position !== 'absolute') continue;
            const z = parseInt(cs.zIndex || '0', 10);
            if (!(z >= 1000)) continue;
            const r = n.getBoundingClientRect();
            if (r.width < vw * 0.8 || r.height < vh * 0.8) continue;
            gone.push(String(n.className || '').slice(0, 60) || n.tagName);
            n.remove();
          }
          return gone;
        })()
        "#,
        )
        .await?;
    tokio::time::sleep(Duration::from_millis(600)).await;

    let still = probe_blocking_overlay(client)
        .await?
        .get("blocked")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    if !still {
        crate::modules::logger::log_warn(&format!(
            "[Cursor CDP] 遮挡弹窗清不掉，已直接摘除节点: {:?}",
            removed
        ));
        return Ok(true);
    }

    crate::modules::logger::log_error(&format!(
        "[Cursor CDP] 遮挡弹窗三级手段都清不掉，摘除尝试={:?}",
        removed
    ));
    Ok(false)
}

/// 在窗里找 composer 的提交控件。
///
/// 机理（已核对过 Cursor 前端源码，别再按错误印象写注释）：
/// 提交按钮**一直在 DOM 里**，只是当输入框为空时是 disabled 状态
/// （`get disabled(){ return !generating && plainText.length === 0 }`），
/// 点 disabled 按钮会在 handler 里 early-return，等于没点。
/// 所以它必须在**写完字之后**再找 —— 不是「那时才渲染」，而是「那时才可点」。
///
/// 另一种情况：`arrow-up-two` 压根不出现，而是变成别的图标——
///   - `codicon-mic`：composer 判定不可提交，常见于没登录 / 令牌被服务端拒；
///   - `codicon-debug-stop`：正在生成回复。
/// 这两种要认出来并如实报原因，绝不能当成发送按钮去点。
async fn find_send_control(client: &mut CdpSession) -> Result<Option<SendControl>, String> {
    let v = client
        .eval_value(
            r#"
        (() => {
          function walk(root, out) {
            const nodes = root.querySelectorAll ? root.querySelectorAll('*') : [];
            for (const n of nodes) { out.push(n); if (n.shadowRoot) walk(n.shadowRoot, out); }
          }
          const all = []; walk(document, all);
          function vis(n) {
            const r = n.getBoundingClientRect();
            return r.width > 0 && r.height > 0 && n.offsetParent !== null;
          }
          function usable(n) {
            if (!vis(n)) return false;
            const d = (n.getAttribute && n.getAttribute('data-disabled')) || '';
            const a = (n.getAttribute && n.getAttribute('aria-disabled')) || '';
            if (/^\s*true\s*$/i.test(d) || /^\s*true\s*$/i.test(a)) return false;
            // 中心点上方必须还是它自己（或其内部 / 祖先）。
            // 命中别人就说明被一层东西盖着 —— 点下去全打在遮盖上，
            // 表现为「按钮找到了、也点了，消息却还留在输入框」。
            const r = n.getBoundingClientRect();
            const cx = Math.round(r.x + r.width / 2);
            const cy = Math.round(r.y + r.height / 2);
            const top = document.elementFromPoint(cx, cy);
            if (!top) return false;
            if (top === n || (n.contains && n.contains(top))) return true;
            for (let p = top; p; p = p.parentElement) { if (p === n) return true; }
            return false;
          }
          function pick(matchFn, selFn, kind) {
            for (const n of all) {
              const cls = (n.className && String(n.className)) || '';
              const aria = (n.getAttribute && (n.getAttribute('aria-label') || '')) || '';
              const label = aria || (n.innerText || '');
              if (!matchFn(cls, label)) continue;
              if (!usable(n)) continue;
              const r = n.getBoundingClientRect();
              return {
                x: Math.round(r.x + r.width / 2),
                y: Math.round(r.y + r.height / 2),
                sel: selFn(cls, label),
                kind: kind,
              };
            }
            return null;
          }
          return pick(
            (cls) => cls.includes('arrow-up-two'),
            () => '.codicon-arrow-up-two', 'send'
          ) || pick(
            (cls) => cls.includes('arrow-up'),
            () => '.codicon-arrow-up', 'send'
          ) || pick(
            (cls) => cls.includes('ui-prompt-input-toolbar__right'),
            () => '.ui-prompt-input-toolbar__right', 'send'
          ) || pick(
            (cls, label) => label.length > 0 && label.length < 40 && /send|submit|发送|提交/i.test(label),
            (cls, label) => '[label=' + label.trim().slice(0, 24) + ']', 'send'
          ) || pick(
            (cls) => cls.includes('codicon-mic'),
            () => '.codicon-mic（麦克风：composer 判定不可提交）', 'mic'
          ) || pick(
            (cls) => cls.includes('debug-stop'),
            () => '.codicon-debug-stop（正在生成回复）', 'stop'
          );
        })()
        "#,
        )
        .await?;

    match (
        v.get("x").and_then(|q| q.as_i64()),
        v.get("y").and_then(|q| q.as_i64()),
    ) {
        (Some(x), Some(y)) => Ok(Some(SendControl {
            x: x as f64,
            y: y as f64,
            sel: v.get("sel").and_then(|q| q.as_str()).unwrap_or("").to_string(),
            kind: v.get("kind").and_then(|q| q.as_str()).unwrap_or("send").to_string(),
        })),
        _ => Ok(None),
    }
}

pub async fn verify_agents_composer_dialogue(port: u16) -> Result<ComposerDialogueVerify, String> {
    let probe_tag = format!(
        "ckpt{}",
        chrono::Utc::now().format("%H%M%S")
    );
    // 消息里**绝不能出现答案本身**。判定是在「标记之后」的文本里找答案，
    // 而标记就在这条消息开头——消息自带一个「2」的话，等于自己给自己判成功。
    // 所以问法改成不写出答案，只要求单独成行回答一个阿拉伯数字。
    let message = format!(
        "总控验活标记{}：一加一等于几？只回答一个阿拉伯数字，单独成行，不要任何解释。",
        probe_tag
    );
    let expect_answer = "2";
    // 发送控件只在输入框有内容之后才渲染，所以这个变量要到写完字之后才被赋值。
    let mut send_selector = String::new();

    crate::modules::logger::log_info(&format!(
        "[Cursor CDP] verify_agents_composer_dialogue 开始 port={} tag={}",
        port, probe_tag
    ));

    let mut client = CdpSession::connect(port).await?;
    client.call("Page.bringToFront", json!({})).await?;
    tokio::time::sleep(Duration::from_millis(400)).await;

    // ⓪ 先清场。Cursor 会在窗里弹全屏广告（铺满视口、z-index 顶格），
    //    盖住输入框和发送按钮 —— 后面每一步点击都会被它吃掉，
    //    表现为「按钮点了没反应」。所以在动任何控件之前先把它弄走。
    if !dismiss_blocking_overlay(&mut client).await? {
        return Ok(ComposerDialogueVerify {
            dialogue_ok: false,
            probe_tag,
            error: Some("Cursor 窗内有弹窗遮住对话区，且无法关闭".to_string()),
            tail_excerpt: String::new(),
            failure_reason: Some("overlay-blocked".to_string()),
            new_chat_created: false,
            input_selector: String::new(),
            send_selector: String::new(),
        });
    }

    // ① 先在真实窗内新建一个对话。
    //    验活的口径是「真实窗内出现新对话」，不能在用户正在用的旧对话里继续灌消息。
    let mut new_chat_created = false;
    let new_btn = client
        .eval_value(
            r#"
        (() => {
          function walk(root, out) {
            const nodes = root.querySelectorAll ? root.querySelectorAll('*') : [];
            for (const n of nodes) { out.push(n); if (n.shadowRoot) walk(n.shadowRoot, out); }
          }
          const all=[]; walk(document, all);
          let b=null;
          for (const n of all) {
            const aria=(n.getAttribute&&(n.getAttribute('aria-label')||''))||'';
            if (aria.startsWith('New Agent')) { b=n; break; }
          }
          if (!b) return null;
          const r=b.getBoundingClientRect();
          return { x: Math.round(r.x+r.width/2), y: Math.round(r.y+r.height/2) };
        })()
        "#,
        )
        .await?;
    if let (Some(nx), Some(ny)) = (
        new_btn.get("x").and_then(|v| v.as_i64()),
        new_btn.get("y").and_then(|v| v.as_i64()),
    ) {
        client.click(nx as f64, ny as f64).await?;
        tokio::time::sleep(Duration::from_millis(1200)).await;
        new_chat_created = true;
        crate::modules::logger::log_info("[Cursor CDP] 已触发新建对话 (New Agent)");
    } else {
        crate::modules::logger::log_warn(
            "[Cursor CDP] 未找到 New Agent 控件，改为在当前对话内验证",
        );
    }

    //    新建对话这一步可能又触发一次弹窗（实测会），所以再清一次。
    if !dismiss_blocking_overlay(&mut client).await? {
        return Ok(ComposerDialogueVerify {
            dialogue_ok: false,
            probe_tag,
            error: Some("新建对话后弹窗遮住对话区，且无法关闭".to_string()),
            tail_excerpt: String::new(),
            failure_reason: Some("overlay-blocked".to_string()),
            new_chat_created,
            input_selector: String::new(),
            send_selector: String::new(),
        });
    }

    // ② 定位输入框。Cursor 3.5.33 的输入框是 Lexical
    //    （`.aislash-editor-input[data-lexical-editor]`），旧版是 Tiptap `.ProseMirror`。
    //    这一轮不找发送控件：按钮虽在 DOM 里，但输入框为空时是 disabled，
    //    点了会被 handler 直接 return。要等写完字才能点（详见 find_send_control）。
    //    另外必须取「真正可见」的那个：页面里常同时存在多个 composer 节点。
    let dom = client
        .eval_value(
            r#"
        (() => {
          function walk(root, out) {
            const nodes = root.querySelectorAll ? root.querySelectorAll('*') : [];
            for (const n of nodes) { out.push(n); if (n.shadowRoot) walk(n.shadowRoot, out); }
          }
          const all=[]; walk(document, all);
          function vis(n){ const r=n.getBoundingClientRect(); return r.width>0 && r.height>0 && n.offsetParent!==null; }
          let input=null, inputSel='';
          for (const n of all) {
            if (!n.isContentEditable) continue;
            const cls=(n.className&&String(n.className))||'';
            const preferred = cls.includes('aislash-editor-input');
            const fallback = cls.includes('ProseMirror');
            if (!preferred && !fallback) continue;
            if (!vis(n)) continue;
            if (preferred) { input=n; inputSel='.aislash-editor-input'; break; }
            if (!input) { input=n; inputSel='.ProseMirror'; }
          }
          if (!input) {
            for (const n of all) {
              if (n.isContentEditable && vis(n)) { input=n; inputSel='contenteditable'; break; }
            }
          }
          const ir=input?input.getBoundingClientRect():null;
          return {
            hasInput: !!input,
            inputSelector: inputSel,
            ix: ir?Math.round(ir.x+Math.min(60,ir.width/2)):null,
            iy: ir?Math.round(ir.y+ir.height/2):null,
          };
        })()
        "#,
        )
        .await?;

    let has_input = dom
        .get("hasInput")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let input_selector = dom
        .get("inputSelector")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();

    if !has_input {
        return Ok(ComposerDialogueVerify {
            dialogue_ok: false,
            probe_tag,
            error: Some("未找到 Cursor 对话输入框（Cursor 可能改了 DOM）".to_string()),
            tail_excerpt: String::new(),
            failure_reason: Some("no-input".to_string()),
            new_chat_created,
            input_selector,
            send_selector: send_selector.clone(),
        });
    }

    let ix = dom.get("ix").and_then(|v| v.as_i64()).unwrap_or(0) as f64;
    let iy = dom.get("iy").and_then(|v| v.as_i64()).unwrap_or(0) as f64;
    client.click(ix, iy).await?;
    tokio::time::sleep(Duration::from_millis(300)).await;

    // ③ 写入验活消息。必须走 CDP insertText：Lexical 只认真实输入事件，
    //    直接改 innerHTML 不会同步它的内部状态，内容等同于没写进去。
    client.insert_text(&message).await?;
    tokio::time::sleep(Duration::from_millis(600)).await;

    //    回读要扫**所有**可编辑节点：页面上可能不止一个 composer，
    //    只 querySelector 第一个会漏掉真正被聚焦的那个。
    let typed = client
        .eval_value(
            r#"(() => {
              function walk(root,out){const ns=root.querySelectorAll?root.querySelectorAll('*'):[];for(const n of ns){out.push(n);if(n.shadowRoot)walk(n.shadowRoot,out);}}
              const all=[];walk(document,all);
              const parts=[];
              for(const n of all){ if(n.isContentEditable) parts.push((n.innerText||n.textContent||'')); }
              return parts.join('\n');
            })()"#,
        )
        .await?;
    let typed_text = typed.as_str().unwrap_or("").to_string();
    if !typed_text.contains(&probe_tag) {
        return Ok(ComposerDialogueVerify {
            dialogue_ok: false,
            probe_tag,
            error: Some(format!(
                "写入输入框失败：回读内容 = {:?}",
                typed_text.chars().take(80).collect::<String>()
            )),
            tail_excerpt: String::new(),
            failure_reason: Some("input-write-failed".to_string()),
            new_chat_created,
            input_selector,
            send_selector: send_selector.clone(),
        });
    }

    // ④ 发送。顺序由两条实测事实决定：
    //    a) 提交按钮在输入框为空时是 disabled，点了会被 handler return；
    //       （改之前的 bug：先找控件再打字，拿到的要么为空要么不可点，
    //        于是回退 Enter，而 Lexical 里 Enter 是换行，消息一行都没发出去。）
    //    b) Cursor 新版输入框里 Enter 是「换行」而非「发送」，必须点控件。
    //    所以：写完字 → 轮询等控件可用 → 点；一直不可用才算失败。
    //    轮询里要能分辨「麦克风态」和「生成中」：前者是该号此刻不可提交，
    //    那本身就是验活结论的一部分，不许当成发送按钮去点。
    //    点之前再清一次场：发送按钮的坐标如果被广告盖着，点下去等于没点，
    //    而回读输入框时消息还在，会被误判成「按钮无效」。
    if !dismiss_blocking_overlay(&mut client).await? {
        return Ok(ComposerDialogueVerify {
            dialogue_ok: false,
            probe_tag,
            error: Some("要发送时弹窗遮住发送控件，且无法关闭".to_string()),
            tail_excerpt: String::new(),
            failure_reason: Some("overlay-blocked".to_string()),
            new_chat_created,
            input_selector,
            send_selector: send_selector.clone(),
        });
    }

    let mut send_hit: Option<SendControl> = None;
    'poll_send: for attempt in 0..12 {
        match find_send_control(&mut client).await? {
            Some(hit) => {
                if hit.kind == "mic" || hit.kind == "stop" {
                    let reason = if hit.kind == "mic" {
                        "composer 处于麦克风态（未登录或该账号被服务端拒绝），此刻无法提交消息"
                    } else {
                        "composer 正在生成回复（显示停止按钮），请稍后再验"
                    };
                    crate::modules::logger::log_warn(&format!(
                        "[Cursor CDP] 提交控件不可用 kind={} sel={} tag={}",
                        hit.kind, hit.sel, probe_tag
                    ));
                    send_selector = hit.sel.clone();
                    return Ok(ComposerDialogueVerify {
                        dialogue_ok: false,
                        probe_tag,
                        error: Some(reason.to_string()),
                        tail_excerpt: String::new(),
                        failure_reason: Some(if hit.kind == "mic" {
                            "composer-cannot-submit".to_string()
                        } else {
                            "composer-busy".to_string()
                        }),
                        new_chat_created,
                        input_selector,
                        send_selector: send_selector.clone(),
                    });
                }
                send_hit = Some(hit);
                break 'poll_send;
            }
            None => {
                if attempt == 0 {
                    crate::modules::logger::log_info(&format!(
                        "[Cursor CDP] 消息已写入，提交控件尚未可用，开始轮询 tag={}",
                        probe_tag
                    ));
                }
                tokio::time::sleep(Duration::from_millis(350)).await;
            }
        }
    }

    match send_hit {
        Some(hit) => {
            send_selector = hit.sel.clone();
            client.click(hit.x, hit.y).await?;
            crate::modules::logger::log_info(&format!(
                "[Cursor CDP] 已点击提交控件 sel={} x={} y={} tag={}",
                hit.sel, hit.x, hit.y, probe_tag
            ));
        }
        None => {
            crate::modules::logger::log_warn(
                "[Cursor CDP] 写完消息后仍无可用提交控件，回退 Enter（Cursor 新版可能只换行）",
            );
            client
                .dispatch_key("Enter", "Enter", 13, Some("\r"))
                .await?;
        }
    }

    // ⑤ 发送后回读输入框：消息真被提交时 Cursor 会清空 composer。
    //    这一步是「到底发没发出去」的硬判据，不能跳过。
    tokio::time::sleep(Duration::from_millis(1800)).await;
    let after_send = client
        .eval_value(
            r#"(() => {
              function walk(root,out){const ns=root.querySelectorAll?root.querySelectorAll('*'):[];for(const n of ns){out.push(n);if(n.shadowRoot)walk(n.shadowRoot,out);}}
              const all=[];walk(document,all);
              const parts=[];
              for(const n of all){ if(n.isContentEditable) parts.push((n.innerText||n.textContent||'')); }
              return parts.join('\n');
            })()"#,
        )
        .await?;
    if after_send.as_str().unwrap_or("").contains(&probe_tag) {
        return Ok(ComposerDialogueVerify {
            dialogue_ok: false,
            probe_tag,
            error: Some(
                "消息点了发送但仍留在输入框里，未真正提交给 Cursor".to_string(),
            ),
            tail_excerpt: String::new(),
            failure_reason: Some("send-not-submitted".to_string()),
            new_chat_created,
            input_selector,
            send_selector: send_selector.clone(),
        });
    }
    crate::modules::logger::log_info(&format!(
        "[Cursor CDP] 消息已提交（输入框已清空） tag={}",
        probe_tag
    ));

    let mut dialogue_ok = false;
    let mut tail_excerpt = String::new();
    let mut tag_seen = false;
    let mut failure_reason: Option<String> = None;
    let mut answer_match = String::new();
    let mut input_recheck_done = false;
    // 轮询 36 轮 × 5 秒 = 180 秒。原来 24 轮（120 秒）对「模型排队」不够，
    // 而且外层还有一道总超时，两道叠起来会把等待砍成一句「总超时」，
    // 窗内真实原因就丢了（那正是验活最有价值的部分）。
    const REPLY_POLL_ROUNDS: u32 = 36;

    for round in 0..REPLY_POLL_ROUNDS {
        tokio::time::sleep(Duration::from_secs(5)).await;
        // 这一轮每 5 秒就要跑一次，脚本必须**轻量**。
        // 曾经在这里递归遍历整棵 DOM（含 shadowRoot）再逐节点取 innerText，
        // 结果单轮就要几十秒（Cursor 的 workbench 节点数以万计），
        // 36 轮直接把整个验活拖死，连外层超时都救不回来。
        // innerText 本身就是按渲染结果取的，影子树里的可见文字已经在里面，
        // 不需要自己再拼一遍。
        let poll = match tokio::time::timeout(
            Duration::from_secs(20),
            client.eval_value(
                r#"
            (() => {
              const text = document.body ? (document.body.innerText || '') : '';
              // 取尾部一大段：会话区与 composer 都在 DOM 靠后位置，
              // 但必须比旧版的 1600 字宽得多，否则标记或回复会被截掉。
              const win = text.length > 16000 ? text.slice(-16000) : text;
              // 生成中标记：composer 显示停止按钮 = 还在出字，此时不能判超时。
              let generating = false;
              const stops = document.querySelectorAll('[class*="debug-stop"]');
              for (const n of stops) {
                const r = n.getBoundingClientRect();
                if (r.width > 0 && r.height > 0 && n.offsetParent !== null) { generating = true; break; }
              }
              return { len: text.length, tail: win, generating: generating };
            })()
            "#,
            ),
        )
        .await
        {
            Ok(Ok(v)) => v,
            Ok(Err(e)) => return Err(e),
            Err(_) => {
                // 单轮卡住不该拖垮整个验活，跳过这一轮继续等。
                crate::modules::logger::log_warn(&format!(
                    "[Cursor CDP] 本轮取窗内文本超时(20s)，跳过 tag={} round={}",
                    probe_tag, round
                ));
                continue;
            }
        };

        tail_excerpt = poll
            .get("tail")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let generating = poll
            .get("generating")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);

        // 只在「本次标记之后」的文本里找失败原文。
        // 之前是扫整段 12000 字：侧栏旧会话里只要躺着一句 Rate limit 或 Queued，
        // failure_reason 就被置位，而成功判定要求 failure_reason 为空 ——
        // 于是 AI 就算真回了答案，也永远判不成成功。这是最隐蔽的一个坑。
        let after_tag_now: Option<&str> = tail_excerpt
            .rfind(&probe_tag)
            .map(|p| &tail_excerpt[p + probe_tag.len()..]);

        if failure_reason.is_none() {
            let scope = after_tag_now.unwrap_or(&tail_excerpt);
            if let Some((reason, fatal)) = detect_window_failure(scope) {
                crate::modules::logger::log_warn(&format!(
                    "[Cursor CDP] 窗内出现失败提示 tag={} fatal={} reason={}",
                    probe_tag, fatal, reason
                ));
                failure_reason = Some(reason);
                // 认证坏、被限流、计费限制 —— 这类是定论，再等也没用，直接收。
                // 「排队中 / 耗时超预期」只是暂时状态，留给轮询继续等。
                if fatal {
                    break;
                }
            }
        }

        // 输入框复检：点完发送只过了 1.8 秒就下「已提交」的结论太早，
        // Cursor 有可能延迟清空。第二轮再确认一次，仍然留着才算真没发出去。
        if !input_recheck_done && round >= 1 && !tag_seen {
            let still = match tokio::time::timeout(
                Duration::from_secs(20),
                client.eval_value(
                    r#"(() => {
                      function walk(root,out){const ns=root.querySelectorAll?root.querySelectorAll('*'):[];for(const n of ns){out.push(n);if(n.shadowRoot)walk(n.shadowRoot,out);}}
                      const all=[];walk(document,all);
                      const parts=[];
                      for(const n of all){ if(n.isContentEditable) parts.push((n.innerText||n.textContent||'')); }
                      return parts.join('\n');
                    })()"#,
                ),
            )
            .await
            {
                Ok(Ok(v)) => v,
                Ok(Err(e)) => return Err(e),
                Err(_) => {
                    crate::modules::logger::log_warn(&format!(
                        "[Cursor CDP] 输入框复检超时，跳过 tag={}",
                        probe_tag
                    ));
                    Value::Null
                }
            };
            input_recheck_done = true;
            if still.as_str().unwrap_or("").contains(&probe_tag) {
                return Ok(ComposerDialogueVerify {
                    dialogue_ok: false,
                    probe_tag,
                    error: Some(
                        "消息点了发送但仍留在输入框里，未真正提交给 Cursor".to_string(),
                    ),
                    tail_excerpt: String::new(),
                    failure_reason: Some("send-not-submitted".to_string()),
                    new_chat_created,
                    input_selector,
                    send_selector: send_selector.clone(),
                });
            }
        }

        // 成功判据（两级）：
        //   强 —— 标记之后有独立一行正好等于答案（最可信）；
        //   弱 —— 标记之后出现一个独立的答案数字（AI 回「答案是 2」也能认）。
        // 只认「独立成行」太死：AI 回「一加一等于2」会被判成没回话，
        // 明明聊成了却报失败。消息本身不含答案，所以弱判定不会被自己污染。
        if let Some(after) = after_tag_now {
            tag_seen = true;
            let strong = after.lines().any(|line| {
                let t = line.trim().trim_matches(|c: char| {
                    c.is_whitespace() || "。，,.!！、；;:：\"'".contains(c)
                });
                t == expect_answer
            });
            let weak = !strong && has_standalone_token(after, expect_answer);
            if strong || weak {
                answer_match = if strong {
                    "独立成行".to_string()
                } else {
                    "独立数字".to_string()
                };
                // 失败原文优先：窗里既回了答案又报了错，以报错为准，
                // 否则会把「回了话但号有问题」粉饰成可用。
                if failure_reason.is_none() {
                    dialogue_ok = true;
                    break;
                }
            }
        }

        if generating {
            crate::modules::logger::log_info(&format!(
                "[Cursor CDP] 仍在生成回复，继续等 tag={} round={}",
                probe_tag, round
            ));
        }
    }

    let last_error = match (&failure_reason, dialogue_ok) {
        (Some(reason), false) => Some(format!("窗内对话未通过：{}", reason)),
        (None, false) if tag_seen => {
            Some("消息已出现在窗内，但未等到 AI 回话".to_string())
        }
        (None, false) => Some("消息未出现在窗内，等待超时".to_string()),
        (_, true) => None,
    };

    // 报告里的节选要围绕本次标记截取，否则贴出来的是别处的文本，看不出结论。
    let report_excerpt = {
        let chars: Vec<char> = tail_excerpt.chars().collect();
        match tail_excerpt.rfind(&probe_tag) {
            Some(byte_pos) => {
                let cpos = tail_excerpt[..byte_pos].chars().count().saturating_sub(80);
                let to = (cpos + 620).min(chars.len());
                if cpos < chars.len() {
                    chars[cpos..to].iter().collect()
                } else {
                    chars.iter().take(600).collect()
                }
            }
            None => chars.iter().take(600).collect(),
        }
    };

    let result = ComposerDialogueVerify {
        dialogue_ok,
        probe_tag: probe_tag.clone(),
        error: if dialogue_ok { None } else { last_error },
        tail_excerpt: report_excerpt,
        failure_reason,
        new_chat_created,
        input_selector,
        send_selector,
    };

    crate::modules::logger::log_info(&format!(
        "[Cursor CDP] verify_agents_composer_dialogue 结束 port={} ok={} 新建对话={} 输入框={} 发送={} 答案匹配={} 失败原因={:?} err={:?}",
        port,
        result.dialogue_ok,
        result.new_chat_created,
        result.input_selector,
        result.send_selector,
        if answer_match.is_empty() { "无".to_string() } else { answer_match.clone() },
        result.failure_reason,
        result.error
    ));

    Ok(result)
}

/// 从 Cursor 窗口可见文本里认出「为什么这次对话没成」。
/// 这是验活最有价值的部分：认证坏了、请求卡死、被限流，都要原样报出来，
/// 不能退化成一句「超时」。
///
/// 返回 `(人话原因, 是否定论)`。
/// `定论 = true` 表示再等也没用（认证坏、被限流、计费拦住），调用方应立即收；
/// `定论 = false` 只是暂时状态（排队中、耗时超预期），应继续等。
///
/// 调用方必须**只把「本次标记之后」的文本**传进来：扫整页会把侧栏旧会话里的
/// 历史报错当成本次的失败原因。
fn detect_window_failure(text: &str) -> Option<(String, bool)> {
    let patterns: [(&str, &str, bool); 10] = [
        (
            "Authentication error",
            "登录态无效（Cursor 报认证错误）",
            true,
        ),
        (
            "try logging out and back in",
            "登录态无效（Cursor 要求重新登录）",
            true,
        ),
        (
            "Please log in",
            "未登录（Cursor 提示请先登录）",
            true,
        ),
        (
            "Upgrade to access",
            "需要升级套餐才能用该模型",
            true,
        ),
        ("Rate limit", "被限流", true),
        ("Usage-based pricing", "额度或计费限制", true),
        (
            "You've hit your limit",
            "已触达使用上限",
            true,
        ),
        (
            "Taking longer than expected",
            "请求卡死（Cursor 提示耗时超预期）",
            false,
        ),
        ("Queued", "消息卡在队列未发出", false),
        ("Retrying", "正在重试", false),
    ];
    for (needle, meaning, fatal) in patterns {
        if let Some(pos) = text.find(needle) {
            let from = pos.saturating_sub(60);
            let to = (pos + needle.len() + 140).min(text.len());
            let excerpt: String = text[from..to].chars().filter(|c| *c != '\n').collect();
            return Some((format!("{}；窗内原文：{}", meaning, excerpt), fatal));
        }
    }
    None
}

/// 在一段文本里找「独立出现」的某个短串：左右两边都不能是字母或数字。
///
/// 用来放宽答案判定：AI 回「答案是 2。」时，独立成行的判据会漏掉它，
/// 但这里能认出来。同时因为要求左右不挨着其它数字字母，
/// 「2026」「v1.2」这类不会被当成答案。
fn has_standalone_token(text: &str, token: &str) -> bool {
    if token.is_empty() {
        return false;
    }
    let chars: Vec<char> = text.chars().collect();
    let want: Vec<char> = token.chars().collect();
    let n = want.len();
    if chars.len() < n {
        return false;
    }
    for i in 0..=(chars.len() - n) {
        if chars[i..i + n] != want[..] {
            continue;
        }
        let left_ok = i == 0 || !chars[i - 1].is_alphanumeric();
        let right_ok = i + n >= chars.len() || !chars[i + n].is_alphanumeric();
        if left_ok && right_ok {
            return true;
        }
    }
    false
}

struct CdpSession {
    ws: futures_util::stream::SplitSink<
        tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>,
        Message,
    >,
    rx: futures_util::stream::SplitStream<
        tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>,
    >,
    next_id: u32,
    port: u16,
}

impl CdpSession {
    async fn connect(port: u16) -> Result<Self, String> {
        let targets = get_cdp_targets(port).await?;
        let target = targets
            .iter()
            .find(|t| t.title.contains("Agents") || t.title.contains("Cursor"))
            .or_else(|| targets.first())
            .ok_or("未找到 CDP page target")?;

        let ws_url = target
            .web_socket_debugger_url
            .as_deref()
            .ok_or("缺少 webSocketDebuggerUrl")?;
        use tokio_tungstenite::tungstenite::client::IntoClientRequest;
        use tokio_tungstenite::tungstenite::http::HeaderValue;

        let mut request = ws_url
            .into_client_request()
            .map_err(|e| format!("CDP WS 请求构建失败: {}", e))?;
        if let Ok(origin) = HeaderValue::from_str(&format!("http://127.0.0.1:{}", port)) {
            request.headers_mut().insert("Origin", origin);
        }

        let (ws, _) = timeout(CDP_CONNECT_TIMEOUT, connect_async(request))
            .await
            .map_err(|_| "CDP WebSocket 连接超时")?
            .map_err(|e| format!("CDP WebSocket 连接失败: {}", e))?;

        let (tx, rx) = ws.split();
        Ok(Self {
            ws: tx,
            rx,
            next_id: 0,
            port,
        })
    }

    async fn call(&mut self, method: &str, params: Value) -> Result<Value, String> {
        self.next_id += 1;
        let id = self.next_id;
        let command = json!({
            "id": id,
            "method": method,
            "params": params,
        });
        self.ws
            .send(Message::Text(command.to_string().into()))
            .await
            .map_err(|e| format!("CDP 发送失败: {}", e))?;

        let deadline = tokio::time::Instant::now() + Duration::from_secs(45);
        let mut stray_events = 0u32;

        while tokio::time::Instant::now() < deadline {
            let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
            let wait = remaining.min(CDP_COMMAND_TIMEOUT);
            let msg = match timeout(wait, self.rx.next()).await {
                Ok(Some(Ok(m))) => m,
                Ok(Some(Err(e))) => return Err(format!("CDP WebSocket 错误: {}", e)),
                Ok(None) => break,
                Err(_) => break,
            };

            match msg {
                Message::Text(text) => {
                    if let Ok(value) = serde_json::from_str::<Value>(&text) {
                        if value.get("id") == Some(&json!(id)) {
                            if let Some(err) = value.get("error") {
                                return Err(format!("CDP 错误: {}", err));
                            }
                            return Ok(value.get("result").cloned().unwrap_or(Value::Null));
                        }
                    }
                    stray_events += 1;
                    if stray_events > 500 {
                        return Err("CDP 杂讯事件过多，未收到命令响应".to_string());
                    }
                }
                _ => continue,
            }
        }
        Err("CDP 未收到响应".to_string())
    }

    async fn eval_value(&mut self, expression: &str) -> Result<Value, String> {
        let result = self
            .call(
                "Runtime.evaluate",
                json!({
                    "expression": expression,
                    "returnByValue": true,
                    "awaitPromise": true,
                }),
            )
            .await?;
        if let Some(exception) = result.get("exceptionDetails") {
            return Err(format!("JS 执行异常: {}", exception));
        }
        Ok(result
            .get("result")
            .and_then(|inner| inner.get("value"))
            .cloned()
            .unwrap_or(Value::Null))
    }

    async fn click(&mut self, x: f64, y: f64) -> Result<(), String> {
        self.call(
            "Input.dispatchMouseEvent",
            json!({ "type": "mouseMoved", "x": x, "y": y }),
        )
        .await?;
        self.call(
            "Input.dispatchMouseEvent",
            json!({
                "type": "mousePressed",
                "x": x,
                "y": y,
                "button": "left",
                "clickCount": 1,
            }),
        )
        .await?;
        self.call(
            "Input.dispatchMouseEvent",
            json!({
                "type": "mouseReleased",
                "x": x,
                "y": y,
                "button": "left",
                "clickCount": 1,
            }),
        )
        .await?;
        Ok(())
    }

    async fn dispatch_key(
        &mut self,
        key: &str,
        code: &str,
        vk: u32,
        text: Option<&str>,
    ) -> Result<(), String> {
        let mut down = json!({
            "type": "keyDown",
            "key": key,
            "code": code,
            "windowsVirtualKeyCode": vk,
            "nativeVirtualKeyCode": vk,
        });
        if let Some(t) = text {
            down["text"] = json!(t);
        }
        self.call("Input.dispatchKeyEvent", down).await?;
        self.call(
            "Input.dispatchKeyEvent",
            json!({
                "type": "keyUp",
                "key": key,
                "code": code,
                "windowsVirtualKeyCode": vk,
                "nativeVirtualKeyCode": vk,
            }),
        )
        .await?;
        Ok(())
    }

    /// 向当前焦点元素写入文本（CDP `Input.insertText`，走真实输入通道）。
    ///
    /// Cursor 的对话输入框是 Lexical 富文本（`data-lexical-editor="true"`），
    /// 直接改 `innerHTML` 不会同步它的内部状态，回车也不会触发发送；
    /// 实测只有 CDP 的 insertText 能让内容真正进入编辑器并被发送。
    async fn insert_text(&mut self, text: &str) -> Result<(), String> {
        self.call("Input.insertText", json!({ "text": text }))
            .await
            .map(|_| ())
    }

    #[allow(dead_code)]
    fn port(&self) -> u16 {
        self.port
    }
}
