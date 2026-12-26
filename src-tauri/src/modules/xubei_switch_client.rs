//! 续杯管家云端拉号 / 无感换号客户端。
//!
//! - **只拉号**：`pull_account_into_pool` — 只进总控账号池
//! - **拉号+无感换号**：`pull_and_xubei_seamless_switch` — 对齐续杯管家「无感换号」整链
//! - **换号**：`switch_pool_account_via_xubei` — 云端 /api/v1/switch + apply（对齐管家「换号/获取账号」）
//!
//! 协议对齐旧重建 `xubei_re/api_client.py` + 本机 14.3.1 探针：
//! - AES-128-CBC 请求体加密（secret `CxDiscovery2026AesKX`）
//! - HMAC-SHA256 请求签名（client_key 默认 `CxDiscovery2026SignK`）
//! - `POST /api/v1/switch` → email + token → `upsert_import_payload`

use std::fs;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use aes::Aes128;
use base64::{engine::general_purpose::STANDARD as B64, Engine};
use cbc::cipher::block_padding::Pkcs7;
use cbc::cipher::{BlockDecryptMut, BlockEncryptMut, KeyIvInit};
use rand::RngCore;
use ring::hmac;
use serde::Serialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

use crate::models::cursor::{CursorAccount, CursorImportPayload};
use crate::modules::{cursor_account, logger};

type Aes128CbcEnc = cbc::Encryptor<Aes128>;
type Aes128CbcDec = cbc::Decryptor<Aes128>;

const DEFAULT_BASE: &str = "http://47.119.152.163";
const DEFAULT_CLIENT_KEY: &str = "CxDiscovery2026SignK";
const CRYPTO_SECRET: &str = "CxDiscovery2026AesKX";
const DEFAULT_APP_VERSION: &str = "16.5.6";

/// 推荐 Cursor 版本的可追溯来源（WP-5 / D4）。
///
/// 原版走 `/api/v1/config/cursor-version` 读云端推荐，但该响应格式**从未抓包核对过**
/// （`功能全量地图_14_3_1.md:210-215` 明确「禁止未抓包确认就写云端客户端」）。
/// 因此这里不凭空捏造云端来源，而是把本地可追溯的真相如实报出去：
/// 本地版本号优先，否则用 `DEFAULT_APP_VERSION` 常量，并标注该来源。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum AppVersionSource {
    /// 读自本机 CursorXuBei 安装（与云端同步后的本地实际版本）。
    LocalXubeiInstall,
    /// 本地不存在 CursorXuBei 安装，回落到编译期常量 `DEFAULT_APP_VERSION`。
    DefaultConstant,
}

/// 协议签名实际使用的 app_version。
fn resolve_app_version() -> String {
    recommended_app_version().0
}

/// 推荐版本 + 来源，供 UI 展示（D4 要求「UI 或日志能说明这个版本号从哪来」）。
#[must_use]
pub fn recommended_app_version() -> (String, AppVersionSource) {
    match super::renewal_apps_auto_update::read_xubei_local_version() {
        Some(v) if !v.trim().is_empty() => {
            let v = v.trim().to_string();
            // 版本门下限：服务端 latest_version=16.5.6。本地安装若低于该版本
            // （如本机 CursorXuBei/version.json 仍是 15.6.6），签名版本会被
            // 服务端 version_gate 挡回。此时回落到常量 DEFAULT_APP_VERSION
            // （=16.5.6，即本机真实 16.5.6 客户端版本，非伪造）。
            if version_at_least(&v, &DEFAULT_APP_VERSION) {
                (v, AppVersionSource::LocalXubeiInstall)
            } else {
                (DEFAULT_APP_VERSION.to_string(), AppVersionSource::DefaultConstant)
            }
        }
        _ => (DEFAULT_APP_VERSION.to_string(), AppVersionSource::DefaultConstant),
    }
}

/// 简单语义版本比较：a >= b（仅主.次.修，缺失补 0）。
fn version_at_least(a: &str, b: &str) -> bool {
    let pa: Vec<u64> = a.split('.').map(|x| x.parse().unwrap_or(0)).collect();
    let pb: Vec<u64> = b.split('.').map(|x| x.parse().unwrap_or(0)).collect();
    for i in 0..3 {
        let va = pa.get(i).copied().unwrap_or(0);
        let vb = pb.get(i).copied().unwrap_or(0);
        if va != vb {
            return va > vb;
        }
    }
    true
}

const PULL_TAG: &str = "续杯拉号";
#[derive(Debug, Clone)]
struct XubeiAuthContext {
    base_url: String,
    client_key: String,
    token: String,
    device_code: String,
}

fn home_dir() -> Result<PathBuf, String> {
    dirs::home_dir().ok_or_else(|| "无法解析用户主目录".to_string())
}

fn assistant_dir() -> Result<PathBuf, String> {
    Ok(home_dir()?.join(".cursor-switch-assistant"))
}

fn read_json_file(path: &PathBuf) -> Result<Value, String> {
    let raw = fs::read_to_string(path).map_err(|e| format!("读 {} 失败: {}", path.display(), e))?;
    serde_json::from_str(&raw).map_err(|e| format!("解析 {} 失败: {}", path.display(), e))
}

