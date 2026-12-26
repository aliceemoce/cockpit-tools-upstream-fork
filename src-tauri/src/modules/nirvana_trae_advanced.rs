// nirvana_trae_advanced.rs — Trae 高级模块
// 移植自 main_restored.js: 29200-31347
// AES-128-CBC 加密/解密, 版本检测, 区域映射, 进程管理, 回滚备份, 切号, 额度查询, OAuth 刷新

use serde_json::{json, Value};
use sha2::{Sha256, Sha512, Digest};
use std::path::{Path, PathBuf};
use std::fs;
use tracing::{info, warn, error};
use uuid::Uuid;

// ============================================================================
// AES-128-CBC 加密/解密 (wt / Oo 函数, main_restored.js 29413-29450)
// ============================================================================

// 混淆常量 (Ey, Ty, $y)
const EY_BYTES: [u8; 64] = [
    82, 9, 106, 213, 48, 54, 165, 56, 191, 64, 163, 158, 129, 243, 215, 251,
    124, 227, 57, 130, 155, 47, 255, 135, 52, 142, 67, 68, 196, 222, 233, 203,
    84, 123, 148, 50, 166, 194, 35, 61, 238, 76, 149, 11, 66, 250, 195, 78,
    8, 46, 161, 102, 40, 217, 36, 178, 118, 91, 162, 73, 109, 139, 209, 37,
];
const TY_BYTES: [u8; 64] = [
    31, 221, 168, 51, 136, 7, 199, 49, 177, 18, 16, 89, 39, 128, 236, 95,
    96, 81, 127, 169, 25, 181, 74, 13, 45, 229, 122, 159, 147, 201, 156, 239,
    160, 224, 59, 77, 174, 42, 245, 176, 200, 235, 187, 60, 131, 83, 153, 97,
    23, 43, 4, 126, 186, 119, 214, 38, 225, 105, 20, 99, 85, 33, 12, 125,
];
const MAGIC_BYTES: [u8; 6] = [116, 99, 5, 16, 0, 0];
const AES_KEY_LEN: usize = 32;
const MAGIC_LEN: usize = 6;

/// SHA-512 摘要 (zs 函数)
fn sha512_digest(data: &[u8]) -> Vec<u8> {
    let mut hasher = Sha512::new();
    hasher.update(data);
    hasher.finalize().to_vec()
}

/// 从 salt 派生 AES key + IV (Ll 函数)
fn derive_aes_key(salt: &[u8]) -> ([u8; 16], [u8; 16]) {
    let hashed = sha512_digest(salt);
    let mut xored = [0u8; 64];
    for i in 0..64 {
        xored[i] = EY_BYTES[i] ^ TY_BYTES[i];
    }
    let combined = sha512_digest(&[hashed.as_slice(), &xored].concat());
    let mut aes_key = [0u8; 16];
    let mut iv = [0u8; 16];
    aes_key.copy_from_slice(&combined[0..16]);
    iv.copy_from_slice(&combined[16..32]);
    (aes_key, iv)
}

/// AES-128-CBC 加密 (wt 函数) — 返回 base64 字符串
pub fn trae_encrypt(plaintext: &str) -> String {
    use aes::cipher::{block_padding::Pkcs7, BlockEncryptMut, KeyIvInit};
    type Aes128CbcEnc = cbc::Encryptor<aes::Aes128>;

    let data = plaintext.as_bytes();
    let salt: Vec<u8> = (0..AES_KEY_LEN).map(|_| rand::random::<u8>()).collect();
    let (aes_key, iv) = derive_aes_key(&salt);
    let data_hash = sha512_digest(data);

    // 拼接 hash(64 bytes) + plaintext
    let mut plain = Vec::with_capacity(64 + data.len());
    plain.extend_from_slice(&data_hash);
    plain.extend_from_slice(data);

    let cipher = Aes128CbcEnc::new(&aes_key.into(), &iv.into());
    let msg_len = plain.len();
    let pad_len = 16 - (msg_len % 16);
    plain.resize(msg_len + pad_len, 0);
    let encrypted = cipher.encrypt_padded_mut::<Pkcs7>(&mut plain, msg_len)
        .expect("AES padding failed")
        .to_vec();

    // magic + salt + encrypted → base64
    let mut result = Vec::with_capacity(MAGIC_LEN + AES_KEY_LEN + encrypted.len());
    result.extend_from_slice(&MAGIC_BYTES);
    result.extend_from_slice(&salt);
    result.extend_from_slice(&encrypted);
    base64::Engine::encode(&base64::engine::general_purpose::STANDARD, &result)
}

/// AES-128-CBC 解密 (Oo 函数) — 输入 base64 字符串
pub fn trae_decrypt(encoded: &str) -> Result<String, String> {
    use aes::cipher::{block_padding::Pkcs7, BlockDecryptMut, KeyIvInit};
    type Aes128CbcDec = cbc::Decryptor<aes::Aes128>;

    let raw = base64::Engine::decode(&base64::engine::general_purpose::STANDARD, encoded)
        .map_err(|e| format!("base64 解码失败: {e}"))?;

    if raw.len() < MAGIC_LEN + AES_KEY_LEN {
        return Err(format!("blob 太短: {}", raw.len()));
    }
    if raw[0] != 116 || raw[1] != 99 {
        return Err(format!("magic 不匹配: {:02x}{:02x}", raw[0], raw[1]));
    }

    let salt = &raw[MAGIC_LEN..MAGIC_LEN + AES_KEY_LEN];
    let ciphertext = &raw[MAGIC_LEN + AES_KEY_LEN..];
    let (aes_key, iv) = derive_aes_key(salt);

    let cipher = Aes128CbcDec::new(&aes_key.into(), &iv.into());
    let mut ct_buf = ciphertext.to_vec();
    let decrypted = cipher.decrypt_padded_mut::<Pkcs7>(&mut ct_buf)
        .map_err(|e| format!("AES 解密失败: {e}"))?;

    if decrypted.len() < 64 {
        return Err(format!("解密后太短: {}", decrypted.len()));
    }

    let stored_hash = &decrypted[0..64];
    let plaintext_bytes = &decrypted[64..];
    let computed_hash = sha512_digest(plaintext_bytes);

    if stored_hash != computed_hash.as_slice() {
        return Err("HMAC 校验失败".to_string());
    }

    String::from_utf8(plaintext_bytes.to_vec()).map_err(|e| format!("UTF-8 转换失败: {e}"))
}

// ============================================================================
// Trae 版本检测 (Nl 函数, main_restored.js 29469-29542)
// ============================================================================

