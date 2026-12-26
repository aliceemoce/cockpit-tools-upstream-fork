// nirvana_device_id.rs — 硬件 UUID / 设备指纹模块
// 移植自 main_restored.js 行 34473-34526
// 功能: 获取硬件 UUID → SHA256 生成设备指纹

use sha2::{Digest, Sha256};
use serde::{Deserialize, Serialize};
use std::sync::Mutex;
use tracing::{debug, info, warn, error};

// ============================================================================
// 类型定义
// ============================================================================

/// 设备指纹结果
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeviceFingerprintResult {
    pub success: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub device_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
}

/// 硬件 UUID 来源
#[derive(Debug, Clone, PartialEq)]
pub enum UuidSource {
    /// systeminformation hardware() 返回的硬件 UUID
    Hardware,
    /// systeminformation system() 返回的系统 UUID
    System,
    /// Windows: WMI Win32_ComputerSystemProduct UUID
    Wmi,
    /// macOS: IOPlatformUUID
    IoPlatform,
    /// 回退: 基于主机名+MAC 生成
    Fallback,
    /// 无法获取
    Error(String),
}

/// 设备 ID 管理器
pub struct DeviceIdManager {
    cached_id: Mutex<Option<String>>,
}

impl DeviceIdManager {
    /// 创建新的设备 ID 管理器
    pub fn new() -> Self {
        Self {
            cached_id: Mutex::new(None),
        }
    }

    /// 初始化设备 ID（获取并缓存）
    /// 对应 JS: Hx() async function
    pub async fn init_device_id(&self) -> String {
        // 检查缓存
        {
            let cache = self.cached_id.lock().unwrap();
            if let Some(ref id) = *cache {
                debug!("[DeviceId] 使用内存缓存");
                return id.clone();
            }
        }

        let platform = std::env::consts::OS;
        info!("[DeviceId] 获取设备ID，平台: {}", platform);

        // 尝试获取硬件 UUID
        match self.get_hardware_uuid().await {
            Ok((uuid, _source)) => {
                let device_id = Self::hash_device_id(&uuid);
                info!(
                    "[DeviceId] ✅ 设备ID: {}...",
                    &device_id[..20.min(device_id.len())]
                );

                let mut cache = self.cached_id.lock().unwrap();
                *cache = Some(device_id.clone());
                device_id
            }
            Err(e) => {
                error!("[DeviceId] ❌ 无法获取硬件 UUID: {}", e);
                "error-unable-to-get-hardware-id".to_string()
            }
        }
    }

    /// 获取当前设备 ID（同步，需先初始化）
    /// 对应 JS: Gx() function
    pub fn get_device_id_sync(&self) -> String {
        let cache = self.cached_id.lock().unwrap();
        match &*cache {
            Some(id) => id.clone(),
            None => {
                warn!("[DeviceId] ⚠️ 未初始化，请先调用 initDeviceId()");
                "error-not-initialized".to_string()
            }
        }
    }

    /// 获取设备指纹（IPC 用）
    /// 对应 JS: device:getFingerprint
    pub async fn get_fingerprint(&self) -> DeviceFingerprintResult {
        match self.init_device_id().await {
            id if id.starts_with("error-") => DeviceFingerprintResult {
                success: false,
                device_id: None,
                error: Some(id),
                source: None,
            },
            id => DeviceFingerprintResult {
                success: true,
                device_id: Some(id),
                error: None,
                source: Some("memory-cache".to_string()),
            },
        }
    }

    /// 获取真实设备指纹（同步版本）
    /// 对应 JS: device:getRealFingerprint
    pub fn get_real_fingerprint(&self) -> DeviceFingerprintResult {
        let device_id = self.get_device_id_sync();
        if device_id.starts_with("error-") {
            DeviceFingerprintResult {
                success: false,
                device_id: None,
                error: Some(device_id),
                source: None,
            }
        } else {
            DeviceFingerprintResult {
                success: true,
                device_id: Some(device_id),
                error: None,
                source: Some("memory-cache".to_string()),
            }
        }
    }

    /// 获取硬件 UUID
    /// 对应 JS: qx() async function
    async fn get_hardware_uuid(&self) -> Result<(String, UuidSource), String> {
        let platform = std::env::consts::OS;

        match platform {
            "windows" => self.get_windows_uuid(),
            "macos" => self.get_macos_uuid(),
            _ => {
                // Linux 等其他平台
                self.get_linux_uuid()
            }
        }
    }