/// 只解析服务器端点上下文（base_url / client_key / device_code），不要求 token。
/// 供正常拉号（load_auth_context）与 401 自动重登（relogin_from_saved）共用。
fn load_server_context() -> Result<(String, String, String), String> {
    let dir = assistant_dir()?;
    let config_path = dir.join("config.json");
    let device_path = dir.join("device.json");

    let mut base_url = DEFAULT_BASE.to_string();
    let mut client_key = DEFAULT_CLIENT_KEY.to_string();
    let mut device_code = String::new();

    if config_path.exists() {
        let cfg = read_json_file(&config_path)?;
        for k in ["base_url", "api_base", "server_url", "proxy_url"] {
            if let Some(v) = cfg.get(k).and_then(|x| x.as_str()).map(str::trim) {
                if !v.is_empty() {
                    base_url = v.trim_end_matches('/').to_string();
                    break;
                }
            }
        }
        if let Some(v) = cfg
            .get("client_key")
            .or_else(|| cfg.get("clientKey"))
            .and_then(|x| x.as_str())
            .map(str::trim)
        {
            if !v.is_empty() {
                client_key = v.to_string();
            }
        }
        if let Some(v) = cfg.get("device_code").and_then(|x| x.as_str()).map(str::trim) {
            if !v.is_empty() {
                device_code = v.to_string();
            }
        }
    }

    if device_code.is_empty() && device_path.exists() {
        let d = read_json_file(&device_path)?;
        for k in ["device_code", "deviceCode", "code", "id"] {
            if let Some(v) = d.get(k).and_then(|x| x.as_str()).map(str::trim) {
                if !v.is_empty() {
                    device_code = v.to_string();
                    break;
                }
            }
        }
    }

    // 与重建客户端一致：也查 .wuxian-assistant/device.json（只读）
    if device_code.is_empty() {
        let wx = home_dir()?.join(".wuxian-assistant").join("device.json");
        if wx.exists() {
            if let Ok(d) = read_json_file(&wx) {
                for k in ["device_code", "deviceCode", "code", "id"] {
                    if let Some(v) = d.get(k).and_then(|x| x.as_str()).map(str::trim) {
                        if !v.is_empty() {
                            device_code = v.to_string();
                            break;
                        }
                    }
                }
            }
        }
    }

    if device_code.is_empty() {
        return Err("缺少 device_code（~/.cursor-switch-assistant/device.json）。".into());
    }

    Ok((base_url, client_key, device_code))
}

fn load_auth_context() -> Result<XubeiAuthContext, String> {
    let dir = assistant_dir()?;
    let auth_path = dir.join("auth.json");

    if !auth_path.exists() {
        return Err(
            "未找到续杯管家登录态（~/.cursor-switch-assistant/auth.json）。请先在续杯管家登录。"
                .into(),
        );
    }

    let auth = read_json_file(&auth_path)?;
    let token = auth
        .get("token")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    if token.is_empty() {
        return Err("续杯管家 auth.json 无 token，请先登录续杯管家。".into());
    }

    let (base_url, client_key, device_code) = load_server_context()?;

    Ok(XubeiAuthContext {
        base_url,
        client_key,
        token,
        device_code,
    })
}

/// 读取本机「记住密码」凭证（对齐原版 load_saved_credentials）。
/// 密码支持 `b64:<Base64>` 存储格式；未保存返回空串。
fn load_saved_credentials() -> Result<(String, String), String> {
    let dir = assistant_dir()?;
    let cfg_path = dir.join("config.json");
    if !cfg_path.exists() {
        return Ok((String::new(), String::new()));
    }
    let cfg = read_json_file(&cfg_path)?;
    let user = cfg
        .get("saved_username")
        .or_else(|| cfg.get("username"))
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    let sp = cfg
        .get("saved_password")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    let pwd = if let Some(rest) = sp.strip_prefix("b64:") {
        B64.decode(rest.trim())
            .ok()
            .and_then(|bytes| String::from_utf8(bytes).ok())
            .unwrap_or_default()
    } else {
        sp.to_string()
    };
    Ok((user, pwd))
}

/// 用给定账号密码登录（POST /api/v1/auth/login，请求体加密，不带旧 token）。
fn login_with_credentials(
    base_url: &str,
    client_key: &str,
    device_code: &str,
    username: &str,
    password: &str,
    force_takeover: bool,
) -> Result<Value, String> {
    let app_version = resolve_app_version();
    let ping_url = format!("{}/api/v1/ping?version={}", base_url, app_version);
    let (ping, mut server_time) = http_get_json(&ping_url)?;
    if let Some(st) = ping.get("server_time").and_then(|v| v.as_i64()) {
        server_time = Some(st);
    }

    let mut plain = json!({
        "username": username.trim(),
        "password": password,
        "force_takeover": force_takeover,
    });
    if !device_code.trim().is_empty() {
        plain["device_code"] = json!(device_code);
    }
    let body = encrypt_json_body(&plain)?;
    let path = "/api/v1/auth/login";
    let headers = sign_headers("POST", path, &body, server_time, client_key)?;
    let url = format!("{}{}", base_url, path);
    let (resp, status, _server_time) = http_post_json_status(&url, path, &body, &headers, None)?;
    if !(200..300).contains(&status) {
        let msg = resp
            .get("message")
            .or_else(|| resp.get("detail"))
            .and_then(|v| v.as_str())
            .map(|s| s.to_string())
            .or_else(|| resp.get("raw").and_then(|v| v.as_str()).map(|s| s.to_string()))
            .unwrap_or_else(|| format!("HTTP {status}"));
        return Err(msg);
    }
    Ok(resp)
}