const CN_KEYWORDS: &[&str] = &["cn", "mainland", "国内", "中国", "china"];

const INTERNATIONAL_APP_NAME: &str = "trae";
const INTERNATIONAL_BUNDLE_ID: &str = "com.trae.app";
const INTERNATIONAL_USER_MODEL_ID: &str = "ByteDance.Trae";

#[derive(Debug, Clone)]
pub struct TraeEditionResult {
    pub edition: String,  // "cn", "international", "unknown"
    pub reason: String,
    pub fields: Option<TraeProductFields>,
}

#[derive(Debug, Clone, Default)]
pub struct TraeProductFields {
    pub application_name: String,
    pub name_long: String,
    pub url_protocol: String,
    pub darwin_bundle_id: String,
    pub win32_app_model_id: String,
    pub win32_dir_name: String,
}

/// 检测 Trae 安装版本是国内版还是国际版
pub fn detect_trae_edition(exe_path: &str) -> TraeEditionResult {
    let path = Path::new(exe_path);
    if !path.exists() {
        return TraeEditionResult {
            edition: "unknown".into(),
            reason: "exe 路径不存在".into(),
            fields: None,
        };
    }

    // 查找 product.json
    let dir = path.parent().unwrap_or(Path::new(""));
    let product_json_path = {
        let candidates = [
            dir.join("resources").join("app").join("product.json"),
            dir.join("..").join("Resources").join("app").join("product.json"),
        ];
        candidates.iter().find(|p| p.exists()).cloned()
    };

    let product_json_path = match product_json_path {
        Some(p) => p,
        None => return TraeEditionResult {
            edition: "unknown".into(),
            reason: "未找到 product.json (路径异常)".into(),
            fields: None,
        },
    };

    let json_str = match fs::read_to_string(&product_json_path) {
        Ok(s) => s,
        Err(e) => return TraeEditionResult {
            edition: "unknown".into(),
            reason: format!("product.json 解析失败: {e}"),
            fields: None,
        },
    };

    let parsed: Value = match serde_json::from_str(&json_str) {
        Ok(v) => v,
        Err(e) => return TraeEditionResult {
            edition: "unknown".into(),
            reason: format!("product.json 解析失败: {e}"),
            fields: None,
        },
    };

    let fields = TraeProductFields {
        application_name: parsed["applicationName"].as_str().unwrap_or("").to_lowercase(),
        name_long: parsed["nameLong"].as_str().unwrap_or("").to_string(),
        url_protocol: parsed["urlProtocol"].as_str().unwrap_or("").to_lowercase(),
        darwin_bundle_id: parsed["darwinBundleIdentifier"].as_str().unwrap_or("").to_lowercase(),
        win32_app_model_id: parsed["win32AppUserModelId"].as_str().unwrap_or("").to_string(),
        win32_dir_name: parsed["win32DirName"].as_str().unwrap_or("").to_string(),
    };

    let combined = format!(
        "{} | {} | {} | {} | {} | {}",
        fields.application_name, fields.url_protocol, fields.darwin_bundle_id,
        fields.name_long, fields.win32_dir_name, fields.win32_app_model_id.to_lowercase()
    );

    // 检查国内版关键字
    for kw in CN_KEYWORDS {
        if combined.to_lowercase().contains(&kw.to_lowercase()) {
            return TraeEditionResult {
                edition: "cn".into(),
                reason: format!("product.json 含国内版标识 \"{kw}\" (在 {}...)", &combined[..combined.len().min(100)]),
                fields: Some(fields),
            };
        }
    }

    // 检查安装目录名
    let dir_name = dir.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
    for kw in CN_KEYWORDS {
        if dir_name.contains(&kw.to_lowercase()) {
            return TraeEditionResult {
                edition: "cn".into(),
                reason: format!("安装目录名含国内版标识 \"{kw}\" (目录: {dir_name})"),
                fields: Some(fields),
            };
        }
    }

    // 检查国际版
    if fields.application_name == INTERNATIONAL_APP_NAME
        && fields.win32_app_model_id == INTERNATIONAL_USER_MODEL_ID
    {
        return TraeEditionResult {
            edition: "international".into(),
            reason: "国际版关键字段全部命中".into(),
            fields: Some(fields),
        };
    }
    if fields.darwin_bundle_id == INTERNATIONAL_BUNDLE_ID {
        return TraeEditionResult {
            edition: "international".into(),
            reason: "darwin bundle id 命中国际版".into(),
            fields: Some(fields),
        };
    }

    TraeEditionResult {
        edition: "unknown".into(),
        reason: format!("product.json 字段未明确匹配国际版/国内版 (applicationName={})", fields.application_name),
        fields: Some(fields),
    }
}

// ============================================================================
// 区域映射 (Kl 函数, main_restored.js 29718-29743)
// ============================================================================

#[derive(Debug, Clone)]
pub struct TraeRegionMapping {
    pub user_region: String,
    pub user_tag: String,
    pub store_region: String,
    pub store_country_code: String,
}

/// 将 region 字符串映射为 Trae 内部区域标识
pub fn map_trae_region(region: &str) -> TraeRegionMapping {
    let r = region.to_lowercase();
    if r.contains("us-east") || r.contains("us_east") || r == "us" || r.contains("usttp") || r == "ttp" {
        TraeRegionMapping {
            user_region: "US".into(),
            user_tag: "usttp".into(),
            store_region: "USTTP".into(),
            store_country_code: "us".into(),
        }
    } else if r.contains("singapore") || r == "sg" || r.contains("sg-central") {
        TraeRegionMapping {
            user_region: "SG".into(),
            user_tag: "row".into(),
            store_region: "SG".into(),
            store_country_code: "sg".into(),
        }
    } else if r == "cn" || r.contains("china") {
        TraeRegionMapping {
            user_region: "CN".into(),
            user_tag: "cn".into(),
            store_region: "CN".into(),
            store_country_code: "cn".into(),
        }
    } else {
        let upper = if region.is_empty() { "SG".to_string() } else { region.to_uppercase() };
        TraeRegionMapping {
            user_region: upper.clone(),
            user_tag: "row".into(),
            store_region: upper,
            store_country_code: "us".into(),
        }
    }
}

// ============================================================================
// 辅助函数
// ============================================================================

/// SHA-256 hex (ql 函数)
pub fn trae_sha256_hex(input: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(input.as_bytes());
    format!("{:x}", hasher.finalize())[..64].to_string()
}

/// 生成大写 UUID 格式 SQM ID (zl 函数)
pub fn trae_generate_sqm_id() -> String {
    format!("{{{}}}", Uuid::new_v4().to_string().to_uppercase())
}