    /// Windows: 通过 WMI 获取 ComputerSystemProduct UUID
    fn get_windows_uuid(&self) -> Result<(String, UuidSource), String> {
        use std::process::Command;

        // 方法1: WMIC
        let output = Command::new("wmic")
            .args(&["csproduct", "get", "UUID"])
            .output();

        if let Ok(out) = output {
            let stdout = String::from_utf8_lossy(&out.stdout);
            for line in stdout.lines() {
                let trimmed = line.trim();
                if !trimmed.is_empty()
                    && trimmed != "UUID"
                    && trimmed.len() > 10
                    && !trimmed.chars().all(|c| c == '0' || c == '-')
                    && !trimmed.chars().all(|c| c == 'F' || c == 'f' || c == '-')
                {
                    debug!("[DeviceId] Windows WMI UUID: {}", trimmed);
                    return Ok((trimmed.to_string(), UuidSource::Wmi));
                }
            }
        }

        // 方法2: PowerShell
        let output = Command::new("powershell")
            .args(&[
                "-NoProfile",
                "-Command",
                "(Get-WmiObject Win32_ComputerSystemProduct).UUID",
            ])
            .output();

        if let Ok(out) = output {
            let stdout = String::from_utf8_lossy(&out.stdout);
            let trimmed = stdout.trim();
            if trimmed.len() > 10
                && !trimmed.chars().all(|c| c == '0' || c == '-')
                && !trimmed.chars().all(|c| c == 'F' || c == 'f' || c == '-')
            {
                debug!("[DeviceId] Windows PowerShell UUID: {}", trimmed);
                return Ok((trimmed.to_string(), UuidSource::Wmi));
            }
        }

        // 方法3: 注册表
        if let Ok(value) = std::fs::read_to_string(
            r"C:\Program Files\SystemManufacturer\SystemProductName"
        ) {
            let trimmed = value.trim().to_string();
            if trimmed.len() > 10 {
                return Ok((trimmed, UuidSource::Fallback));
            }
        }

        // 方法4: 基于机器名+MAC 生成回退 UUID
        self.generate_fallback_uuid()
    }

    /// macOS: 通过 IOPlatformUUID 获取
    fn get_macos_uuid(&self) -> Result<(String, UuidSource), String> {
        use std::process::Command;

        let output = Command::new("ioreg")
            .args(&["-rd1", "-c", "IOPlatformExpertDevice"])
            .output()
            .map_err(|e| format!("ioreg 执行失败: {}", e))?;

        let stdout = String::from_utf8_lossy(&output.stdout);
        for line in stdout.lines() {
            if line.contains("IOPlatformUUID") {
                if let Some(uuid) = line.split('"').last() {
                    let trimmed = uuid.trim().trim_matches('"');
                    if trimmed.len() > 10 {
                        debug!("[DeviceId] macOS IOPlatformUUID: {}", trimmed);
                        return Ok((trimmed.to_string(), UuidSource::IoPlatform));
                    }
                }
            }
        }

        // 回退: system_profiler
        let output = Command::new("system_profiler")
            .args(&["SPHardwareDataType"])
            .output();

        if let Ok(out) = output {
            let stdout = String::from_utf8_lossy(&out.stdout);
            for line in stdout.lines() {
                if line.contains("UUID") || line.contains("Serial") {
                    let parts: Vec<&str> = line.split(':').collect();
                    if parts.len() >= 2 {
                        let trimmed = parts[1].trim();
                        if trimmed.len() > 10 {
                            return Ok((trimmed.to_string(), UuidSource::System));
                        }
                    }
                }
            }
        }

        self.generate_fallback_uuid()
    }

    /// Linux: 通过 /sys 或 dmidecode 获取
    fn get_linux_uuid(&self) -> Result<(String, UuidSource), String> {
        // 方法1: /sys/class/dmi/id/product_uuid
        if let Ok(uuid) = std::fs::read_to_string("/sys/class/dmi/id/product_uuid") {
            let trimmed = uuid.trim().to_string();
            if trimmed.len() > 10
                && !trimmed.chars().all(|c| c == '0' || c == '-')
            {
                return Ok((trimmed, UuidSource::System));
            }
        }

        // 方法2: /etc/machine-id
        if let Ok(id) = std::fs::read_to_string("/etc/machine-id") {
            let trimmed = id.trim().to_string();
            if trimmed.len() > 10 {
                return Ok((trimmed, UuidSource::System));
            }
        }

        // 方法3: dmidecode
        let output = std::process::Command::new("dmidecode")
            .args(&["-s", "system-uuid"])
            .output();

        if let Ok(out) = output {
            let trimmed = String::from_utf8_lossy(&out.stdout).trim().to_string();
            if trimmed.len() > 10 {
                return Ok((trimmed, UuidSource::System));
            }
        }

        self.generate_fallback_uuid()
    }