/// 原子写回 auth.json 的 token 与用户信息（仅登录成功后调用）。
fn persist_login_auth(token: &str, username: &str, resp: &Value) -> Result<(), String> {
    let dir = assistant_dir()?;
    let auth_path = dir.join("auth.json");
    let mut auth = if auth_path.exists() {
        read_json_file(&auth_path).unwrap_or_else(|_| json!({}))
    } else {
        json!({})
    };
    let obj = auth
        .as_object_mut()
        .ok_or_else(|| "auth.json 不是 JSON 对象".to_string())?;
    obj.insert("token".into(), json!(token));
    obj.insert("username".into(), json!(username));
    let user_obj = resp.get("user").filter(|v| v.is_object());
    for key in [
        "user_id",
        "license_expires_at",
        "card_key_masked",
        "license_total_seconds",
        "is_client_admin",
    ] {
        if let Some(v) = resp.get(key) {
            obj.insert(key.to_string(), v.clone());
        } else if let Some(u) = user_obj {
            if let Some(v) = u.get(key) {
                obj.insert(key.to_string(), v.clone());
            }
        }
    }
    let body = serde_json::to_string_pretty(&auth).map_err(|e| e.to_string())?;
    crate::modules::atomic_write::write_string_atomic(&auth_path, &body)
}

/// 401 自动重登：使用本机记住的凭证重新登录并写回 auth.json。
/// 返回新的 token 与用户名；失败不得覆盖现有登录态。
fn relogin_from_saved(force_takeover: bool) -> Result<(String, String), String> {
    let (user, pwd) = load_saved_credentials()?;
    if user.is_empty() || pwd.is_empty() {
        return Err("无本机记住的用户名/密码（config.json saved_username/saved_password）".into());
    }
    let (base_url, client_key, device_code) = load_server_context()?;
    let resp = login_with_credentials(
        &base_url,
        &client_key,
        &device_code,
        &user,
        &pwd,
        force_takeover,
    )?;
    if resp.get("success") == Some(&Value::Bool(false)) {
        let msg = resp
            .get("message")
            .and_then(|v| v.as_str())
            .unwrap_or("重登失败");
        return Err(format!("重登失败: {msg}"));
    }
    let token = resp
        .get("token")
        .or_else(|| resp.get("access_token"))
        .and_then(|v| v.as_str())
        .map(|s| s.to_string())
        .or_else(|| {
            resp.get("user")
                .and_then(|u| u.get("token"))
                .and_then(|v| v.as_str())
                .map(|s| s.to_string())
        })
        .unwrap_or_default();
    if token.is_empty() {
        return Err("重登响应无 token".into());
    }
    let username = resp
        .get("user")
        .and_then(|u| u.get("username"))
        .and_then(|v| v.as_str())
        .unwrap_or(&user)
        .to_string();
    persist_login_auth(&token, &username, &resp)?;
    Ok((token, username))
}

fn aes_key_bytes() -> [u8; 16] {
    let dig = Sha256::digest(CRYPTO_SECRET.as_bytes());
    let mut key = [0u8; 16];
    key.copy_from_slice(&dig[..16]);
    key
}

fn encrypt_json_body(data: &Value) -> Result<String, String> {
    let plaintext = serde_json::to_vec(data).map_err(|e| format!("序列化请求体失败: {e}"))?;
    let key = aes_key_bytes();
    let mut iv = [0u8; 16];
    rand::thread_rng().fill_bytes(&mut iv);

    let cipher = Aes128CbcEnc::new_from_slices(&key, &iv)
        .map_err(|e| format!("AES 初始化失败: {e}"))?;
    let mut buf = plaintext;
    let msg_len = buf.len();
    let pad_len = 16 - (msg_len % 16);
    buf.resize(msg_len + pad_len, 0);
    let ct = cipher
        .encrypt_padded_mut::<Pkcs7>(&mut buf, msg_len)
        .map_err(|e| format!("AES 加密失败: {e}"))?
        .to_vec();
    let mut out = Vec::with_capacity(16 + ct.len());
    out.extend_from_slice(&iv);
    out.extend_from_slice(&ct);
    let b64 = B64.encode(&out);
    serde_json::to_string(&json!({ "data": b64 }))
        .map_err(|e| format!("包装加密体失败: {e}"))
}