/// 从 JWT token 解析过期时间 (Pa 函数)
pub fn parse_jwt_expiry(token: &str) -> Option<String> {
    let parts: Vec<&str> = token.split('.').collect();
    if parts.len() < 2 { return None; }
    let payload = parts[1].replace('-', "+").replace('_', "/");
    let padded = format!("{payload}{}", "=".repeat((4 - payload.len() % 4) % 4));
    let decoded = base64::Engine::decode(&base64::engine::general_purpose::STANDARD, &padded).ok()?;
    let json_str = String::from_utf8(decoded).ok()?;
    let parsed: Value = serde_json::from_str(&json_str).ok()?;
    let exp = parsed["exp"].as_f64()?;
    if exp > 0.0 {
        Some(chrono::DateTime::from_timestamp(exp as i64, 0)
            .map(|dt| dt.to_rfc3339())?)
    } else {
        None
    }
}

/// 从 JWT 解析 data.source (Fs 函数)
pub fn parse_jwt_source(token: &str) -> String {
    let parts: Vec<&str> = token.split('.').collect();
    if parts.len() < 2 { return String::new(); }
    let payload = parts[1].replace('-', "+").replace('_', "/");
    let padded = format!("{payload}{}", "=".repeat((4 - payload.len() % 4) % 4));
    if let Ok(decoded) = base64::Engine::decode(&base64::engine::general_purpose::STANDARD, &padded) {
        if let Ok(json_str) = String::from_utf8(decoded) {
            if let Ok(parsed) = serde_json::from_str::<Value>(&json_str) {
                return parsed["data"]["source"].as_str().unwrap_or("").to_string();
            }
        }
    }
    String::new()
}

/// 从 JWT 解析 data.id ($a 函数)
pub fn parse_jwt_data_id(token: &str) -> String {
    let parts: Vec<&str> = token.split('.').collect();
    if parts.len() < 2 { return String::new(); }
    let payload = parts[1].replace('-', "+").replace('_', "/");
    let padded = format!("{payload}{}", "=".repeat((4 - payload.len() % 4) % 4));
    if let Ok(decoded) = base64::Engine::decode(&base64::engine::general_purpose::STANDARD, &padded) {
        if let Ok(json_str) = String::from_utf8(decoded) {
            if let Ok(parsed) = serde_json::from_str::<Value>(&json_str) {
                return parsed["data"]["id"].as_str().unwrap_or("").to_string();
            }
        }
    }
    String::new()
}

/// 安全解析 ISO 时间字符串
fn safe_parse_iso_time(s: Option<&str>) -> Option<String> {
    let s = s?;
    if s.is_empty() { return None; }
    chrono::DateTime::parse_from_rfc3339(s).ok().map(|dt| dt.to_rfc3339())
}

/// 从毫秒时间戳转 ISO 字符串 (Ta 函数)
fn timestamp_to_iso(ms: Option<f64>) -> Option<String> {
    let ms = ms?;
    if !ms.is_finite() || ms <= 0.0 { return None; }
    chrono::DateTime::from_timestamp((ms / 1000.0) as i64, 0)
        .map(|dt| dt.to_rfc3339())
}

// ============================================================================
// Trae 数据目录 (dn 函数)
// ============================================================================

/// 获取 Trae 数据目录路径
pub fn trae_data_dir() -> PathBuf {
    if cfg!(target_os = "windows") {
        let appdata = std::env::var("APPDATA").unwrap_or_default();
        PathBuf::from(appdata).join("Trae")
    } else if cfg!(target_os = "macos") {
        dirs::home_dir().unwrap_or_default()
            .join("Library").join("Application Support").join("Trae")
    } else {
        dirs::home_dir().unwrap_or_default()
            .join(".config").join("Trae")
    }
}

// ============================================================================
// Trae 进程管理 (pt / Bl / Ky 函数)
// ============================================================================

/// 检测 Trae 是否在运行 (pt 函数)
pub async fn is_trae_running() -> bool {
    if cfg!(target_os = "windows") {
        tokio::process::Command::new("cmd")
            .args(["/C", "tasklist /FI \"IMAGENAME eq Trae.exe\" /NH"])
            .creation_flags(0x08000000)
            .output().await.ok()
            .map(|o| String::from_utf8_lossy(&o.stdout).to_lowercase().contains("trae.exe"))
            .unwrap_or(false)
    } else if cfg!(target_os = "macos") {
        tokio::process::Command::new("pgrep")
            .args(["-f", "Trae.app/Contents/MacOS"])
            .output().await.ok()
            .map(|o| o.status.success())
            .unwrap_or(false)
    } else {
        tokio::process::Command::new("pgrep")
            .args(["-f", "trae"])
            .output().await.ok()
            .map(|o| o.status.success())
            .unwrap_or(false)
    }
}

/// 关闭 Trae 进程 (Bl 函数)
pub async fn close_trae() -> Result<(), String> {
    if !is_trae_running().await {
        info!("Trae 未运行，无需关闭");
        return Ok(());
    }

    info!("正在关闭 Trae 进程...");

    if cfg!(target_os = "windows") {
        let _ = tokio::process::Command::new("cmd")
            .args(["/C", "taskkill /IM Trae.exe"])
            .creation_flags(0x08000000)
            .output().await;
        tokio::time::sleep(std::time::Duration::from_secs(1)).await;

        if is_trae_running().await {
            let _ = tokio::process::Command::new("cmd")
                .args(["/C", "taskkill /F /IM Trae.exe"])
                .creation_flags(0x08000000)
                .output().await;
        }

        let start = std::time::Instant::now();
        while is_trae_running().await && start.elapsed() < std::time::Duration::from_secs(5) {
            tokio::time::sleep(std::time::Duration::from_millis(500)).await;
        }
        if is_trae_running().await {
            return Err("无法完全关闭 Trae，请手动关闭后重试".into());
        }
        tokio::time::sleep(std::time::Duration::from_millis(1500)).await;
    } else if cfg!(target_os = "macos") {
        let _ = tokio::process::Command::new("osascript")
            .args(["-e", "tell application \"Trae\" to quit"])
            .output().await;
        tokio::time::sleep(std::time::Duration::from_millis(1500)).await;
        if is_trae_running().await {
            let _ = tokio::process::Command::new("pkill")
                .args(["-9", "-f", "Trae.app/Contents/MacOS"])
                .output().await;
            tokio::time::sleep(std::time::Duration::from_secs(1)).await;
        }
        if is_trae_running().await {
            return Err("无法关闭 Trae，请手动关闭后重试".into());
        }
    } else {
        let _ = tokio::process::Command::new("pkill")
            .args(["-9", "-f", "trae"])
            .output().await;
        tokio::time::sleep(std::time::Duration::from_secs(1)).await;
    }

    info!("Trae 已关闭");
    Ok(())
}