    /// 生成回退 UUID（基于主机名 + MAC 地址）
    fn generate_fallback_uuid(&self) -> Result<(String, UuidSource), String> {
        let hostname = if cfg!(target_os = "windows") {
            std::env::var("COMPUTERNAME").unwrap_or_else(|_| "unknown-host".to_string())
        } else {
            std::env::var("HOSTNAME").unwrap_or_else(|_| "unknown-host".to_string())
        };

        let mac = Self::get_primary_mac_address();

        let combined = format!("{}:{}", hostname, mac);
        let hash = Sha256::digest(combined.as_bytes());
        let uuid = format!(
            "{:08x}-{:04x}-{:04x}-{:04x}-{:012x}",
            u32::from_be_bytes([hash[0], hash[1], hash[2], hash[3]]),
            u16::from_be_bytes([hash[4], hash[5]]),
            u16::from_be_bytes([hash[6], hash[7]]),
            u16::from_be_bytes([hash[8], hash[9]]),
            u64::from_be_bytes([0, 0, hash[10], hash[11], hash[12], hash[13], hash[14], hash[15]])
                & 0xFFFFFFFFFFFF
        );

        debug!("[DeviceId] 回退 UUID: {}", uuid);
        Ok((uuid, UuidSource::Fallback))
    }

    /// 获取主网卡 MAC 地址
    fn get_primary_mac_address() -> String {
        if cfg!(target_os = "windows") {
            // Windows: getmac
            if let Ok(output) = std::process::Command::new("getmac")
                .args(&["/FO", "CSV", "/NH"])
                .output()
            {
                let stdout = String::from_utf8_lossy(&output.stdout);
                for line in stdout.lines() {
                    let parts: Vec<&str> = line.split(',').collect();
                    if parts.len() >= 2 {
                        let mac = parts[1].trim().trim_matches('"');
                        if mac.len() == 17 && mac.contains(':') {
                            return mac.to_string().replace('-', ":");
                        }
                    }
                }
            }
        } else {
            // macOS/Linux: ifconfig / ip link
            if let Ok(output) = std::process::Command::new("ifconfig")
                .arg("-a")
                .output()
            {
                let stdout = String::from_utf8_lossy(&output.stdout);
                let mac_re = regex::Regex::new(r"(?i)(?:ether|HWaddr)\s+([0-9a-f:]{17})").ok();
                if let Some(re) = mac_re {
                    for line in stdout.lines() {
                        if let Some(caps) = re.captures(line) {
                            if let Some(m) = caps.get(1) {
                                return m.as_str().to_string();
                            }
                        }
                    }
                }
            }
        }

        "00:00:00:00:00:00".to_string()
    }

    /// 将 UUID 哈希为设备 ID
    /// 对应 JS: zx(t) function
    pub fn hash_device_id(uuid: &str) -> String {
        let prefix = if cfg!(target_os = "macos") {
            "mac-hw-"
        } else {
            "win-hw-"
        };

        let hash = Sha256::digest(uuid.to_lowercase().as_bytes());
        let hex = hex::encode(hash);
        let truncated = &hex[..32];

        format!("{}{}", prefix, truncated)
    }
}

impl Default for DeviceIdManager {
    fn default() -> Self {
        Self::new()
    }
}

// ============================================================================
// 全局设备 ID 实例
// ============================================================================

/// 全局设备 ID 管理器（lazy_static 或 once_cell）
static DEVICE_ID_MANAGER: std::sync::LazyLock<DeviceIdManager> =
    std::sync::LazyLock::new(DeviceIdManager::new);

/// 获取全局设备 ID（异步初始化）
pub async fn get_device_id() -> String {
    DEVICE_ID_MANAGER.init_device_id().await
}

/// 获取全局设备 ID（同步，需先初始化）
pub fn get_device_id_sync() -> String {
    DEVICE_ID_MANAGER.get_device_id_sync()
}

/// 获取设备指纹（IPC 接口）
pub async fn get_fingerprint() -> DeviceFingerprintResult {
    DEVICE_ID_MANAGER.get_fingerprint().await
}

/// 获取真实设备指纹（IPC 接口）
pub fn get_real_fingerprint() -> DeviceFingerprintResult {
    DEVICE_ID_MANAGER.get_real_fingerprint()
}

// ============================================================================
// 辅助函数
// ============================================================================

/// 验证 UUID 是否有效（非全0/全F）
pub fn is_valid_uuid(uuid: &str) -> bool {
    let lower = uuid.to_lowercase();
    if lower.len() < 10 {
        return false;
    }
    // 检查是否全为 0
    if lower.chars().all(|c| c == '0' || c == '-') {
        return false;
    }
    // 检查是否全为 f
    if lower.chars().all(|c| c == 'f' || c == '-') {
        return false;
    }
    // 检查是否为 "undefined"
    if lower == "undefined" {
        return false;
    }
    true
}

/// 从 UUID 字符串中提取纯十六进制部分
pub fn extract_hex_from_uuid(uuid: &str) -> String {
    uuid.chars()
        .filter(|c| c.is_ascii_hexdigit())
        .collect()
}

/// 格式化 UUID 为标准格式 (8-4-4-4-12)
pub fn format_uuid(hex: &str) -> String {
    if hex.len() < 32 {
        return hex.to_string();
    }
    format!(
        "{}-{}-{}-{}-{}",
        &hex[0..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..32]
    )
}