fn decrypt_json_payload(payload: &Value) -> Result<Value, String> {
    let data = payload
        .get("data")
        .and_then(|v| v.as_str())
        .ok_or_else(|| "响应无 data 字段".to_string())?;
    let raw = B64
        .decode(data)
        .map_err(|e| format!("Base64 解码失败: {e}"))?;
    if raw.len() < 17 {
        return Err("密文过短".into());
    }
    let (iv, ct) = raw.split_at(16);
    let key = aes_key_bytes();
    let cipher = Aes128CbcDec::new_from_slices(&key, iv)
        .map_err(|e| format!("AES 解密初始化失败: {e}"))?;
    let mut buf = ct.to_vec();
    let pt = cipher
        .decrypt_padded_mut::<Pkcs7>(&mut buf)
        .map_err(|e| format!("AES 解密失败: {e}"))?;
    serde_json::from_slice(pt).map_err(|e| format!("解密后 JSON 解析失败: {e}"))
}

fn hex_encode(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn sign_headers(
    method: &str,
    path: &str,
    body: &str,
    server_time: Option<i64>,
    client_key: &str,
) -> Result<Vec<(String, String)>, String> {
    let ts = server_time.unwrap_or_else(|| {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0)
    });
    let mut nonce_bytes = [0u8; 16];
    rand::thread_rng().fill_bytes(&mut nonce_bytes);
    let nonce = hex_encode(&nonce_bytes);
    let ts_s = ts.to_string();
    let base = format!(
        "{}\n{}\n{}\n{}\n{}\n{}",
        ts_s,
        nonce,
        method.to_uppercase(),
        path,
        body,
        client_key
    );
    let key = hmac::Key::new(hmac::HMAC_SHA256, client_key.as_bytes());
    let tag = hmac::sign(&key, base.as_bytes());
    let sign = hex_encode(tag.as_ref());

    Ok(vec![
        ("X-Client-Key".into(), client_key.to_string()),
        ("X-Client-Version".into(), resolve_app_version()),
        ("X-Client-Platform".into(), "windows".into()),
        ("X-Client-Arch".into(), "x86_64".into()),
        ("X-Timestamp".into(), ts_s),
        ("X-Nonce".into(), nonce),
        ("X-Sign".into(), sign),
        ("X-Sign-Alg".into(), "hmac-sha256".into()),
    ])
}

fn http_get_json(url: &str) -> Result<(Value, Option<i64>), String> {
    let client = reqwest::blocking::Client::builder()
        .connect_timeout(std::time::Duration::from_secs(15))
        // 对齐管家原版 api_client.py：ping 总超时 15s（connect 15s 不变）
        .timeout(std::time::Duration::from_secs(15))
        .build()
        .map_err(|e| e.to_string())?;
    let resp = client
        .get(url)
        .send()
        .map_err(|e| e.to_string())?;
    let server_time = resp
        .headers()
        .get("X-Resp-Timestamp")
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.parse::<i64>().ok());
    let status = resp.status();
    let text = resp
        .text()
        .map_err(|e| e.to_string())?;
    if !status.is_success() {
        return Err(text);
    }
    let obj: Value =
        serde_json::from_str(&text).map_err(|e| e.to_string())?;
    Ok((obj, server_time))
}

/// 带签名 + Bearer 的 GET（对齐原版 license 等鉴权查询）。
fn http_get_json_auth(
    url: &str,
    path: &str,
    server_time: Option<i64>,
    client_key: &str,
    bearer: &str,
) -> Result<(Value, Option<i64>), String> {
    let headers = sign_headers("GET", path, "", server_time, client_key)?;
    let client = reqwest::blocking::Client::builder()
        .connect_timeout(std::time::Duration::from_secs(15))
        .timeout(std::time::Duration::from_secs(45))
        .build()
        .map_err(|e| e.to_string())?;
    let mut req = client
        .get(url)
        .header("Accept", "application/json")
        .header("Content-Type", "application/json")
        .header("Authorization", format!("Bearer {bearer}"))
        .header("X-User-Token", bearer);
    for (k, v) in &headers {
        req = req.header(k.as_str(), v.as_str());
    }
    let resp = req.send().map_err(|e| e.to_string())?;
    let server_time = resp
        .headers()
        .get("X-Resp-Timestamp")
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.parse::<i64>().ok());
    let status = resp.status();
    let text = resp.text().map_err(|e| e.to_string())?;
    if !status.is_success() {
        return Err(text);
    }
    let obj: Value = serde_json::from_str(&text).map_err(|e| e.to_string())?;
    if obj.get("data").and_then(|v| v.as_str()).is_some()
        && obj.as_object().map(|o| o.len()) == Some(1)
    {
        return Ok((decrypt_json_payload(&obj)?, server_time));
    }
    if let Some(Value::String(_)) = obj.get("data") {
        if let Ok(dec) = decrypt_json_payload(&obj) {
            return Ok((dec, server_time));
        }
    }
    Ok((obj, server_time))
}

fn parse_or_raw_json(text: &str) -> Value {
    serde_json::from_str(text).unwrap_or_else(|_| json!({ "raw": text }))
}