/// 启动 Trae (Ky 函数)
pub async fn start_trae(trae_path: Option<&str>) -> Result<String, String> {
    let exe = if let Some(p) = trae_path {
        p.to_string()
    } else {
        // 尝试从 PATH 查找
        "Trae.exe".to_string()
    };

    if cfg!(target_os = "windows") {
        if !Path::new(&exe).exists() {
            return Err("未找到 Trae.exe 路径".into());
        }
        tokio::process::Command::new("explorer.exe")
            .arg(&exe)
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn().map_err(|e| format!("启动失败: {e}"))?;
        Ok(format!("已启动 Trae: {exe}"))
    } else if cfg!(target_os = "macos") {
        if exe.ends_with(".app") {
            tokio::process::Command::new("open")
                .args(["-n", &exe])
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .spawn().map_err(|e| format!("启动失败: {e}"))?;
        } else {
            tokio::process::Command::new("open")
                .args(["-n", "-a", "Trae"])
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .spawn().map_err(|e| format!("启动失败: {e}"))?;
        }
        Ok(format!("已启动 Trae: {exe}"))
    } else {
        tokio::process::Command::new("trae")
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn().map_err(|e| format!("启动失败: {e}"))?;
        Ok("已启动 Trae".into())
    }
}

// ============================================================================
// Trae 回滚备份 (Hy/Gy/Jy/Vy 函数)
// ============================================================================

const BACKUP_ITEMS: &[&str] = &[
    "machineid",
    "User/globalStorage/storage.json",
    "User/globalStorage/state.vscdb",
    "User/globalStorage/state.vscdb.backup",
    "Local State",
    "Local Storage/leveldb",
    "Partitions/trae-webview/Local Storage/leveldb",
    "Network/Cookies",
    "Network/Cookies-journal",
    "aha",
    "ahanet",
];
const BACKUP_PREFIX: &str = ".switch_backup_";

/// 创建回滚备份 (Hy 函数)
pub fn create_rollback_backup(data_dir: &Path, log: &mut Vec<String>) -> Option<String> {
    let ts = chrono::Utc::now().timestamp_millis();
    let backup_dir = data_dir.join(format!("{BACKUP_PREFIX}{ts}"));
    fs::create_dir_all(&backup_dir).ok()?;

    let mut count = 0;
    for item in BACKUP_ITEMS {
        let src = data_dir.join(item);
        if !src.exists() { continue; }
        let dst = backup_dir.join(item);
        if let Some(parent) = dst.parent() {
            let _ = fs::create_dir_all(parent);
        }
        if src.is_dir() {
            if copy_dir_recursive(&src, &dst).is_ok() { count += 1; }
        } else {
            if fs::copy(&src, &dst).is_ok() { count += 1; }
        }
    }
    let msg = format!("✓ rollback 备份: {count} 项 → {}", backup_dir.file_name().unwrap_or_default().to_string_lossy());
    log.push(msg.clone());
    info!("{}", msg);
    Some(backup_dir.to_string_lossy().to_string())
}

/// 从备份恢复 (Gy 函数)
pub fn restore_rollback_backup(backup_dir: &str, data_dir: &Path, log: &mut Vec<String>) {
    let backup_path = Path::new(backup_dir);
    if !backup_path.exists() {
        log.push(format!("rollback: backup 目录不存在 {backup_dir}, 跳过"));
        return;
    }
    let mut count = 0;
    for item in BACKUP_ITEMS {
        let src = backup_path.join(item);
        if !src.exists() { continue; }
        let dst = data_dir.join(item);
        // 先删除目标
        if dst.exists() {
            if dst.is_dir() { let _ = fs::remove_dir_all(&dst); }
            else { let _ = fs::remove_file(&dst); }
        }
        if let Some(parent) = dst.parent() {
            let _ = fs::create_dir_all(parent);
        }
        if src.is_dir() {
            if copy_dir_recursive(&src, &dst).is_ok() { count += 1; }
        } else {
            if fs::copy(&src, &dst).is_ok() { count += 1; }
        }
    }
    log.push(format!("✓ rollback: 已恢复 {count} 项 (从 {})", Path::new(backup_dir).file_name().unwrap_or_default().to_string_lossy()));
    let _ = fs::remove_dir_all(backup_dir);
}

/// 清理过期备份 (Vy 函数)
pub fn cleanup_old_backups(data_dir: &Path, log: &mut Vec<String>) {
    let ttl_ms = 60 * 60 * 1000; // 1 小时
    if let Ok(entries) = fs::read_dir(data_dir) {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            if !name.starts_with(BACKUP_PREFIX) { continue; }
            let ts_str = &name[BACKUP_PREFIX.len()..];
            if let Ok(ts) = ts_str.parse::<i64>() {
                if chrono::Utc::now().timestamp_millis() - ts >= ttl_ms {
                    let _ = fs::remove_dir_all(entry.path());
                    log.push(format!("清掉遗留 backup: {name}"));
                }
            }
        }
    }
}

/// 清理备份目录 (Jy 函数)
pub fn cleanup_backup_dir(backup_dir: &str, log: &mut Vec<String>) {
    if let Some(name) = Path::new(backup_dir).file_name() {
        if fs::remove_dir_all(backup_dir).is_ok() {
            log.push(format!("✓ rollback backup 已清理 ({})", name.to_string_lossy()));
        }
    }
}

// ============================================================================
// Trae 存储管理
// ============================================================================

/// 读取 Trae storage.json 中的加密认证信息 (Qy 函数)
pub fn read_trae_storage_email(data_dir: &Path) -> Option<String> {
    let storage_path = data_dir.join("User").join("globalStorage").join("storage.json");
    if !storage_path.exists() { return None; }
    let content = fs::read_to_string(&storage_path).ok()?;
    let parsed: Value = serde_json::from_str(&content).ok()?;
    let encrypted = parsed["iCubeAuthInfo://icube.cloudide"].as_str()?;
    if encrypted.is_empty() { return None; }
    // 尝试解密
    let decrypted = trae_decrypt(encrypted).ok()?;
    let auth_info: Value = serde_json::from_str(&decrypted).ok()?;
    let email = auth_info["account"]["email"].as_str()?;
    if email.is_empty() { None } else { Some(email.to_string()) }
}

