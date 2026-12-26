// nirvana_trae_switcher.rs — Trae 完整换号/验证/缓存模块
// 移植自 main_restored.js 行 29113-31347
// 包含: Trae AES 加密/解密, 版本检测, 进程管理, 账号切换,
//       本地缓存, OAuth RT 刷新, 额度查询, IPC handlers

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use aes::cipher::{block_padding::Pkcs7, BlockDecryptMut, BlockEncryptMut, KeyIvInit};
use base64::{engine::general_purpose, Engine as _};
use rand::Rng;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256, Sha512};
use tracing::{debug, error, info, warn};

// ============================================================================
// 类型定义
// ============================================================================

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TraeSwitchResult {
    pub success: bool,
    pub message: String,
    pub email: Option<String>,
    pub patch_log: Vec<String>,
    pub oauth_access_token: Option<String>,
    pub oauth_refresh_token: Option<String>,
    pub oauth_token_expire_at: Option<String>,
    pub oauth_refresh_expire_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TraeEditionInfo {
    pub edition: String,
    pub reason: String,
    pub fields: Option<TraeProductFields>,
    pub exe_path: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TraeProductFields {
    pub application_name: String,
    pub name_long: String,
    pub url_protocol: String,
    pub darwin_bundle_identifier: String,
    pub win32_app_user_model_id: String,
    pub win32_dir_name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TraeLocalAccount {
    pub email: Option<String>,
    pub trae_user_id: Option<String>,
    pub username: Option<String>,
    pub region: Option<String>,
    pub host: Option<String>,
    pub account_type: Option<String>,
    pub expired_at: Option<String>,
    pub refresh_expired_at: Option<String>,
    pub has_token: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TraeQuotaData {
    pub plan_type: String,
    pub is_dollar_billing: bool,
    pub reset_time: u64,
    pub total_dollar_limit: u64,
    pub total_dollar_used: u64,
    pub total_dollar_left: u64,
    pub fast_request_limit: u64,
    pub fast_request_used: u64,
    pub slow_request_limit: u64,
    pub slow_request_used: u64,
    pub advanced_limit: u64,
    pub advanced_used: u64,
    pub autocomplete_limit: u64,
    pub autocomplete_used: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TraeRegionConfig {
    pub user_region: String,
    pub user_tag: String,
    pub store_region: String,
    pub store_country_code: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TraeDeviceIdentity {
    pub device_id: String,
    pub install_id: String,
    pub country_code: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TraeAuthInfo {
    pub token: String,
    pub refresh_token: String,
    pub expired_at: String,
    pub refresh_expired_at: String,
    pub token_release_at: String,
    pub user_id: String,
    pub host: String,
    pub user_region: TraeUserRegion,
    pub account: TraeAccountInfo,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TraeUserRegion {
    pub region: String,
    pub _ai_region: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TraeAccountInfo {
    pub username: String,
    pub iss: String,
    pub iat: u64,
    pub organization: String,
    pub work_country: String,
    pub email: String,
    pub avatar_url: String,
    pub description: String,
    pub scope: String,
    pub login_scope: String,
    pub store_country_code: String,
    pub store_country_src: String,
    pub store_region: String,
    pub user_tag: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TraeEntitlementInfo {
    pub entitlement_info: TraeEntitlementDetail,
    pub server_time_info: TraeServerTimeInfo,
    pub commercial_activity_info: TraeCommercialActivityInfo,
    pub origin_pay_status_data: Option<serde_json::Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TraeEntitlementDetail {
    pub identity_str: String,
    pub identity: u32,
    pub is_pay_freshman: bool,
    pub is_support_commercialization: bool,
    pub has_package: bool,
    pub enable_entitlement: bool,
    pub enable_solo_builder: bool,
    pub enable_solo_coder: bool,
    pub is_dollar_usage_billing: bool,
    pub detail: TraeEntitlementSubDetail,
    pub trial_status: TraeTrialStatus,
    pub identity_priority_list: Vec<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TraeEntitlementSubDetail {
    pub can_gen_solo_code: bool,
    pub can_get_express_status: u32,
    pub can_show_get_express: bool,
    pub fast_request_per: u32,
    pub in_wait: bool,
    pub next_get_express_time_ms: u64,
    pub permission: u32,
    pub toast_read: bool,
    pub can_gen_solo_code_camel: bool,
    pub fast_request_per_camel: u32,
    pub in_waitlist: bool,
    pub toast_read_camel: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TraeTrialStatus {
    pub is_in_trial: bool,
    pub is_eligible_for_trial: bool,
    pub trial_end_time: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TraeServerTimeInfo {
    pub server_time: u64,
    pub last_sync_time: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TraeCommercialActivityInfo {
    pub activities: Vec<serde_json::Value>,
    pub last_update_time: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TraeOAuthExchangeResult {
    pub ok: bool,
    pub token: Option<String>,
    pub refresh_token: Option<String>,
    pub token_expire_at: Option<String>,
    pub refresh_expire_at: Option<String>,
    pub bound_device_id: Option<String>,
    pub device_bind_status: Option<String>,
    pub host: Option<String>,
    pub error_code: Option<String>,
    pub error_message: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TraeCachedAccount {
    pub email: String,
    pub access_token: String,
    pub token_expire_at: Option<String>,
    pub refresh_token: String,
    pub refresh_expire_at: Option<String>,
    pub session_cookies: String,
    pub cookies_expire_at: Option<String>,
    pub trae_user_id: String,
    pub region: String,
    pub login_host: String,
    pub api_base: String,
    pub device_id: String,
    pub device_private_pem: String,
    pub device_public_pem: String,
    pub machine_id: String,
    pub oauth_host: Option<String>,
    pub last_login_at: Option<String>,
    pub last_refresh_at: Option<String>,
    pub saved_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TraeBatchVerifyResult {
    pub email: String,
    pub valid: bool,
    pub error_type: Option<String>,
    pub error: Option<String>,
    pub error_code: Option<String>,
    pub fail_message: Option<String>,
    pub token_refreshed: Option<bool>,
    pub new_access_token: Option<String>,
    pub new_refresh_token: Option<String>,
    pub token_expire_at: Option<String>,
    pub refresh_expire_at: Option<String>,
    pub oauth_host: Option<String>,
}

// ============================================================================
// AES 加密/解密 (Trae 专用)
// ============================================================================

const TRAE_MAGIC_1: [u8; 64] = [
    82, 9, 106, 213, 48, 54, 165, 56, 191, 64, 163, 158, 129, 243, 215, 251,
    124, 227, 57, 130, 155, 47, 255, 135, 52, 142, 67, 68, 196, 222, 233, 203,
    84, 123, 148, 50, 166, 194, 35, 61, 238, 76, 149, 11, 66, 250, 195, 78,
    8, 46, 161, 102, 40, 217, 36, 178, 118, 91, 162, 73, 109, 139, 209, 37,
];

const TRAE_MAGIC_2: [u8; 64] = [
    31, 221, 168, 51, 136, 7, 199, 49, 177, 18, 16, 89, 39, 128, 236, 95,
    96, 81, 127, 169, 25, 181, 74, 13, 45, 229, 122, 159, 147, 201, 156, 239,
    160, 224, 59, 77, 174, 42, 245, 176, 200, 235, 187, 60, 131, 83, 153, 97,
    23, 43, 4, 126, 186, 119, 214, 38, 225, 105, 20, 99, 85, 33, 12, 125,
];

const TRAE_MAGIC_HEADER: [u8; 6] = [116, 99, 5, 16, 0, 0];
const TRAE_RANDOM_LEN: usize = 32;
const TRAE_HEADER_LEN: usize = 6;

type Aes128CbcEnc = cbc::Encryptor<aes::Aes128>;
type Aes128CbcDec = cbc::Decryptor<aes::Aes128>;

/// SHA-512 哈希
fn sha512_hash(data: &[u8]) -> Vec<u8> {
    let mut hasher = Sha512::new();
    hasher.update(data);
    hasher.finalize().to_vec()
}

/// 从随机种子派生 AES key + IV
fn derive_aes_key(random_seed: &[u8]) -> (Vec<u8>, Vec<u8>) {
    let hash = sha512_hash(random_seed);

    // XOR 两个 magic 常量
    let mut xor_key = [0u8; 64];
    for i in 0..64 {
        xor_key[i] = TRAE_MAGIC_1[i] ^ TRAE_MAGIC_2[i];
    }

    let combined = sha512_hash(&[hash.as_slice(), &xor_key].concat());

    let aes_key = combined[..16].to_vec();
    let iv = combined[16..32].to_vec();
    (aes_key, iv)
}

/// Trae AES 加密 (将 JSON 字符串加密为 Base64)
pub fn trae_encrypt(plaintext: &str) -> Result<String, String> {
    let data = plaintext.as_bytes();
    let random_bytes: Vec<u8> = {
        let mut rng = rand::thread_rng();
        (0..TRAE_RANDOM_LEN).map(|_| rng.gen::<u8>()).collect()
    };

    let (aes_key, iv) = derive_aes_key(&random_bytes);
    let data_hash = sha512_hash(data);

    // 构造明文: SHA512(data) + data
    let mut padded_data = Vec::with_capacity(64 + data.len());
    padded_data.extend_from_slice(&data_hash);
    padded_data.extend_from_slice(data);

    // AES-128-CBC 加密 (in-place with padding)
    let enc = Aes128CbcEnc::new_from_slices(&aes_key, &iv)
        .map_err(|e| format!("AES key init failed: {}", e))?;
    let block_size = 16;
    let padded_len = ((padded_data.len() + block_size) / block_size) * block_size;
    let mut encrypt_buf = vec![0u8; padded_len];
    encrypt_buf[..padded_data.len()].copy_from_slice(&padded_data);
    let encrypted = enc.encrypt_padded_mut::<Pkcs7>(&mut encrypt_buf, padded_data.len())
        .map_err(|e| format!("AES encrypt failed: {}", e))?
        .to_vec();

    // 拼接: header + random + encrypted
    let mut result = Vec::with_capacity(TRAE_HEADER_LEN + TRAE_RANDOM_LEN + encrypted.len());
    result.extend_from_slice(&TRAE_MAGIC_HEADER);
    result.extend_from_slice(&random_bytes);
    result.extend_from_slice(&encrypted);

    Ok(general_purpose::STANDARD.encode(&result))
}

/// Trae AES 解密 (从 Base64 解密为 JSON 字符串)
pub fn trae_decrypt(encoded: &str) -> Result<String, String> {
    let blob = general_purpose::STANDARD
        .decode(encoded)
        .map_err(|e| format!("Base64 解码失败: {}", e))?;

    if blob.len() < TRAE_HEADER_LEN + TRAE_RANDOM_LEN {
        return Err(format!("blob too short: {}", blob.len()));
    }

    // 验证 magic header
    if blob[0] != 116 || blob[1] != 99 {
        return Err(format!(
            "bad magic: {}",
            general_purpose::STANDARD.encode(&blob[..6])
        ));
    }

    let random_bytes = &blob[TRAE_HEADER_LEN..TRAE_HEADER_LEN + TRAE_RANDOM_LEN];
    let encrypted = &blob[TRAE_HEADER_LEN + TRAE_RANDOM_LEN..];

    let (aes_key, iv) = derive_aes_key(random_bytes);

    // AES-128-CBC 解密 (in-place)
    let dec = Aes128CbcDec::new_from_slices(&aes_key, &iv)
        .map_err(|e| format!("AES key init failed: {}", e))?;
    let mut decrypt_buf = encrypted.to_vec();
    let decrypted = dec
        .decrypt_padded_mut::<Pkcs7>(&mut decrypt_buf)
        .map_err(|_| "AES 解密失败 (padding error)".to_string())?
        .to_vec();

    if decrypted.len() < 64 {
        return Err(format!("decrypted too short: {}", decrypted.len()));
    }

    // 验证 HMAC (SHA-512)
    let stored_hash = &decrypted[..64];
    let payload = &decrypted[64..];
    let computed_hash = sha512_hash(payload);

    if stored_hash != computed_hash.as_slice() {
        return Err("HMAC mismatch".to_string());
    }

    String::from_utf8(payload.to_vec()).map_err(|e| format!("UTF-8 解码失败: {}", e))
}

// ============================================================================
// Trae 版本检测
// ============================================================================

const TRAE_CN_MARKERS: &[&str] = &["cn", "mainland", "国内", "中国", "china"];

const TRAE_INTERNATIONAL_APP_NAME: &str = "trae";
const TRAE_INTERNATIONAL_WIN32_APP_ID: &str = "ByteDance.Trae";
const TRAE_INTERNATIONAL_DARWIN_BUNDLE_ID: &str = "com.trae.app";

/// 检测 Trae 版本 (国际版 vs 国内版)
pub fn detect_trae_edition(exe_path: &str) -> TraeEditionInfo {
    let path = Path::new(exe_path);
    if !path.exists() {
        return TraeEditionInfo {
            edition: "unknown".to_string(),
            reason: "exe 路径不存在".to_string(),
            fields: None,
            exe_path: Some(exe_path.to_string()),
        };
    }

    // 查找 product.json
    let dir = path.parent().unwrap_or(Path::new(""));
    let product_json_paths = [
        dir.join("resources").join("app").join("product.json"),
        dir.join("..")
            .join("Resources")
            .join("app")
            .join("product.json"),
    ];

    let product_path = product_json_paths
        .iter()
        .find(|p| p.exists())
        .cloned();

    let product_path = match product_path {
        Some(p) => p,
        None => {
            return TraeEditionInfo {
                edition: "unknown".to_string(),
                reason: "未找到 product.json (路径异常)".to_string(),
                fields: None,
                exe_path: Some(exe_path.to_string()),
            };
        }
    };

    let content = match std::fs::read_to_string(&product_path) {
        Ok(c) => c,
        Err(e) => {
            return TraeEditionInfo {
                edition: "unknown".to_string(),
                reason: format!("product.json 解析失败: {}", e),
                fields: None,
                exe_path: Some(exe_path.to_string()),
            };
        }
    };

    let json: serde_json::Value = match serde_json::from_str(&content) {
        Ok(v) => v,
        Err(e) => {
            return TraeEditionInfo {
                edition: "unknown".to_string(),
                reason: format!("product.json 解析失败: {}", e),
                fields: None,
                exe_path: Some(exe_path.to_string()),
            };
        }
    };

    let fields = TraeProductFields {
        application_name: json["applicationName"].as_str().unwrap_or("").to_lowercase(),
        name_long: json["nameLong"].as_str().unwrap_or("").to_string(),
        url_protocol: json["urlProtocol"].as_str().unwrap_or("").to_lowercase(),
        darwin_bundle_identifier: json["darwinBundleIdentifier"]
            .as_str()
            .unwrap_or("")
            .to_lowercase(),
        win32_app_user_model_id: json["win32AppUserModelId"]
            .as_str()
            .unwrap_or("")
            .to_string(),
        win32_dir_name: json["win32DirName"].as_str().unwrap_or("").to_string(),
    };

    // 拼接所有字段用于匹配
    let combined = format!(
        "{} | {} | {} | {} | {} | {}",
        fields.application_name,
        fields.url_protocol,
        fields.darwin_bundle_identifier,
        fields.name_long,
        fields.win32_dir_name,
        fields.win32_app_user_model_id.to_lowercase()
    );

    // 检查国内版标识
    for marker in TRAE_CN_MARKERS {
        if combined.to_lowercase().contains(&marker.to_lowercase()) {
            return TraeEditionInfo {
                edition: "cn".to_string(),
                reason: format!(
                    "product.json 含国内版标识 \"{}\" (在 {})",
                    marker,
                    &combined[..combined.len().min(100)]
                ),
                fields: Some(fields),
                exe_path: Some(exe_path.to_string()),
            };
        }
    }

    // 检查安装目录名
    let dir_name = dir
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .to_lowercase();
    for marker in TRAE_CN_MARKERS {
        if dir_name.contains(&marker.to_lowercase()) {
            return TraeEditionInfo {
                edition: "cn".to_string(),
                reason: format!(
                    "安装目录名含国内版标识 \"{}\" (目录: {})",
                    marker, dir_name
                ),
                fields: Some(fields),
                exe_path: Some(exe_path.to_string()),
            };
        }
    }

    // 检查国际版
    if fields.application_name == TRAE_INTERNATIONAL_APP_NAME
        && fields.win32_app_user_model_id == TRAE_INTERNATIONAL_WIN32_APP_ID
    {
        return TraeEditionInfo {
            edition: "international".to_string(),
            reason: "国际版关键字段全部命中".to_string(),
            fields: Some(fields),
            exe_path: Some(exe_path.to_string()),
        };
    }

    if fields.darwin_bundle_identifier == TRAE_INTERNATIONAL_DARWIN_BUNDLE_ID {
        return TraeEditionInfo {
            edition: "international".to_string(),
            reason: "darwin bundle id 命中国际版".to_string(),
            fields: Some(fields),
            exe_path: Some(exe_path.to_string()),
        };
    }

    TraeEditionInfo {
        edition: "unknown".to_string(),
        reason: format!(
            "product.json 字段未明确匹配国际版/国内版 (applicationName={})",
            fields.application_name
        ),
        fields: Some(fields),
        exe_path: Some(exe_path.to_string()),
    }
}

// ============================================================================
// Trae 区域配置
// ============================================================================

/// 根据区域字符串获取区域配置
pub fn get_trae_region_config(region: &str) -> TraeRegionConfig {
    let lower = region.to_lowercase();
    if lower.contains("us-east")
        || lower.contains("us_east")
        || lower == "us"
        || lower.contains("usttp")
        || lower == "ttp"
    {
        TraeRegionConfig {
            user_region: "US".to_string(),
            user_tag: "usttp".to_string(),
            store_region: "USTTP".to_string(),
            store_country_code: "us".to_string(),
        }
    } else if lower.contains("singapore") || lower == "sg" || lower.contains("sg-central") {
        TraeRegionConfig {
            user_region: "SG".to_string(),
            user_tag: "row".to_string(),
            store_region: "SG".to_string(),
            store_country_code: "sg".to_string(),
        }
    } else if lower == "cn" || lower.contains("china") {
        TraeRegionConfig {
            user_region: "CN".to_string(),
            user_tag: "cn".to_string(),
            store_region: "CN".to_string(),
            store_country_code: "cn".to_string(),
        }
    } else {
        let upper = if region.is_empty() {
            "SG".to_string()
        } else {
            region.to_uppercase()
        };
        TraeRegionConfig {
            user_region: upper.clone(),
            user_tag: "row".to_string(),
            store_region: upper,
            store_country_code: "us".to_string(),
        }
    }
}

// ============================================================================
// Trae 进程管理
// ============================================================================

pub struct TraeProcessManager;

impl TraeProcessManager {
    /// 检测 Trae 是否正在运行
    pub fn is_running() -> bool {
        if cfg!(target_os = "windows") {
            Command::new("cmd")
                .args(["/C", "tasklist /FI \"IMAGENAME eq Trae.exe\" /NH"])
                .output()
                .map(|o| {
                    String::from_utf8_lossy(&o.stdout)
                        .to_lowercase()
                        .contains("trae.exe")
                })
                .unwrap_or(false)
        } else if cfg!(target_os = "macos") {
            Command::new("sh")
                .args(["-c", "pgrep -f \"Trae.app/Contents/MacOS\""])
                .output()
                .map(|o| o.status.success())
                .unwrap_or(false)
        } else if cfg!(target_os = "linux") {
            Command::new("sh")
                .args(["-c", "pgrep -f \"trae\""])
                .output()
                .map(|o| o.status.success())
                .unwrap_or(false)
        } else {
            false
        }
    }

    /// 异步等待
    async fn sleep(ms: u64) {
        tokio::time::sleep(Duration::from_millis(ms)).await;
    }

    /// 关闭 Trae 进程
    pub async fn close(log_fn: &dyn Fn(&str)) -> Result<(), String> {
        if !Self::is_running() {
            log_fn("Trae 未运行，无需关闭");
            return Ok(());
        }

        log_fn("正在关闭 Trae 进程...");

        if cfg!(target_os = "windows") {
            let _ = Command::new("cmd")
                .args(["/C", "taskkill /IM Trae.exe"])
                .output();
            Self::sleep(1000).await;

            if Self::is_running() {
                let _ = Command::new("cmd")
                    .args(["/C", "taskkill /F /IM Trae.exe"])
                    .output();
            }

            let start = std::time::Instant::now();
            while Self::is_running() && start.elapsed() < Duration::from_secs(5) {
                Self::sleep(500).await;
            }

            if Self::is_running() {
                return Err("无法完全关闭 Trae，请手动关闭后重试".to_string());
            }

            Self::sleep(1500).await;
            log_fn("Trae 已关闭");
        } else if cfg!(target_os = "macos") {
            let _ = Command::new("sh")
                .args(["-c", "osascript -e 'tell application \"Trae\" to quit'"])
                .output();
            Self::sleep(1500).await;

            if Self::is_running() {
                let _ = Command::new("sh")
                    .args(["-c", "pkill -9 -f \"Trae.app/Contents/MacOS\""])
                    .output();
                Self::sleep(1000).await;
            }

            if Self::is_running() {
                return Err("无法关闭 Trae，请手动关闭后重试".to_string());
            }
            log_fn("Trae 已关闭");
        } else if cfg!(target_os = "linux") {
            let _ = Command::new("sh")
                .args(["-c", "pkill -9 -f \"trae\""])
                .output();
            Self::sleep(1000).await;
            log_fn("Trae 已关闭");
        }

        Ok(())
    }

    /// 启动 Trae
    pub fn start(log_fn: &dyn Fn(&str), exe_path: Option<&str>) {
        if cfg!(target_os = "windows") {
            let path = match exe_path {
                Some(p) => p.to_string(),
                None => {
                    log_fn("未找到 Trae.exe 路径，跳过自动启动");
                    return;
                }
            };
            match Command::new("explorer.exe")
                .arg(&path)
                .spawn()
            {
                Ok(_) => log_fn(&format!("已启动 Trae (via explorer.exe): {}", path)),
                Err(e) => log_fn(&format!("启动 Trae 失败: {}", e)),
            }
        } else if cfg!(target_os = "macos") {
            match Command::new("open")
                .args(["-n", "-a", "Trae"])
                .spawn()
            {
                Ok(_) => log_fn("已启动 Trae"),
                Err(e) => log_fn(&format!("启动 Trae 失败: {}", e)),
            }
        } else if cfg!(target_os = "linux") {
            match Command::new("trae").spawn() {
                Ok(_) => log_fn("已启动 Trae"),
                Err(e) => log_fn(&format!("启动 Trae 失败: {}", e)),
            }
        }
    }
}

// ============================================================================
// Trae 数据目录
// ============================================================================

/// 获取 Trae 数据目录
pub fn get_trae_data_dir() -> Result<PathBuf, String> {
    if cfg!(target_os = "windows") {
        let appdata = std::env::var("APPDATA")
            .map_err(|_| "无法获取 APPDATA 环境变量".to_string())?;
        Ok(PathBuf::from(appdata).join("Trae"))
    } else if cfg!(target_os = "macos") {
        let home = dirs::home_dir().ok_or("无法获取 HOME 目录")?;
        Ok(home.join("Library/Application Support/Trae"))
    } else if cfg!(target_os = "linux") {
        let home = dirs::home_dir().ok_or("无法获取 HOME 目录")?;
        Ok(home.join(".config/Trae"))
    } else {
        Err(format!("不支持的平台: {}", std::env::consts::OS))
    }
}

// ============================================================================
// Trae 工具函数
// ============================================================================

/// SHA-256 哈希 (hex)
pub fn sha256_hex(data: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(data.as_bytes());
    format!("{:x}", hasher.finalize())
}

/// 生成 Trae machine_id (从 email 哈希)
pub fn generate_trae_machine_id(email: &str) -> String {
    let hash = sha256_hex(&email.to_lowercase().trim().to_string());
    format!(
        "{}-{}-{}-{}-{}",
        &hash[..8],
        &hash[8..12],
        &hash[12..16],
        &hash[16..20],
        &hash[20..32]
    )
}

/// 生成随机 UUID v4 (大写带花括号)
pub fn generate_trae_uuid() -> String {
    let mut rng = rand::thread_rng();
    let mut bytes = [0u8; 16];
    rng.fill(&mut bytes);
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    format!(
        "{{{:08X}-{:04X}-{:04X}-{:04X}-{:012X}}}",
        u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]),
        u16::from_be_bytes([bytes[4], bytes[5]]),
        u16::from_be_bytes([bytes[6], bytes[7]]),
        u16::from_be_bytes([bytes[8], bytes[9]]),
        u64::from_be_bytes([0, 0, bytes[10], bytes[11], bytes[12], bytes[13], bytes[14], bytes[15]])
    )
}

/// 生成随机 19 位数字 ID
pub fn generate_trae_device_id() -> String {
    let mut rng = rand::thread_rng();
    let first: u32 = rng.gen_range(1..10);
    let mut result = first.to_string();
    for _ in 0..18 {
        let digit: u32 = rng.gen_range(0..10);
        result.push_str(&digit.to_string());
    }
    result
}

/// 生成设备身份信息
pub fn generate_trae_device_identity(country_code: &str) -> TraeDeviceIdentity {
    TraeDeviceIdentity {
        device_id: generate_trae_device_id(),
        install_id: generate_trae_device_id(),
        country_code: country_code.to_string(),
    }
}

/// 从 JWT token 中提取过期时间
pub fn extract_jwt_expiry(token: &str) -> Option<String> {
    let parts: Vec<&str> = token.split('.').collect();
    if parts.len() < 2 {
        return None;
    }

    let payload = parts[1].replace('-', "+").replace('_', "/");
    let padded = format!(
        "{}{}",
        payload,
        "=".repeat((4 - payload.len() % 4) % 4)
    );

    let decoded = general_purpose::STANDARD.decode(padded).ok()?;
    let json_str = String::from_utf8(decoded).ok()?;
    let json: serde_json::Value = serde_json::from_str(&json_str).ok()?;

    if let Some(exp) = json["exp"].as_f64() {
        if exp > 0.0 {
            return chrono::DateTime::from_timestamp(exp as i64, 0)
                .map(|dt| dt.to_rfc3339());
        }
    }
    None
}

/// 从 JWT token 中提取 user_id
pub fn extract_jwt_user_id(token: &str) -> Option<String> {
    let parts: Vec<&str> = token.split('.').collect();
    if parts.len() < 3 {
        return None;
    }

    let payload = parts[1].replace('-', "+").replace('_', "/");
    let padded = format!(
        "{}{}",
        payload,
        "=".repeat((4 - payload.len() % 4) % 4)
    );

    let decoded = general_purpose::STANDARD.decode(padded).ok()?;
    let json_str = String::from_utf8(decoded).ok()?;
    let json: serde_json::Value = serde_json::from_str(&json_str).ok()?;

    json["data"]["id"].as_str().map(|s| s.to_string())
}

/// 从 JWT token 中提取 source 字段
pub fn extract_jwt_source(token: &str) -> String {
    let parts: Vec<&str> = token.split('.').collect();
    if parts.len() < 2 {
        return String::new();
    }

    let payload = parts[1].replace('-', "+").replace('_', "/");
    let padded = format!(
        "{}{}",
        payload,
        "=".repeat((4 - payload.len() % 4) % 4)
    );

    match general_purpose::STANDARD.decode(padded) {
        Ok(decoded) => {
            match String::from_utf8(decoded) {
                Ok(json_str) => {
                    match serde_json::from_str::<serde_json::Value>(&json_str) {
                        Ok(json) => json["data"]["source"].as_str().unwrap_or("").to_string(),
                        Err(_) => String::new(),
                    }
                }
                Err(_) => String::new(),
            }
        }
        Err(_) => String::new(),
    }
}

/// 安全解析日期字符串
pub fn parse_date_string(s: &str) -> Option<String> {
    if s.is_empty() {
        return None;
    }
    // 尝试 RFC3339 解析
    chrono::DateTime::parse_from_rfc3339(s)
        .ok()
        .map(|dt| dt.to_rfc3339())
}

/// 检查 token 是否即将过期 (默认 5 分钟缓冲)
pub fn is_token_expiring_soon(expire_at: &str, buffer_ms: u64) -> bool {
    if expire_at.is_empty() {
        return true;
    }
    match chrono::DateTime::parse_from_rfc3339(expire_at) {
        Ok(dt) => {
            let now = chrono::Utc::now();
            let buffer = chrono::Duration::milliseconds(buffer_ms as i64);
            now + buffer >= dt
        }
        Err(_) => true,
    }
}

// ============================================================================
// Trae 本地缓存管理
// ============================================================================

static mut TRAE_CACHE: Option<HashMap<String, TraeCachedAccount>> = None;
static mut TRAE_CACHE_LOADED: bool = false;

fn get_cache_path() -> Option<PathBuf> {
    let user_data = dirs::config_dir()?
        .join("Cockpit Tools")
        .join("trae_local_cache.json");
    Some(user_data)
}

fn ensure_cache_loaded() {
    unsafe {
        if TRAE_CACHE_LOADED {
            return;
        }
        let path = get_cache_path();
        if let Some(p) = path {
            if p.exists() {
                if let Ok(content) = std::fs::read_to_string(&p) {
                    if let Ok(map) = serde_json::from_str::<HashMap<String, TraeCachedAccount>>(&content) {
                        TRAE_CACHE = Some(map);
                    } else {
                        TRAE_CACHE = Some(HashMap::new());
                    }
                } else {
                    TRAE_CACHE = Some(HashMap::new());
                }
            } else {
                TRAE_CACHE = Some(HashMap::new());
            }
        } else {
            TRAE_CACHE = Some(HashMap::new());
        }
        TRAE_CACHE_LOADED = true;
    }
}

fn save_cache() {
    unsafe {
        if let Some(ref cache) = TRAE_CACHE {
            if let Some(path) = get_cache_path() {
                if let Some(parent) = path.parent() {
                    let _ = std::fs::create_dir_all(parent);
                }
                if let Ok(json) = serde_json::to_string_pretty(cache) {
                    let _ = std::fs::write(path, json);
                }
            }
        }
    }
}

/// 从缓存获取账号
pub fn get_cached_account(email: &str) -> Option<TraeCachedAccount> {
    if email.is_empty() {
        return None;
    }
    ensure_cache_loaded();
    unsafe {
        TRAE_CACHE
            .as_ref()
            .and_then(|cache| cache.get(&email.to_lowercase()).cloned())
    }
}

/// 保存账号到缓存
pub fn save_cached_account(account: &TraeCachedAccount) {
    if account.email.is_empty() {
        return;
    }
    ensure_cache_loaded();
    unsafe {
        if let Some(ref mut cache) = TRAE_CACHE {
            let mut acct = account.clone();
            acct.saved_at = Some(chrono::Utc::now().to_rfc3339());
            cache.insert(account.email.to_lowercase(), acct);
            save_cache();
        }
    }
}

/// 从缓存删除账号
pub fn delete_cached_account(email: &str) -> bool {
    if email.is_empty() {
        return false;
    }
    ensure_cache_loaded();
    unsafe {
        if let Some(ref mut cache) = TRAE_CACHE {
            let removed = cache.remove(&email.to_lowercase()).is_some();
            if removed {
                save_cache();
            }
            removed
        } else {
            false
        }
    }
}

/// 列出所有缓存的账号
pub fn list_cached_accounts() -> Vec<TraeCachedAccount> {
    ensure_cache_loaded();
    unsafe {
        TRAE_CACHE
            .as_ref()
            .map(|cache| cache.values().cloned().collect())
            .unwrap_or_default()
    }
}

// ============================================================================
// Trae 构建 AuthInfo
// ============================================================================

/// 构建 Trae 认证信息 (iCubeAuthInfo)
pub fn build_trae_auth_info(
    access_token: &str,
    refresh_token: &str,
    trae_user_id: &str,
    username: &str,
    avatar_url: &str,
    region: &str,
    ai_pay_host: &str,
    token_expire_at: Option<&str>,
    refresh_expire_at: Option<&str>,
) -> TraeAuthInfo {
    let region_config = get_trae_region_config(region);

    let expired_at = parse_date_string(token_expire_at.unwrap_or(""))
        .or_else(|| extract_jwt_expiry(access_token))
        .unwrap_or_else(|| {
            let future = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_secs()
                + 14 * 86400;
            chrono::DateTime::from_timestamp(future as i64, 0)
                .map(|dt| dt.to_rfc3339())
                .unwrap_or_default()
        });

    let refresh_expired_at = parse_date_string(refresh_expire_at.unwrap_or(""))
        .unwrap_or_else(|| {
            let future = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_secs()
                + 180 * 86400;
            chrono::DateTime::from_timestamp(future as i64, 0)
                .map(|dt| dt.to_rfc3339())
                .unwrap_or_default()
        });

    let host = if region_config.user_tag == "usttp" {
        "https://grow-normal.traeapi.us".to_string()
    } else if !ai_pay_host.is_empty() {
        ai_pay_host.to_string()
    } else {
        "https://api-us-east.trae.ai".to_string()
    };

    let now = chrono::Utc::now().to_rfc3339();

    TraeAuthInfo {
        token: access_token.to_string(),
        refresh_token: refresh_token.to_string(),
        expired_at,
        refresh_expired_at,
        token_release_at: now,
        user_id: trae_user_id.to_string(),
        host,
        user_region: TraeUserRegion {
            region: region_config.user_region.clone(),
            _ai_region: region_config.user_region,
        },
        account: TraeAccountInfo {
            username: username.to_string(),
            iss: String::new(),
            iat: 0,
            organization: String::new(),
            work_country: String::new(),
            email: String::new(),
            avatar_url: avatar_url.to_string(),
            description: String::new(),
            scope: "marscode".to_string(),
            login_scope: "trae".to_string(),
            store_country_code: region_config.store_country_code,
            store_country_src: "uid".to_string(),
            store_region: region_config.store_region,
            user_tag: region_config.user_tag,
        },
    }
}

// ============================================================================
// Trae 额度数据解析
// ============================================================================

/// 解析 Trae 额度响应
pub fn parse_trae_entitlement_response(json: &serde_json::Value) -> TraeQuotaData {
    let mut result = TraeQuotaData {
        plan_type: "Free".to_string(),
        is_dollar_billing: json["is_dollar_usage_billing"].as_bool().unwrap_or(false),
        reset_time: 0,
        total_dollar_limit: 0,
        total_dollar_used: 0,
        total_dollar_left: 0,
        fast_request_limit: 0,
        fast_request_used: 0,
        slow_request_limit: 0,
        slow_request_used: 0,
        advanced_limit: 0,
        advanced_used: 0,
        autocomplete_limit: 0,
        autocomplete_used: 0,
    };

    let packs = json["user_entitlement_pack_list"]
        .as_array()
        .cloned()
        .unwrap_or_default();

    let mut basic_limit: u64 = 0;
    let mut basic_used: u64 = 0;
    let mut bonus_limit: u64 = 0;
    let mut bonus_used: u64 = 0;

    for pack in &packs {
        let info = &pack["entitlement_base_info"];
        let usage = &pack["usage"];
        let quota = &info["quota"];

        let product_type = info["product_type"].as_u64().unwrap_or(0);

        if product_type == 2 {
            // Bonus pack
            bonus_limit += quota["bonus_usage_limit"].as_u64().unwrap_or(0);
            bonus_used += usage["bonus_usage_amount"].as_u64().unwrap_or(0);
        } else {
            // Main pack
            result.plan_type = if info["product_id"].as_u64().unwrap_or(0) == 0 {
                "Free".to_string()
            } else {
                "Pro".to_string()
            };
            result.reset_time = info["end_time"].as_u64().unwrap_or(0);

            basic_limit += quota["basic_usage_limit"].as_u64().unwrap_or(0);
            basic_used += usage["basic_usage_amount"].as_u64().unwrap_or(0);
            bonus_limit += quota["bonus_usage_limit"].as_u64().unwrap_or(0);
            bonus_used += usage["bonus_usage_amount"].as_u64().unwrap_or(0);

            result.fast_request_limit += quota["premium_model_fast_request_limit"].as_u64().unwrap_or(0);
            result.fast_request_used += usage["premium_model_fast_amount"].as_u64().unwrap_or(0);
            result.slow_request_limit += quota["premium_model_slow_request_limit"].as_u64().unwrap_or(0);
            result.slow_request_used += usage["premium_model_slow_amount"].as_u64().unwrap_or(0);
            result.advanced_limit += quota["advanced_model_request_limit"].as_u64().unwrap_or(0);
            result.advanced_used += usage["advanced_model_amount"].as_u64().unwrap_or(0);
            result.autocomplete_limit += quota["auto_completion_limit"].as_u64().unwrap_or(0);
            result.autocomplete_used += usage["auto_completion_amount"].as_u64().unwrap_or(0);
        }
    }

    result.total_dollar_limit = basic_limit + bonus_limit;
    result.total_dollar_used = basic_used + bonus_used;
    result.total_dollar_left = result.total_dollar_limit.saturating_sub(result.total_dollar_used);

    result
}

// ============================================================================
// Trae 备份/恢复 (Rollback)
// ============================================================================

const TRAE_BACKUP_FILES: &[&str] = &[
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

const TRAE_BACKUP_PREFIX: &str = ".switch_backup_";

/// 递归复制目录
fn copy_dir_recursive(src: &Path, dst: &Path) -> std::io::Result<()> {
    if !src.exists() {
        return Ok(());
    }
    std::fs::create_dir_all(dst)?;
    for entry in std::fs::read_dir(src)? {
        let entry = entry?;
        let src_path = entry.path();
        let dst_path = dst.join(entry.file_name());
        if src_path.is_dir() {
            copy_dir_recursive(&src_path, &dst_path)?;
        } else {
            std::fs::copy(&src_path, &dst_path)?;
        }
    }
    Ok(())
}

/// 创建 Trae 数据备份 (用于回滚)
pub fn create_trae_backup(data_dir: &Path, log_fn: &dyn Fn(&str)) -> Option<PathBuf> {
    let timestamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis();
    let backup_dir = data_dir.join(format!("{}{}", TRAE_BACKUP_PREFIX, timestamp));
    std::fs::create_dir_all(&backup_dir).ok()?;

    let mut count = 0;
    for item in TRAE_BACKUP_FILES {
        let src = data_dir.join(item);
        if !src.exists() {
            continue;
        }
        let dst = backup_dir.join(item);
        if let Some(parent) = dst.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if src.is_dir() {
            if copy_dir_recursive(&src, &dst).is_ok() {
                count += 1;
            }
        } else if std::fs::copy(&src, &dst).is_ok() {
            count += 1;
        }
    }

    log_fn(&format!("✓ rollback 备份: {} 项 → {}", count, backup_dir.file_name().unwrap_or_default().to_string_lossy()));
    Some(backup_dir)
}

/// 从备份恢复 Trae 数据
pub fn restore_trae_backup(backup_dir: &Path, data_dir: &Path, log_fn: &dyn Fn(&str)) {
    if !backup_dir.exists() {
        log_fn(&format!("rollback: backup 目录不存在 {}, 跳过", backup_dir.display()));
        return;
    }

    let mut count = 0;
    for item in TRAE_BACKUP_FILES {
        let src = backup_dir.join(item);
        if !src.exists() {
            continue;
        }
        let dst = data_dir.join(item);

        // 先删除目标
        if dst.exists() {
            if dst.is_dir() {
                let _ = std::fs::remove_dir_all(&dst);
            } else {
                let _ = std::fs::remove_file(&dst);
            }
        }

        // 复制
        if let Some(parent) = dst.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if src.is_dir() {
            if copy_dir_recursive(&src, &dst).is_ok() {
                count += 1;
            }
        } else if std::fs::copy(&src, &dst).is_ok() {
            count += 1;
        }
    }

    log_fn(&format!(
        "✓ rollback: 已恢复 {} 项 (从 {})",
        count,
        backup_dir.file_name().unwrap_or_default().to_string_lossy()
    ));

    // 删除备份目录
    let _ = std::fs::remove_dir_all(backup_dir);
}

/// 清理过期的备份
pub fn cleanup_old_trae_backups(data_dir: &Path, log_fn: &dyn Fn(&str)) {
    let max_age_ms = 60 * 60 * 1000; // 1 小时
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis();

    if let Ok(entries) = std::fs::read_dir(data_dir) {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            if !name.starts_with(TRAE_BACKUP_PREFIX) {
                continue;
            }
            let ts_str = &name[TRAE_BACKUP_PREFIX.len()..];
            if let Ok(ts) = ts_str.parse::<u128>() {
                if now - ts >= max_age_ms {
                    let _ = std::fs::remove_dir_all(entry.path());
                    log_fn(&format!("清掉遗留 backup: {}", name));
                }
            }
        }
    }
}

/// 读取当前 Trae 登录的 email
pub fn read_current_trae_email(data_dir: &Path) -> Option<String> {
    let storage_path = data_dir.join("User").join("globalStorage").join("storage.json");
    if !storage_path.exists() {
        return None;
    }

    let content = std::fs::read_to_string(&storage_path).ok()?;
    let json: serde_json::Value = serde_json::from_str(&content).ok()?;

    let encrypted = json["iCubeAuthInfo://icube.cloudide"].as_str()?;
    if encrypted.is_empty() {
        return None;
    }

    // 尝试解密
    let decrypted = match trae_decrypt(encrypted) {
        Ok(d) => d,
        Err(_) => return None,
    };

    let auth_info: serde_json::Value = serde_json::from_str(&decrypted).ok()?;
    let email = auth_info["account"]["email"].as_str()?;
    if email.is_empty() {
        None
    } else {
        Some(email.to_string())
    }
}

/// 读取本地 Trae 账号信息
pub fn read_local_trae_account() -> Option<TraeLocalAccount> {
    let data_dir = get_trae_data_dir().ok()?;
    let storage_path = data_dir.join("User").join("globalStorage").join("storage.json");
    if !storage_path.exists() {
        return None;
    }

    let content = std::fs::read_to_string(&storage_path).ok()?;
    let json: serde_json::Value = serde_json::from_str(&content).ok()?;

    let encrypted = json["iCubeAuthInfo://icube.cloudide"].as_str()?;
    if encrypted.is_empty() || encrypted == "null" {
        return None;
    }

    // 尝试解密
    let decrypted = trae_decrypt(encrypted).unwrap_or_else(|_| encrypted.to_string());
    let auth_info: serde_json::Value = match serde_json::from_str(&decrypted) {
        Ok(v) => v,
        Err(_) => match serde_json::from_str(encrypted) {
            Ok(v) => v,
            Err(_) => return None,
        },
    };

    let account = &auth_info["account"];
    let user_region = &auth_info["userRegion"];

    // 尝试读取 account_type
    let account_type = json["iCubeServerData://icube.cloudide"]
        .as_str()
        .and_then(|s| {
            let sv: serde_json::Value = serde_json::from_str(s).ok()?;
            sv["entitlementInfo"]["identityStr"].as_str().map(|s| s.to_string())
        });

    Some(TraeLocalAccount {
        email: account["email"].as_str().map(|s| s.to_string()),
        trae_user_id: auth_info["userId"].as_str().map(|s| s.to_string()),
        username: account["username"].as_str().map(|s| s.to_string()),
        region: user_region["region"].as_str().map(|s| s.to_string()),
        host: auth_info["host"].as_str().map(|s| s.to_string()),
        account_type,
        expired_at: auth_info["expiredAt"].as_str().map(|s| s.to_string()),
        refresh_expired_at: auth_info["refreshExpiredAt"].as_str().map(|s| s.to_string()),
        has_token: auth_info["token"].as_str().is_some(),
    })
}