/// 发送 POST 并保留真实 HTTP 状态码。所有 HTTP 响应（含非 2xx）都以 Ok 返回，
/// 只有网络/传输错误才是 Err，便于调用方识别 401 并自动重登。
fn http_post_json_status(
    url: &str,
    path: &str,
    body: &str,
    headers: &[(String, String)],
    bearer: Option<&str>,
) -> Result<(Value, u16, Option<i64>), String> {
    let client = reqwest::blocking::Client::builder()
        .connect_timeout(std::time::Duration::from_secs(15))
        // 对齐管家原版 api_client.py：POST 总超时 45s（connect 15s 不变）
        .timeout(std::time::Duration::from_secs(45))
        .build()
        .map_err(|e| e.to_string())?;
    let mut req = client
        .post(url)
        .header("Accept", "application/json")
        .header("Content-Type", "application/json")
        .body(body.to_string());
    if let Some(token) = bearer {
        if !token.is_empty() {
            req = req
                .header("Authorization", format!("Bearer {token}"))
                .header("X-User-Token", token);
        }
    }
    for (k, v) in headers {
        req = req.header(k.as_str(), v.as_str());
    }
    let resp = req.send().map_err(|e| e.to_string())?;
    let server_time = resp
        .headers()
        .get("X-Resp-Timestamp")
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.parse::<i64>().ok());
    let status = resp.status().as_u16();
    let text = resp.text().map_err(|e| e.to_string())?;
    if !(200..300).contains(&status) {
        return Ok((parse_or_raw_json(&text), status, server_time));
    }
    let obj: Value = serde_json::from_str(&text).map_err(|e| e.to_string())?;
    // 可能整包是 {"data": "..."} 加密
    if obj.get("data").and_then(|v| v.as_str()).is_some()
        && obj.as_object().map(|o| o.len()) == Some(1)
    {
        return Ok((decrypt_json_payload(&obj)?, status, server_time));
    }
    if let Some(Value::String(_)) = obj.get("data") {
        if let Ok(dec) = decrypt_json_payload(&obj) {
            return Ok((dec, status, server_time));
        }
    }
    let _ = path;
    Ok((obj, status, server_time))
}

/// 兼容旧调用：非 2xx 直接返回响应原文作为错误，返回 (body, server_time)。
fn http_post_json(
    url: &str,
    path: &str,
    body: &str,
    headers: &[(String, String)],
    bearer: &str,
) -> Result<(Value, Option<i64>), String> {
    let (resp, status, server_time) =
        http_post_json_status(url, path, body, headers, Some(bearer))?;
    if !(200..300).contains(&status) {
        let text = resp
            .get("raw")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string())
            .unwrap_or_else(|| resp.to_string());
        return Err(text);
    }
    Ok((resp, server_time))
}

fn extract_account_from_switch_response(resp: &Value) -> Result<(String, String, Option<String>), String> {
    let data = if resp.get("data").map(|d| d.is_object()).unwrap_or(false) {
        resp.get("data").unwrap()
    } else {
        resp
    };

    let mut email = data
        .get("email")
        .or_else(|| data.get("cursor_email"))
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();

    let mut token = data
        .get("accessToken")
        .or_else(|| data.get("access_token"))
        .or_else(|| data.get("token"))
        .or_else(|| data.get("cursor_token"))
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();

    let mut refresh = data
        .get("refreshToken")
        .or_else(|| data.get("refresh_token"))
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());

    if email.is_empty() || token.is_empty() {
        let acc = data
            .get("account")
            .or_else(|| data.get("cursor"))
            .cloned()
            .unwrap_or(Value::Null);
        if let Some(obj) = acc.as_object() {
            if email.is_empty() {
                email = obj
                    .get("email")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
            }
            if token.is_empty() {
                token = obj
                    .get("accessToken")
                    .or_else(|| obj.get("token"))
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
            }
            if refresh.is_none() {
                refresh = obj
                    .get("refreshToken")
                    .and_then(|v| v.as_str())
                    .map(|s| s.to_string());
            }
        }
    }

    if email.is_empty() || token.is_empty() {
        return Err("switch 响应中未找到 email 或 token".into());
    }
    if refresh.is_none() {
        refresh = Some(token.clone());
    }
    Ok((email, token, refresh))
}

/// 云端拉号 + 续杯管家式无感换号（拉取与换号一体）。
///
/// 0024：手动换号入口 —— 开头先确保「激活无感换号」已开（未开则自动打开并落盘），
/// 成功返回前再按「自动开启自动换号」武装自动换号；失败路径不武装。
pub fn pull_and_xubei_seamless_switch() -> Result<CursorAccount, String> {
    // 必须早于任何读偏好的落盘/热写动作；失败只告警不阻断。
    if let Err(e) = cursor_account::ensure_seamless_enabled_for_switch() {
        logger::log_warn(&format!("[Xubei Switch] 自动开启无感换号失败(不阻断): {e}"));
    }
    let account = pull_account_into_pool()?;
    cursor_account::xubei_seamless_switch_account(&account.id, false)?;
    if let Err(e) = cursor_account::arm_auto_switch_after_manual_success() {
        logger::log_warn(&format!("[Xubei Switch] 武装自动换号失败(不阻断): {e}"));
    }
    Ok(account)
}