/// 读取本地 Trae 账号信息 (nx 函数)
pub fn read_local_trae_account(data_dir: &Path) -> Option<Value> {
    let storage_path = data_dir.join("User").join("globalStorage").join("storage.json");
    if !storage_path.exists() { return None; }
    let content = fs::read_to_string(&storage_path).ok()?;
    let parsed: Value = serde_json::from_str(&content).ok()?;

    let encrypted = parsed["iCubeAuthInfo://icube.cloudide"].as_str()?;
    if encrypted.is_empty() { return None; }

    // 尝试解密, 失败则尝试明文
    let auth_info: Value = match trae_decrypt(encrypted) {
        Ok(decrypted) => serde_json::from_str(&decrypted).unwrap_or(json!({})),
        Err(_) => serde_json::from_str(encrypted).unwrap_or(json!({})),
    };

    let account = auth_info["account"].clone();
    let user_region = auth_info["userRegion"]["region"].as_str().map(|s| s.to_string());

    // 尝试读取 pay status
    let account_type = parsed["iCubeServerData://icube.cloudide"].as_str()
        .and_then(|s| serde_json::from_str::<Value>(s).ok())
        .and_then(|v| v["entitlementInfo"]["identityStr"].as_str().map(|s| s.to_string()));

    Some(json!({
        "email": account["email"].as_str().unwrap_or(""),
        "trae_user_id": auth_info["userId"].as_str().unwrap_or(""),
        "username": account["username"].as_str().unwrap_or(""),
        "region": user_region,
        "host": auth_info["host"].as_str().unwrap_or(""),
        "account_type": account_type,
        "expired_at": auth_info["expiredAt"].as_str().unwrap_or(""),
        "refresh_expired_at": auth_info["refreshExpiredAt"].as_str().unwrap_or(""),
        "has_token": auth_info["token"].as_str().map(|t| !t.is_empty()).unwrap_or(false),
    }))
}

/// 提取本地 Trae token (rx 函数)
pub fn extract_local_trae_token(data_dir: &Path) -> Option<Value> {
    let storage_path = data_dir.join("User").join("globalStorage").join("storage.json");
    if !storage_path.exists() { return None; }
    let content = fs::read_to_string(&storage_path).ok()?;
    let parsed: Value = serde_json::from_str(&content).ok()?;

    let encrypted = parsed["iCubeAuthInfo://icube.cloudide"].as_str()?;
    if encrypted.is_empty() { return None; }

    let auth_info: Value = match trae_decrypt(encrypted) {
        Ok(decrypted) => serde_json::from_str(&decrypted).unwrap_or(json!({})),
        Err(_) => serde_json::from_str(encrypted).unwrap_or(json!({})),
    };

    let token = auth_info["token"].as_str()?;
    let host = auth_info["host"].as_str()?;
    if token.is_empty() || host.is_empty() { return None; }

    Some(json!({
        "access_token": token,
        "host": host,
        "user_id": auth_info["userId"].as_str().unwrap_or(""),
    }))
}

// ============================================================================
// Trae settings.json 注入 (Zy 函数)
// ============================================================================

/// 注入 Trae settings.json (关更新 + 消 gitai 报错)
pub fn inject_trae_settings(data_dir: &Path, log: &mut Vec<String>) {
    let user_dir = data_dir.join("User");
    let _ = fs::create_dir_all(&user_dir);
    let settings_path = user_dir.join("settings.json");

    let content = if settings_path.exists() {
        fs::read_to_string(&settings_path).unwrap_or_default()
    } else {
        String::new()
    };

    // 尝试解析为 JSON
    if let Ok(mut parsed) = serde_json::from_str::<Value>(&content) {
        if parsed["update.mode"].as_str() == Some("none")
            && parsed["gitai.enabled"].as_bool() == Some(true)
        {
            log.push("✓ Trae settings 已就绪 (update.mode=none + gitai.enabled=true), 跳过".into());
            return;
        }
        parsed["update.mode"] = json!("none");
        parsed["update.enableWindowsBackgroundUpdates"] = json!(false);
        parsed["gitai.enabled"] = json!(true);
        // 备份
        backup_file_before_write(&settings_path, &content);
        let _ = fs::write(&settings_path, serde_json::to_string_pretty(&parsed).unwrap_or_default());
        log.push("✓ 已写入 Trae settings.json: update.mode=none + gitai.enabled=true".into());
    } else if content.trim().is_empty() {
        // 空文件，直接写入
        let settings = json!({
            "update.mode": "none",
            "update.enableWindowsBackgroundUpdates": false,
            "gitai.enabled": true
        });
        let _ = fs::write(&settings_path, serde_json::to_string_pretty(&settings).unwrap_or_default());
        log.push("✓ 已写入 Trae settings.json (新建)".into());
    } else {
        // JSONC 格式，用正则注入
        let mut injected = content.clone();
        let mut additions = String::new();
        if !content.contains("\"update.mode\"") || !content.contains("\"none\"") {
            additions.push_str("\n    \"update.mode\": \"none\",\n    \"update.enableWindowsBackgroundUpdates\": false,");
        }
        if !content.contains("\"gitai.enabled\"") || !content.contains("true") {
            additions.push_str("\n    \"gitai.enabled\": true,");
        }
        if !additions.is_empty() {
            injected = injected.replacen('{', &format!("{{{additions}"), 1);
            backup_file_before_write(&settings_path, &content);
            let _ = fs::write(&settings_path, &injected);
            log.push("✓ 已注入 Trae settings.json (JSONC 兜底)".into());
        } else {
            log.push("✓ Trae settings 已就绪 (JSONC 命中)".into());
        }
    }
}

fn backup_file_before_write(path: &Path, content: &str) {
    let backup_path = path.with_extension("nirvana-bak");
    if !backup_path.exists() {
        let _ = fs::write(backup_path, content);
    }
}

// ============================================================================
// 构建 iCubeAuthInfo (By 函数)
// ============================================================================