/// 对齐原版「换号 / 获取账号」：`api_client.switch` + `apply_account`。
/// 即云端拉号并写入 Cursor 无感通道；不再只从空池轮换（那不是原版按钮语义）。
///
/// 0024：本函数是 `pull_and_xubei_seamless_switch` 的**包装** —— 无感开启
/// （`ensure_seamless_enabled_for_switch`）与成功后武装（`arm_auto_switch_after_manual_success`）
/// 的接线统一在内部 `pull_and_xubei_seamless_switch` 里唯一保留，本函数不得再调用，
/// 否则失败路径/成功路径都会把武装逻辑跑两次。
pub fn switch_pool_account_via_xubei() -> Result<CursorAccount, String> {
    logger::log_info("[Xubei Switch] 对齐原版换号：云端 /api/v1/switch + apply");
    let account = pull_and_xubei_seamless_switch()?;
    Ok(account)
}

/// 云端拉号：只落盘进总控池，不写 Cursor、不碰续杯无感通道。
///
/// 无参入口保留向后兼容（xubei_pull_n / pull_and_xubei_seamless_switch），
/// 默认 source 标签为 `xubei_switch`。
pub fn pull_account_into_pool() -> Result<CursorAccount, String> {
    pull_account_into_pool_from("xubei_switch")
}

/// 带来源标签的云端拉号：source_tag 仅用于审计日志与 cursor_auth_raw 溯源，
/// 不改变拉号链路本身。手动 / 批量 / nirvana 各入口共用这一条链路。
/// 单次 switch 请求（ping 同步时钟 + 加密 + 签名），返回解密响应与真实 HTTP 状态码。
fn switch_request(ctx: &XubeiAuthContext) -> Result<(Value, u16), String> {
    let app_version = resolve_app_version();
    let ping_url = format!("{}/api/v1/ping?version={}", ctx.base_url, app_version);
    let (ping, mut server_time) = http_get_json(&ping_url)?;
    if let Some(st) = ping.get("server_time").and_then(|v| v.as_i64()) {
        server_time = Some(st);
    }
    let plain = json!({
        "device_code": ctx.device_code,
        "force_takeover": false,
    });
    let body = encrypt_json_body(&plain)?;
    let path = "/api/v1/switch";
    let headers = sign_headers("POST", path, &body, server_time, &ctx.client_key)?;
    let url = format!("{}{}", ctx.base_url, path);
    let (resp, status, _server_time) =
        http_post_json_status(&url, path, &body, &headers, Some(&ctx.token))?;
    Ok((resp, status))
}

pub fn pull_account_into_pool_from(source_tag: &str) -> Result<CursorAccount, String> {
    let mut ctx = load_auth_context()?;
    let device_preview: String = ctx.device_code.chars().take(8).collect();
    let token_present = !ctx.token.is_empty();
    logger::log_info(&format!(
        "[Xubei Pull] 开始拉号: source={}, base={}, device_code={}…, token_present={}",
        source_tag, ctx.base_url, device_preview, token_present
    ));

    let (mut resp, mut status) = switch_request(&ctx)?;

    // 401：用本机记住的凭证自动重登一次，然后仅重试一次。
    if status == 401 {
        logger::log_warn("[Xubei Pull] 收到 HTTP 401（请先登录），尝试用本机记住的凭证重登一次");
        match relogin_from_saved(false) {
            Ok((token, _username)) => {
                ctx.token = token;
                let (retry_resp, retry_status) = switch_request(&ctx)?;
                resp = retry_resp;
                status = retry_status;
            }
            Err(e) => {
                let detail = resp
                    .get("message")
                    .or_else(|| resp.get("detail"))
                    .and_then(|v| v.as_str())
                    .unwrap_or("请先登录");
                return Err(format!("HTTP 401 {detail}；自动重登失败: {e}"));
            }
        }
    }

    if !(200..300).contains(&status) {
        let msg = resp
            .get("message")
            .or_else(|| resp.get("detail"))
            .and_then(|v| v.as_str())
            .map(|s| s.to_string())
            .or_else(|| resp.get("raw").and_then(|v| v.as_str()).map(|s| s.to_string()))
            .unwrap_or_else(|| format!("HTTP {status}"));
        return Err(msg);
    }

    if resp.get("success") == Some(&Value::Bool(false)) {
        let msg = resp
            .get("message")
            .and_then(|v| v.as_str())
            .unwrap_or("拉号失败");
        let pool_guard = resp
            .get("pool_guard")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        let code = resp.get("code").and_then(|v| v.as_i64()).unwrap_or(-1);
        eprintln!(
            "[Xubei Pull·响应 success=false] http_status={} code={} pool_guard={} device={}… msg={}",
            status, code, pool_guard, device_preview, msg
        );
        return Err(msg.to_string());
    }

    let (email, access_token, refresh_token) = extract_account_from_switch_response(&resp)?;

    // 全字段：把服务端返回的整个解密响应原样存进 cursor_auth_raw，不再只挑
    // from_pool/provider_id/log_id；任何额外字段都保留，避免字段丢失。
    let data_for_fields = if resp.get("data").map(|d| d.is_object()).unwrap_or(false) {
        resp.get("data").unwrap()
    } else {
        &resp
    };
    let membership_type = data_for_fields
        .get("membership_type")
        .or_else(|| data_for_fields.get("membershipType"))
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());
    let subscription_status = data_for_fields
        .get("subscription_status")
        .or_else(|| data_for_fields.get("subscriptionStatus"))
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());
    let sign_up_type = data_for_fields
        .get("sign_up_type")
        .or_else(|| data_for_fields.get("signUpType"))
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());

    let payload = CursorImportPayload {
        email: email.clone(),
        auth_id: None,
        name: None,
        access_token,
        refresh_token,
        membership_type,
        subscription_status,
        sign_up_type,
        cursor_auth_raw: Some(json!({
            "source": source_tag,
            "server_response": resp.clone(),
        })),
        cursor_usage_raw: None,
        status: None,
        status_reason: None,
    };

    let mut account = cursor_account::upsert_import_payload(payload)?;
    // 打标签方便筛选；失败不阻断
    let mut tags = account.tags.clone().unwrap_or_default();
    if !tags.iter().any(|t| t == PULL_TAG) {
        tags.push(PULL_TAG.to_string());
        match cursor_account::update_account_tags(&account.id, tags) {
            Ok(updated) => account = updated,
            Err(e) => logger::log_warn(&format!("[Xubei Pull] 打标签失败: {e}")),
        }
    }

    logger::log_info(&format!(
        "[Xubei Pull] 拉号成功并已进池: source={}, id={}, email={}",
        source_tag, account.id, account.email
    ));
    Ok(account)
}

/// 卡密激活：向续杯云端提交卡密 + device_code，激活本设备使用权。
/// 对齐续杯管家 UI「激活卡密」/「请输入卡密」。
pub fn activate_card_key(card_key: &str) -> Result<Value, String> {
    let ctx = load_auth_context()?;
    let card_key = card_key.trim();
    if card_key.is_empty() {
        return Err("卡密不能为空".into());
    }
    logger::log_info(&format!(
        "[Xubei CardKey] 激活卡密: base={}, key={}…",
        ctx.base_url,
        &card_key[..card_key.len().min(6)]
    ));

    let app_version = resolve_app_version();
    let ping_url = format!("{}/api/v1/ping?version={}", ctx.base_url, app_version);
    let (ping, mut server_time) = http_get_json(&ping_url)?;
    if let Some(st) = ping.get("server_time").and_then(|v| v.as_i64()) {
        server_time = Some(st);
    }

    let plain = json!({
        "card_key": card_key,
        "device_code": ctx.device_code,
    });
    let body = encrypt_json_body(&plain)?;
    // 原版：POST /api/v1/cards/activate
    let path = "/api/v1/cards/activate";
    let headers = sign_headers("POST", path, &body, server_time, &ctx.client_key)?;
    let url = format!("{}{}", ctx.base_url, path);
    let (resp, _) = http_post_json(&url, path, &body, &headers, &ctx.token)?;

    if resp.get("success") == Some(&Value::Bool(false)) {
        let msg = resp
            .get("message")
            .and_then(|v| v.as_str())
            .unwrap_or("卡密激活失败");
        return Err(msg.to_string());
    }

    // 持久化激活状态到本地
    let dir = assistant_dir()?;
    let activation_path = dir.join("card_activation.json");
    let activation_doc = json!({
        "card_key": card_key,
        "activated_at": SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0),
        "device_code": ctx.device_code,
        "server_response": resp,
    });
    if let Ok(body) = serde_json::to_string_pretty(&activation_doc) {
        let _ = crate::modules::atomic_write::write_string_atomic(&activation_path, &body);
    }

    logger::log_info(&format!("[Xubei CardKey] 卡密激活成功: key={}…", &card_key[..card_key.len().min(6)]));
    Ok(resp)
}

/// 查授权：对齐原版 GET /api/v1/license?device_code=…
pub fn verify_card_key() -> Result<Value, String> {
    let ctx = load_auth_context()?;
    let app_version = resolve_app_version();
    let ping_url = format!("{}/api/v1/ping?version={}", ctx.base_url, app_version);
    let (ping, mut server_time) = http_get_json(&ping_url)?;
    if let Some(st) = ping.get("server_time").and_then(|v| v.as_i64()) {
        server_time = Some(st);
    }

    let q = format!("device_code={}", urlencoding_simple(&ctx.device_code));
    let path = format!("/api/v1/license?{q}");
    let url = format!("{}{}", ctx.base_url, path);
    logger::log_info(&format!(
        "[Xubei License] 查询授权: base={}, device={}…",
        ctx.base_url,
        &ctx.device_code[..ctx.device_code.len().min(8)]
    ));
    let (resp, _) = http_get_json_auth(&url, &path, server_time, &ctx.client_key, &ctx.token)?;

    // 顺带刷新本地缓存（不替代云端结论）
    let dir = assistant_dir()?;
    let activation_path = dir.join("card_activation.json");
    let cache = json!({
        "queried_at": SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0),
        "device_code": ctx.device_code,
        "license": resp,
    });
    if let Ok(body) = serde_json::to_string_pretty(&cache) {
        let _ = crate::modules::atomic_write::write_string_atomic(&activation_path, &body);
    }

    let mut out = resp.clone();
    let activated = resp
        .pointer("/license/valid")
        .and_then(|v| v.as_bool())
        .or_else(|| {
            resp.pointer("/user/license_valid")
                .and_then(|v| v.as_bool())
        })
        .unwrap_or_else(|| resp.get("success") == Some(&Value::Bool(true)));
    if let Some(obj) = out.as_object_mut() {
        obj.insert("activated".into(), json!(activated));
        if !obj.contains_key("message") {
            obj.insert(
                "message".into(),
                json!(if activated {
                    "license valid"
                } else {
                    "license invalid or inactive"
                }),
            );
        }
    }
    Ok(out)
}