/// 构建 Trae iCubeAuthInfo 存储结构
pub fn build_trae_auth_info(params: &Value) -> Value {
    let region = map_trae_region(params["region"].as_str().unwrap_or("US"));
    let token_expire = safe_parse_iso_time(params["token_expire_at"].as_str())
        .or_else(|| parse_jwt_expiry(params["access_token"].as_str().unwrap_or("")))
        .unwrap_or_else(|| {
            chrono::Utc::now() + chrono::Duration::days(14);
            chrono::Utc::now().to_rfc3339()
        });
    let refresh_expire = safe_parse_iso_time(params["refresh_expire_at"].as_str())
        .or_else(|| parse_jwt_expiry(params["refresh_token"].as_str().unwrap_or("")))
        .unwrap_or_else(|| {
            chrono::Utc::now() + chrono::Duration::days(180);
            chrono::Utc::now().to_rfc3339()
        });

    let ai_pay_host = if region.user_tag == "usttp" {
        "https://grow-normal.traeapi.us".to_string()
    } else {
        params["ai_pay_host"].as_str().unwrap_or("https://api-us-east.trae.ai").to_string()
    };

    json!({
        "token": params["access_token"].as_str().unwrap_or(""),
        "refreshToken": params["refresh_token"].as_str().unwrap_or(""),
        "expiredAt": token_expire,
        "refreshExpiredAt": refresh_expire,
        "tokenReleaseAt": chrono::Utc::now().to_rfc3339(),
        "userId": params["trae_user_id"].as_str().unwrap_or(""),
        "host": ai_pay_host,
        "userRegion": {
            "region": region.user_region,
            "_aiRegion": region.user_region
        },
        "account": {
            "username": params["username"].as_str().unwrap_or(""),
            "iss": "",
            "iat": 0,
            "organization": "",
            "work_country": "",
            "email": "",
            "avatar_url": params["avatar_url"].as_str().unwrap_or(""),
            "description": "",
            "scope": "marscode",
            "loginScope": "trae",
            "storeCountryCode": region.store_country_code,
            "storeCountrySrc": "uid",
            "storeRegion": region.store_region,
            "userTag": region.user_tag
        }
    })
}

/// 构建 pay status 结构 (qy 函数)
pub fn build_trae_pay_status(params: &Value) -> Value {
    let pay_status = &params["pay_status"];
    if pay_status.is_object() {
        let detail = pay_status["detail"].clone();
        let trial = pay_status["trial_status"].clone();
        return json!({
            "entitlementInfo": {
                "identityStr": pay_status["user_pay_identity_str"].as_str().unwrap_or("Free"),
                "identity": pay_status["user_pay_identity"].as_u64().unwrap_or(0),
                "isPayFreshman": pay_status["is_pay_freshman"].as_bool().unwrap_or(false),
                "isSupportCommercialization": pay_status["is_support_commercialization"].as_bool().unwrap_or(false),
                "hasPackage": pay_status["has_package"].as_bool().unwrap_or(false),
                "enableEntitlement": true,
                "enableSoloBuilder": pay_status["enable_solo_builder"].as_bool().unwrap_or(false),
                "enableSoloCoder": pay_status["enable_solo_coder"].as_bool().unwrap_or(false),
                "isDollarUsageBilling": pay_status["is_dollar_usage_billing"].as_bool().unwrap_or(true),
                "detail": {
                    "can_gen_solo_code": detail["can_gen_solo_code"].as_bool().unwrap_or(false),
                    "can_get_express_status": detail["can_get_express_status"].as_u64().unwrap_or(0),
                    "can_show_get_express": detail["can_show_get_express"].as_bool().unwrap_or(false),
                    "fast_request_per": detail["fast_request_per"].as_u64().unwrap_or(1),
                    "in_wait": detail["in_wait"].as_bool().unwrap_or(false),
                    "next_get_express_time_ms": detail["next_get_express_time_ms"].as_u64().unwrap_or(0),
                    "permission": detail["permission"].as_u64().unwrap_or(1),
                    "toast_read": detail["toast_read"].as_bool().unwrap_or(false),
                    "canGenSoloCode": detail["can_gen_solo_code"].as_bool().unwrap_or(false),
                    "fastRequestPer": detail["fast_request_per"].as_u64().unwrap_or(1),
                    "inWaitlist": detail["in_wait"].as_bool().unwrap_or(false),
                    "toastRead": detail["toast_read"].as_bool().unwrap_or(false)
                },
                "trialStatus": {
                    "isInTrial": trial["is_in_trial"].as_bool().unwrap_or(false),
                    "isEligibleForTrial": trial["is_eligible_for_trial"].as_bool().unwrap_or(true),
                    "trialEndTime": trial["trial_end_time"].as_u64().unwrap_or(0)
                },
                "identityPriorityList": if pay_status["pay_identity_priority_list"].is_null() { json!([0,5,4,1,2,3]) } else { pay_status["pay_identity_priority_list"].clone() }
            },
            "serverTimeInfo": {
                "serverTime": pay_status["server_time_ms"].as_u64().unwrap_or_else(|| chrono::Utc::now().timestamp_millis() as u64),
                "lastSyncTime": chrono::Utc::now().timestamp_millis() as u64
            },
            "commercialActivityInfo": {
                "activities": [],
                "lastUpdateTime": chrono::Utc::now().timestamp_millis() as u64
            },
            "originPayStatusData": pay_status
        });
    }

    // 默认 Free
    let account_type = params["account_type"].as_str().unwrap_or("Free").to_string();
    let is_free = account_type.to_lowercase() == "free";
    json!({
        "entitlementInfo": {
            "identityStr": account_type,
            "identity": if is_free { 0 } else { 1 },
            "isPayFreshman": false,
            "isSupportCommercialization": false,
            "hasPackage": !is_free,
            "enableEntitlement": true,
            "enableSoloBuilder": false,
            "enableSoloCoder": false,
            "isDollarUsageBilling": true,
            "detail": {
                "can_gen_solo_code": false,
                "can_get_express_status": 0,
                "can_show_get_express": false,
                "fast_request_per": 1,
                "in_wait": false,
                "next_get_express_time_ms": 0,
                "permission": 1,
                "toast_read": false,
                "toastRead": false,
                "canGenSoloCode": false,
                "fastRequestPer": 1,
                "inWaitlist": false
            },
            "trialStatus": { "isInTrial": false, "isEligibleForTrial": true, "trialEndTime": 0 },
            "identityPriorityList": [0,5,4,1,2,3]
        },
        "serverTimeInfo": {
            "serverTime": chrono::Utc::now().timestamp_millis() as u64,
            "lastSyncTime": chrono::Utc::now().timestamp_millis() as u64
        },
        "commercialActivityInfo": { "activities": [], "lastUpdateTime": chrono::Utc::now().timestamp_millis() as u64 }
    })
}

// ============================================================================
// 额度查询 (Xr / ox 函数)
// ============================================================================