fn urlencoding_simple(s: &str) -> String {
    let mut out = String::with_capacity(s.len() * 3);
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char);
            }
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// 修改密码：POST /api/v1/auth/change-password。
pub fn change_xubei_password(old_password: &str, new_password: &str) -> Result<Value, String> {
    let ctx = load_auth_context()?;
    logger::log_info(&format!(
        "[Xubei Password] 修改密码: base={}, user=…{}",
        ctx.base_url,
        &ctx.token[ctx.token.len().saturating_sub(6)..]
    ));

    let app_version = resolve_app_version();
    let ping_url = format!("{}/api/v1/ping?version={}", ctx.base_url, app_version);
    let (ping, mut server_time) = http_get_json(&ping_url)?;
    if let Some(st) = ping.get("server_time").and_then(|v| v.as_i64()) {
        server_time = Some(st);
    }

    let plain = json!({
        "old_password": old_password,
        "new_password": new_password,
    });
    let body = encrypt_json_body(&plain)?;
    let path = "/api/v1/auth/change-password";
    let headers = sign_headers("POST", path, &body, server_time, &ctx.client_key)?;
    let url = format!("{}{}", ctx.base_url, path);
    let (resp, _) = http_post_json(&url, path, &body, &headers, &ctx.token)?;

    if resp.get("success") == Some(&Value::Bool(false)) && resp.get("ok") != Some(&Value::Bool(true)) {
        let msg = resp
            .get("message")
            .or_else(|| resp.get("detail"))
            .and_then(|v| v.as_str())
            .unwrap_or("修改密码失败");
        return Err(msg.to_string());
    }

    logger::log_info("[Xubei Password] 密码修改成功");
    Ok(resp)
}

/// 退出登录：对齐原版 — 清空 auth.json 的 token（保留其它字段），不断开云端会话协议。
pub fn logout_xubei() -> Result<Value, String> {
    let dir = assistant_dir()?;
    let auth_path = dir.join("auth.json");
    if auth_path.exists() {
        let backup_path = dir.join("auth.json.bak");
        let content = fs::read_to_string(&auth_path)
            .map_err(|e| format!("读 auth.json 失败: {e}"))?;
        let _ = fs::write(&backup_path, &content);
        let mut auth: Value = serde_json::from_str(&content)
            .map_err(|e| format!("解析 auth.json 失败: {e}"))?;
        if let Some(obj) = auth.as_object_mut() {
            obj.insert("token".into(), json!(""));
        }
        let body = serde_json::to_string_pretty(&auth)
            .map_err(|e| format!("序列化 auth.json 失败: {e}"))?;
        crate::modules::atomic_write::write_string_atomic(&auth_path, &body)
            .map_err(|e| format!("写 auth.json 失败: {e}"))?;
    }
    logger::log_info("[Xubei Logout] 已清空本地 auth.json token");
    Ok(json!({
        "success": true,
        "message": "已退出登录",
        "auth_exists": auth_path.exists(),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_encrypt_decrypt() {
        let v = json!({"device_code":"abc","force_takeover":false});
        let body = encrypt_json_body(&v).unwrap();
        let wrapper: Value = serde_json::from_str(&body).unwrap();
        let back = decrypt_json_payload(&wrapper).unwrap();
        assert_eq!(back["device_code"], "abc");
    }

    #[test]
    fn extract_flat_response() {
        let resp = json!({
            "success": true,
            "email": "a@b.com",
            "token": "tok",
            "refresh_token": "ref"
        });
        let (e, t, r) = extract_account_from_switch_response(&resp).unwrap();
        assert_eq!(e, "a@b.com");
        assert_eq!(t, "tok");
        assert_eq!(r.as_deref(), Some("ref"));
    }

    // ---- WP-5 / D4：推荐版本必须有可追溯来源，不得是无来源硬编码 ----

    #[test]
    fn wp5_recommended_version_has_traceable_source() {
        let (version, source) = recommended_app_version();
        assert!(!version.trim().is_empty(), "版本号不得为空");
        // 无论来源是哪一层，都必须明确标注，禁止「凭空一个数字」。
        assert!(matches!(
            source,
            AppVersionSource::LocalXubeiInstall | AppVersionSource::DefaultConstant
        ));
        if source == AppVersionSource::DefaultConstant {
            assert_eq!(version, DEFAULT_APP_VERSION);
        }
    }

    #[test]
    fn wp5_resolve_app_version_matches_recommended() {
        // 协议签名用的版本与 UI 展示的推荐版本必须同源，否则会出现「显示 A、实际发 B」。
        assert_eq!(resolve_app_version(), recommended_app_version().0);
    }
}