/// 解析 Trae 额度响应 (ox 函数)
pub fn parse_trae_quota_response(response: &Value) -> Value {
    let mut result = json!({
        "plan_type": "Free",
        "is_dollar_billing": response["is_dollar_usage_billing"].as_bool().unwrap_or(false),
        "reset_time": 0,
        "total_dollar_limit": 0,
        "total_dollar_used": 0,
        "total_dollar_left": 0,
        "fast_request_limit": 0,
        "fast_request_used": 0,
        "slow_request_limit": 0,
        "slow_request_used": 0,
        "advanced_limit": 0,
        "advanced_used": 0,
        "autocomplete_limit": 0,
        "autocomplete_used": 0,
        "raw": response
    });

    let mut total_limit: f64 = 0.0;
    let mut total_used: f64 = 0.0;
    let mut bonus_limit: f64 = 0.0;
    let mut bonus_used: f64 = 0.0;

    if let Some(list) = response["user_entitlement_pack_list"].as_array() {
        for item in list {
            let info = &item["entitlement_base_info"];
            let usage = &item["usage"];
            let quota = &info["quota"];

            if info["product_type"].as_u64() == Some(2) {
                bonus_limit += quota["bonus_usage_limit"].as_f64().unwrap_or(0.0);
                bonus_used += usage["bonus_usage_amount"].as_f64().unwrap_or(0.0);
            } else {
                result["plan_type"] = json!(if info["product_id"].as_u64() == Some(0) { "Free" } else { "Pro" });
                result["reset_time"] = json!(info["end_time"].as_f64().unwrap_or(0.0));
                total_limit += quota["basic_usage_limit"].as_f64().unwrap_or(0.0);
                total_used += usage["basic_usage_amount"].as_f64().unwrap_or(0.0);
                bonus_limit += quota["bonus_usage_limit"].as_f64().unwrap_or(0.0);
                bonus_used += usage["bonus_usage_amount"].as_f64().unwrap_or(0.0);
                result["fast_request_limit"] = json!(result["fast_request_limit"].as_f64().unwrap_or(0.0) + quota["premium_model_fast_request_limit"].as_f64().unwrap_or(0.0));
                result["fast_request_used"] = json!(result["fast_request_used"].as_f64().unwrap_or(0.0) + usage["premium_model_fast_amount"].as_f64().unwrap_or(0.0));
                result["slow_request_limit"] = json!(result["slow_request_limit"].as_f64().unwrap_or(0.0) + quota["premium_model_slow_request_limit"].as_f64().unwrap_or(0.0));
                result["slow_request_used"] = json!(result["slow_request_used"].as_f64().unwrap_or(0.0) + usage["premium_model_slow_amount"].as_f64().unwrap_or(0.0));
                result["advanced_limit"] = json!(result["advanced_limit"].as_f64().unwrap_or(0.0) + quota["advanced_model_request_limit"].as_f64().unwrap_or(0.0));
                result["advanced_used"] = json!(result["advanced_used"].as_f64().unwrap_or(0.0) + usage["advanced_model_amount"].as_f64().unwrap_or(0.0));
                result["autocomplete_limit"] = json!(result["autocomplete_limit"].as_f64().unwrap_or(0.0) + quota["auto_completion_limit"].as_f64().unwrap_or(0.0));
                result["autocomplete_used"] = json!(result["autocomplete_used"].as_f64().unwrap_or(0.0) + usage["auto_completion_amount"].as_f64().unwrap_or(0.0));
            }
        }
    }

    result["total_dollar_limit"] = json!(total_limit + bonus_limit);
    result["total_dollar_used"] = json!(total_used + bonus_used);
    result["total_dollar_left"] = json!(0.0_f64.max(total_limit + bonus_limit - total_used - bonus_used));
    result
}

// ============================================================================
// Trae 本地缓存管理
// ============================================================================

use std::sync::Mutex;

lazy_static::lazy_static! {
    static ref TRAE_CACHE: Mutex<Option<std::collections::HashMap<String, Value>>> = Mutex::new(None);
    static ref TRAE_CACHE_LOADED: Mutex<bool> = Mutex::new(false);
    static ref TRAE_CACHE_PATH: Mutex<Option<PathBuf>> = Mutex::new(None);
}

fn get_cache_path() -> PathBuf {
    if let Ok(loaded) = TRAE_CACHE_PATH.lock() {
        if let Some(p) = loaded.as_ref() { return p.clone(); }
    }
    let p = dirs::data_dir().unwrap_or_default()
        .join("cockpit-tools")
        .join("trae_local_cache.json");
    if let Some(parent) = p.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let _ = TRAE_CACHE_PATH.lock().map(|mut lp| *lp = Some(p.clone()));
    p
}

fn ensure_cache_loaded() {
    let mut loaded = TRAE_CACHE_LOADED.lock().unwrap();
    if *loaded { return; }
    *loaded = true;

    let path = get_cache_path();
    if !path.exists() { return; }
    if let Ok(content) = fs::read_to_string(&path) {
        if let Ok(parsed) = serde_json::from_str::<Value>(&content) {
            if parsed.is_object() {
                let mut map = std::collections::HashMap::new();
                for (k, v) in parsed.as_object().unwrap() {
                    map.insert(k.clone(), v.clone());
                }
                if let Ok(mut cache) = TRAE_CACHE.lock() {
                    *cache = Some(map);
                }
            }
        }
    }
}

fn save_cache() {
    let cache = TRAE_CACHE.lock().unwrap();
    if let Some(ref map) = *cache {
        let path = get_cache_path();
        let json = serde_json::to_string_pretty(&Value::Object(
            map.iter().map(|(k, v)| (k.clone(), v.clone())).collect()
        )).unwrap_or_default();
        let _ = fs::write(&path, json);
    }
}

/// 从缓存获取 Trae 账号
pub fn trae_cache_get(email: &str) -> Option<Value> {
    ensure_cache_loaded();
    let cache = TRAE_CACHE.lock().unwrap();
    cache.as_ref()?.get(&email.to_lowercase()).cloned()
}

/// 保存 Trae 账号到缓存
pub fn trae_cache_set(data: &Value) {
    ensure_cache_loaded();
    let email = data["email"].as_str().unwrap_or("").to_lowercase();
    if email.is_empty() { return; }
    let mut cache = TRAE_CACHE.lock().unwrap();
    let map = cache.get_or_insert_with(std::collections::HashMap::new);
    let mut entry = data.clone();
    entry["saved_at"] = json!(chrono::Utc::now().to_rfc3339());
    map.insert(email, entry);
    drop(cache);
    save_cache();
}

/// 从缓存删除 Trae 账号
pub fn trae_cache_delete(email: &str) -> bool {
    ensure_cache_loaded();
    let key = email.to_lowercase();
    let mut cache = TRAE_CACHE.lock().unwrap();
    if let Some(map) = cache.as_mut() {
        if map.remove(&key).is_some() {
            drop(cache);
            save_cache();
            return true;
        }
    }
    false
}

/// 列出缓存中所有 Trae 账号
pub fn trae_cache_list() -> Vec<Value> {
    ensure_cache_loaded();
    let cache = TRAE_CACHE.lock().unwrap();
    cache.as_ref().map(|m| m.values().cloned().collect()).unwrap_or_default()
}

/// 检查 token 是否过期 (dx 函数)
pub fn is_trae_token_expired(cached: &Value, buffer_ms: u64) -> bool {
    let token = cached["access_token"].as_str().unwrap_or("");
    let expire_at = cached["token_expire_at"].as_str();
    if token.is_empty() || expire_at.is_none() { return true; }
    if let Some(s) = expire_at {
        if let Ok(dt) = chrono::DateTime::parse_from_rfc3339(s) {
            return chrono::Utc::now().timestamp_millis() + buffer_ms as i64 >= dt.timestamp_millis();
        }
    }
    true
}

// ============================================================================
// 工具函数
// ============================================================================

/// 递归复制目录
fn copy_dir_recursive(src: &Path, dst: &Path) -> Result<(), std::io::Error> {
    fs::create_dir_all(dst)?;
    for entry in fs::read_dir(src)? {
        let entry = entry?;
        let src_path = entry.path();
        let dst_path = dst.join(entry.file_name());
        if src_path.is_dir() {
            copy_dir_recursive(&src_path, &dst_path)?;
        } else {
            fs::copy(&src_path, &dst_path)?;
        }
    }
    Ok(())
}

/// 生成确定性 machine_id (jr 函数) — SHA-256 of email, 格式化为 UUID
pub fn derive_trae_machine_id(email: &str) -> String {
    let hash = trae_sha256_hex(&email.trim().to_lowercase());
    format!(
        "{}-{}-{}-{}-{}",
        &hash[0..8], &hash[8..12], &hash[12..16], &hash[16..20], &hash[20..32]
    )
}

/// 清理 IndexedDB 中的认证相关数据 (Gl 函数)
pub fn clean_trae_indexeddb(data_dir: &Path, log: &mut Vec<String>) {
    let idb_dir = data_dir.join("IndexedDB");
    if !idb_dir.exists() {
        log.push("IndexedDB 目录不存在（新版 Trae 正常），跳过".into());
        return;
    }
    let auth_keywords = ["auth", "login", "token", "session", "credential", "icube"];
    if let Ok(entries) = fs::read_dir(&idb_dir) {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_lowercase();
            if auth_keywords.iter().any(|kw| name.contains(kw)) {
                let path = entry.path();
                if path.is_dir() {
                    if fs::remove_dir_all(&path).is_ok() {
                        log.push(format!("已删除目录: {}", entry.file_name().to_string_lossy()));
                    }
                }
            }
        }
    }
}

/// 删除文件（安全）
fn safe_delete_file(path: &Path, log: &mut Vec<String>) {
    if path.exists() {
        match fs::remove_file(path) {
            Ok(_) => log.push(format!("已删除: {}", path.file_name().unwrap_or_default().to_string_lossy())),
            Err(e) => log.push(format!("删除失败 {}: {e}", path.file_name().unwrap_or_default().to_string_lossy())),
        }
    }
}

/// 删除目录（安全）
fn safe_delete_dir(path: &Path, log: &mut Vec<String>) {
    if path.exists() {
        match fs::remove_dir_all(path) {
            Ok(_) => log.push(format!("已删除目录: {}", path.file_name().unwrap_or_default().to_string_lossy())),
            Err(e) => log.push(format!("删除目录失败 {}: {e}", path.file_name().unwrap_or_default().to_string_lossy())),
        }
    }
}

// ============================================================================
// Trae 环境清理 (sx 函数)
// ============================================================================

/// 清理 Trae 环境
pub async fn clean_trae_environment() -> Value {
    let mut log = Vec::new();
    info!("正在清理 Trae 环境...");
    log.push("开始清理 Trae 环境...".into());

    let data_dir = trae_data_dir();
    if !data_dir.exists() {
        return json!({"success": true, "message": "Trae 数据目录不存在，无需清理", "patchLog": log});
    }

    if let Err(e) = close_trae().await {
        log.push(format!("关闭 Trae 失败: {e}"));
    }

    // 重置 machineid
    let new_id = Uuid::new_v4().to_string();
    let machineid_path = data_dir.join("machineid");
    if fs::write(&machineid_path, &new_id).is_ok() {
        log.push(format!("已重置 machineid: {}...", &new_id[..8]));
    }

    // 重置 storage.json
    let storage_path = data_dir.join("User").join("globalStorage").join("storage.json");
    if storage_path.exists() {
        let mut parsed = fs::read_to_string(&storage_path)
            .ok()
            .and_then(|s| serde_json::from_str::<Value>(&s).ok())
            .unwrap_or(json!({}));

        // 删除认证相关字段
        for key in &[
            "iCubeAuthInfo://icube.cloudide",
            "iCubeEntitlementInfo://icube.cloudide",
            "iCubeServerData://icube.cloudide",
            "iCubeAuthInfo://usertag",
        ] {
            if let Some(obj) = parsed.as_object_mut() {
                obj.remove(*key);
            }
        }

        // 重新生成 telemetry
        parsed["telemetry.devDeviceId"] = json!(Uuid::new_v4().to_string());
        parsed["telemetry.machineId"] = json!(trae_sha256_hex(&new_id));
        parsed["telemetry.sqmId"] = json!(trae_generate_sqm_id());

        let _ = fs::write(&storage_path, serde_json::to_string_pretty(&parsed).unwrap_or_default());
        log.push("已重置 storage.json".into());
    }

    // 清理各种缓存
    safe_delete_file(&data_dir.join("User").join("globalStorage").join("state.vscdb"), &mut log);
    safe_delete_file(&data_dir.join("User").join("globalStorage").join("state.vscdb.backup"), &mut log);
    safe_delete_file(&data_dir.join("Local State"), &mut log);
    safe_delete_dir(&data_dir.join("Local Storage").join("leveldb"), &mut log);
    safe_delete_dir(&data_dir.join("Partitions").join("trae-webview").join("Local Storage").join("leveldb"), &mut log);
    clean_trae_indexeddb(&data_dir, &mut log);

    info!("Trae 环境清理完成");
    json!({"success": true, "message": "Trae 环境清理完成", "patchLog": log})
}

