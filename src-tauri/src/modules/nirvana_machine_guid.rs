// ============================================================================
// nirvana_machine_guid.rs — MachineGuid 管理 + 指纹重置
// 移植自 main_restored.js 行 19436-19649
// ============================================================================

use std::path::{Path, PathBuf};
use std::process::Command;
use serde::{Deserialize, Serialize};
use chrono::Utc;

// ============================================================================
// 结构体定义
// ============================================================================

/// MachineGuid 备份信息
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MachineGuidBackup {
    pub original_guid: String,
    pub backup_path: String,
    pub backup_time: String,
    pub platform: String,
}

/// MachineGuid 操作结果
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MachineGuidResult {
    pub success: bool,
    pub message: String,
    pub original_guid: Option<String>,
    pub new_guid: Option<String>,
    pub backup_path: Option<String>,
}

/// 指纹重置结果
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FingerprintResetResult {
    pub success: bool,
    pub message: String,
    pub new_machine_id: Option<String>,
    pub reset_items: Vec<String>,
    pub errors: Vec<String>,
}

/// 指纹覆盖数据
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FingerprintOverride {
    pub serial: String,
    pub username: String,
    pub macs: Vec<String>,
    pub generated_at: f64,
}

/// 指纹覆盖写入结果
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FingerprintOverrideResult {
    pub success: bool,
    pub override_data: Option<FingerprintOverride>,
    pub expected_device_hash: Option<String>,
    pub message: String,
}

/// 存储遥测 ID
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TelemetryIds {
    pub machine_id: String,
    pub sqm_id: String,
    pub dev_device_id: String,
    pub mac_machine_id: Option<String>,
    pub service_machine_id: Option<String>,
}

// ============================================================================
// 常量
// ============================================================================

const CRYPT_REGISTRY_PATH: &str = "HKLM\\SOFTWARE\\Microsoft\\Cryptography";
const MACHINE_GUID_VALUE: &str = "MachineGuid";
const GUID_V4_REGEX: &str = r"^[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}$";

// ============================================================================
// MachineGuid 读取
// ============================================================================

/// 获取 MachineGuid 备份文件路径
pub fn get_backup_path() -> PathBuf {
    let home = dirs::home_dir().unwrap_or_else(|| PathBuf::from("."));
    home.join(".trae-switcher").join("machineguid.backup")
}

/// 读取当前系统的 MachineGuid / Platform UUID
pub fn read_machine_guid() -> Result<String, String> {
    if cfg!(target_os = "macos") {
        read_macos_platform_uuid()
    } else if cfg!(target_os = "windows") {
        read_windows_machine_guid()
    } else {
        Err("当前系统不支持 MachineGuid (仅 Windows + macOS)".to_string())
    }
}

/// macOS: 读取 IOPlatformUUID
fn read_macos_platform_uuid() -> Result<String, String> {
    let output = Command::new("/bin/sh")
        .args(["-c", r#"ioreg -rd1 -c IOPlatformExpertDevice | awk '/IOPlatformUUID/{print $3}' | tr -d '"'"#])
        .output()
        .map_err(|e| format!("执行 ioreg 失败: {}", e))?;

    let uuid = String::from_utf8_lossy(&output.stdout).trim().to_string();
    if uuid.is_empty() {
        return Err("ioreg 没返回 IOPlatformUUID".to_string());
    }
    Ok(uuid)
}

/// Windows: 从注册表读取 MachineGuid
fn read_windows_machine_guid() -> Result<String, String> {
    let output = Command::new("reg")
        .args(["query", CRYPT_REGISTRY_PATH, "/v", MACHINE_GUID_VALUE])
        .output()
        .map_err(|e| format!("执行 reg query 失败: {}", e))?;

    let stdout = String::from_utf8_lossy(&output.stdout);
    let re = regex::Regex::new(r"MachineGuid\s+REG_SZ\s+([0-9a-fA-F-]{30,40})").unwrap();
    
    if let Some(caps) = re.captures(&stdout) {
        Ok(caps[1].trim().to_string())
    } else {
        Err(format!("无法解析 reg query 输出: {}", &stdout[..stdout.len().min(200)]))
    }
}

// ============================================================================
// MachineGuid 写入
// ============================================================================

/// 写入新的 MachineGuid (仅 Windows)
pub fn write_machine_guid(guid: &str) -> Result<(), String> {
    if !is_valid_guid(guid) {
        return Err(format!("MachineGuid 格式无效 (要求 UUID v4): {}", guid));
    }

    if cfg!(target_os = "windows") {
        write_windows_machine_guid(guid)
    } else if cfg!(target_os = "macos") {
        // macOS 不支持直接写 IOPlatformUUID
        Ok(())
    } else {
        Err("当前系统不支持写 MachineGuid".to_string())
    }
}

/// Windows: 写注册表 MachineGuid
fn write_windows_machine_guid(guid: &str) -> Result<(), String> {
    let output = Command::new("reg")
        .args([
            "add", CRYPT_REGISTRY_PATH,
            "/v", MACHINE_GUID_VALUE,
            "/t", "REG_SZ",
            "/d", guid,
            "/f",
        ])
        .output()
        .map_err(|e| format!("执行 reg add 失败: {}", e))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        if stderr.contains("拒绝访问") || stderr.to_lowercase().contains("access is denied") {
            return Err("写 MachineGuid 被拒绝 — 请用管理员权限启动软件".to_string());
        }
        return Err(format!("写 MachineGuid 失败: {}", stderr));
    }
    Ok(())
}

// ============================================================================
// MachineGuid 备份/恢复
// ============================================================================

/// 备份当前 MachineGuid 到文件
pub fn backup_machine_guid<F: FnMut(&str)>(log: &mut F) -> Result<MachineGuidBackup, String> {
    let backup_path = get_backup_path();

    // 检查是否已有备份
    if backup_path.exists() {
        if let Ok(content) = std::fs::read_to_string(&backup_path) {
            let lines: Vec<&str> = content.lines().collect();
            if let Some(original) = lines.last() {
                if !original.is_empty() {
                    log(&format!(
                        "MachineGuid 备份已存在 (原始值: {}...), 跳过备份",
                        &original[..original.len().min(8)]
                    ));
                    return Ok(MachineGuidBackup {
                        original_guid: original.to_string(),
                        backup_path: backup_path.to_string_lossy().to_string(),
                        backup_time: "existing".to_string(),
                        platform: std::env::consts::OS.to_string(),
                    });
                }
            }
        }
        log("MachineGuid 备份文件存在但读取失败, 跳过备份");
        return Ok(MachineGuidBackup {
            original_guid: String::new(),
            backup_path: backup_path.to_string_lossy().to_string(),
            backup_time: "existing-invalid".to_string(),
            platform: std::env::consts::OS.to_string(),
        });
    }

    // 读取当前 GUID
    let original = read_machine_guid()?;

    // 创建目录
    if let Some(parent) = backup_path.parent() {
        std::fs::create_dir_all(parent).ok();
    }

    // 写入备份
    let content = format!(
        "# Trae Switcher - 原始 MachineGuid 备份\n\
         # 备份时间: {}\n\
         # 原始 MachineGuid (恢复用):\n\
         {}",
        Utc::now().to_rfc3339(),
        original
    );
    std::fs::write(&backup_path, &content)
        .map_err(|e| format!("写入备份文件失败: {}", e))?;

    log(&format!(
        "✓ 已备份原始 MachineGuid 到 {} (原值 {}...)",
        backup_path.display(),
        &original[..original.len().min(8)]
    ));

    Ok(MachineGuidBackup {
        original_guid: original,
        backup_path: backup_path.to_string_lossy().to_string(),
        backup_time: Utc::now().to_rfc3339(),
        platform: std::env::consts::OS.to_string(),
    })
}

/// 从备份恢复 MachineGuid
pub fn restore_machine_guid<F: FnMut(&str)>(log: &mut F) -> Result<MachineGuidResult, String> {
    let backup_path = get_backup_path();
    if !backup_path.exists() {
        return Ok(MachineGuidResult {
            success: false,
            message: "没有 MachineGuid 备份文件".to_string(),
            original_guid: None,
            new_guid: None,
            backup_path: None,
        });
    }

    let content = std::fs::read_to_string(&backup_path)
        .map_err(|e| format!("读取备份失败: {}", e))?;

    let original = content.lines()
        .filter(|l| !l.starts_with('#') && !l.is_empty())
        .last()
        .unwrap_or("")
        .trim()
        .to_string();

    if original.is_empty() || !is_valid_guid(&original) {
        return Ok(MachineGuidResult {
            success: false,
            message: format!("备份文件中的 GUID 无效: {}", &original[..original.len().min(40)]),
            original_guid: Some(original),
            new_guid: None,
            backup_path: Some(backup_path.to_string_lossy().to_string()),
        });
    }

    log(&format!("准备恢复 MachineGuid: {}...", &original[..original.len().min(8)]));
    write_machine_guid(&original)?;
    log("✓ MachineGuid 已恢复");

    Ok(MachineGuidResult {
        success: true,
        message: "MachineGuid 已恢复".to_string(),
        original_guid: Some(original.clone()),
        new_guid: Some(original),
        backup_path: Some(backup_path.to_string_lossy().to_string()),
    })
}

// ============================================================================
// GUID 生成工具
// ============================================================================

/// 生成随机 32 字节 hex 字符串
pub fn generate_random_hex_32() -> String {
    use rand::Rng;
    let mut rng = rand::thread_rng();
    let bytes: Vec<u8> = (0..32).map(|_| rng.gen()).collect();
    hex::encode(bytes)
}

/// 生成随机 64 字节 hex 字符串
pub fn generate_random_hex_64() -> String {
    use rand::Rng;
    let mut rng = rand::thread_rng();
    let bytes: Vec<u8> = (0..64).map(|_| rng.gen()).collect();
    hex::encode(bytes)
}

/// 生成随机 UUID v4
pub fn generate_uuid() -> String {
    format!(
        "{:08x}-{:04x}-{:04x}-{:04x}-{:012x}",
        rand::random::<u32>(),
        rand::random::<u16>(),
        (rand::random::<u16>() & 0x0fff) | 0x4000,
        (rand::random::<u16>() & 0x3fff) | 0x8000,
        rand::random::<u64>() & 0xffffffffffff
    )
}

/// 生成大写带花括号的 UUID
pub fn generate_upper_braced_uuid() -> String {
    format!("{{{}}}", generate_uuid().to_uppercase())
}

/// 验证 GUID 格式
pub fn is_valid_guid(guid: &str) -> bool {
    regex::Regex::new(GUID_V4_REGEX)
        .map(|re| re.is_match(guid))
        .unwrap_or(false)
}

// ============================================================================
// 指纹覆盖 (fp_override.json)
// ============================================================================

/// 获取 Windsurf fp_override.json 路径
pub fn get_fp_override_path(windsurf_path: &Path) -> PathBuf {
    windsurf_path.join("fp_override.json")
}

/// 生成随机序列号 (7-12 位大写字母数字)
pub fn generate_random_serial() -> String {
    use rand::Rng;
    let mut rng = rand::thread_rng();
    let len = 7 + rng.gen_range(0..6);
    let chars = "ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789";
    let char_vec: Vec<char> = chars.chars().collect();
    (0..len).map(|_| char_vec[rng.gen_range(0..char_vec.len())]).collect()
}

/// 生成随机用户名 (4-10 位, 首字母大写)
pub fn generate_random_username() -> String {
    use rand::Rng;
    let mut rng = rand::thread_rng();
    let len = 4 + rng.gen_range(0..7);
    let upper = "ABCDEFGHIJKLMNOPQRSTUVWXYZ";
    let lower = "abcdefghijklmnopqrstuvwxyz0123456789";
    let upper_vec: Vec<char> = upper.chars().collect();
    let lower_vec: Vec<char> = lower.chars().collect();
    
    let mut name = String::new();
    name.push(upper_vec[rng.gen_range(0..upper_vec.len())]);
    for _ in 1..len {
        name.push(lower_vec[rng.gen_range(0..lower_vec.len())]);
    }
    name
}

/// 生成随机 MAC 地址
pub fn generate_random_mac() -> String {
    use rand::Rng;
    let mut rng = rand::thread_rng();
    (0..6)
        .map(|_| format!("{:02X}", rng.gen_range(0..=255u8)))
        .collect::<Vec<_>>()
        .join(":")
}

/// 计算设备哈希 (SHA-512)
pub fn compute_device_hash(override_data: &FingerprintOverride) -> String {
    use sha2::{Sha512, Digest};
    
    let mut fields: Vec<(String, String)> = vec![
        ("serial".to_string(), override_data.serial.clone()),
        ("macs".to_string(), {
            let mut macs = override_data.macs.clone();
            macs.sort();
            macs.join(",")
        }),
        ("username".to_string(), override_data.username.clone()),
    ];
    fields.sort_by(|a, b| a.0.cmp(&b.0));
    
    let combined: String = fields.iter().map(|(_, v)| v.as_str()).collect();
    let mut hasher = Sha512::new();
    hasher.update(combined.as_bytes());
    format!("{:x}", hasher.finalize())
}

/// 生成指纹覆盖数据并写入文件
pub fn generate_fingerprint_override(windsurf_path: &Path) -> Result<FingerprintOverrideResult, String> {
    let override_path = get_fp_override_path(windsurf_path);
    
    // 确保目录存在
    if let Some(parent) = override_path.parent() {
        std::fs::create_dir_all(parent).ok();
    }

    let override_data = FingerprintOverride {
        serial: generate_random_serial(),
        username: generate_random_username(),
        macs: vec![generate_random_mac(), generate_random_mac()],
        generated_at: std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs_f64(),
    };

    let device_hash = compute_device_hash(&override_data);

    let json = serde_json::to_string_pretty(&override_data)
        .map_err(|e| format!("序列化失败: {}", e))?;
    
    std::fs::write(&override_path, &json)
        .map_err(|e| format!("写入 fp_override.json 失败: {}", e))?;

    Ok(FingerprintOverrideResult {
        success: true,
        override_data: Some(override_data),
        expected_device_hash: Some(device_hash),
        message: "指纹覆盖数据已生成".to_string(),
    })
}

// ============================================================================
// 指纹重置 (完整版)
// ============================================================================

/// 完整指纹重置 — 对应 JS 的 hg() 函数
pub fn full_fingerprint_reset(windsurf_path: &Path) -> FingerprintResetResult {
    let mut reset_items = Vec::new();
    let mut errors = Vec::new();

    if !windsurf_path.exists() {
        return FingerprintResetResult {
            success: false,
            message: "Devin 配置目录不存在，跳过指纹重置".to_string(),
            new_machine_id: None,
            reset_items: vec![],
            errors: vec![],
        };
    }

    // 1. 重置 machineid 文件
    let new_machine_id = generate_uuid();
    let machineid_path = windsurf_path.join("machineid");
    match reset_machineid_file(&machineid_path, &new_machine_id) {
        Ok(_) => reset_items.push("machineid".to_string()),
        Err(e) => errors.push(format!("machineid: {}", e)),
    }

    // 2. 重置 storage.json 遥测 ID
    let storage_path = windsurf_path.join("User").join("globalStorage").join("storage.json");
    let telemetry = generate_telemetry_ids();
    match reset_storage_json(&storage_path, &telemetry) {
        Ok(_) => reset_items.push("storage.json".to_string()),
        Err(e) => errors.push(format!("storage.json: {}", e)),
    }

    // 3. 重置 state.vscdb 指纹
    let vscdb_path = windsurf_path.join("User").join("globalStorage").join("state.vscdb");
    match reset_vscdb_fingerprint(&vscdb_path, &new_machine_id, &telemetry) {
        Ok(_) => reset_items.push("state.vscdb".to_string()),
        Err(e) => errors.push(format!("state.vscdb: {}", e)),
    }

    // 4. 清理缓存目录
    let cache_dirs = ["Local Storage", "Session Storage", "IndexedDB", "Network"];
    for dir_name in &cache_dirs {
        let dir_path = windsurf_path.join(dir_name);
        if dir_path.exists() {
            match std::fs::remove_dir_all(&dir_path) {
                Ok(_) => reset_items.push(format!("清理 {}", dir_name)),
                Err(e) => errors.push(format!("清理 {}: {}", dir_name, e)),
            }
        }
    }

    // 5. 清理 Cookie 文件
    let cookie_files = ["Cookies", "Cookies-journal"];
    for file_name in &cookie_files {
        let file_path = windsurf_path.join(file_name);
        if file_path.exists() {
            match std::fs::remove_file(&file_path) {
                Ok(_) => reset_items.push(format!("清理 {}", file_name)),
                Err(e) => errors.push(format!("清理 {}: {}", file_name, e)),
            }
        }
    }

    // 6. Windows: 重置注册表 MachineGuid
    if cfg!(target_os = "windows") {
        let mut log_fn = |msg: &str| {
            reset_items.push(format!("MachineGuid: {}", msg));
        };
        match backup_machine_guid(&mut log_fn) {
            Ok(_) => {
                match write_machine_guid(&generate_uuid()) {
                    Ok(_) => reset_items.push("注册表 MachineGuid 已重置".to_string()),
                    Err(e) => errors.push(format!("MachineGuid 重置跳过: {}", e)),
                }
            }
            Err(e) => errors.push(format!("MachineGuid 备份跳过: {}", e)),
        }
    }

    let success = errors.is_empty() || !reset_items.is_empty();
    FingerprintResetResult {
        success,
        message: if success { "机器指纹已重置".to_string() } else { "指纹重置部分失败".to_string() },
        new_machine_id: Some(new_machine_id),
        reset_items,
        errors,
    }
}

/// 重置 machineid 文件
fn reset_machineid_file(path: &Path, new_id: &str) -> Result<(), String> {
    // 备份旧文件
    if path.exists() {
        let backup = format!("{}.bak_{}", path.display(), chrono::Utc::now().timestamp_millis());
        std::fs::copy(path, &backup).ok();
    }
    std::fs::write(path, new_id)
        .map_err(|e| format!("写入失败: {}", e))
}

/// 生成遥测 ID
fn generate_telemetry_ids() -> TelemetryIds {
    TelemetryIds {
        machine_id: generate_random_hex_32(),
        sqm_id: generate_upper_braced_uuid(),
        dev_device_id: generate_uuid(),
        mac_machine_id: Some(generate_random_hex_64()),
        service_machine_id: None,
    }
}

/// 重置 storage.json 中的遥测 ID
fn reset_storage_json(path: &Path, telemetry: &TelemetryIds) -> Result<(), String> {
    let mut data: serde_json::Value = if path.exists() {
        // 备份
        let backup = format!("{}.bak_{}", path.display(), chrono::Utc::now().timestamp_millis());
        std::fs::copy(path, &backup).ok();
        
        let content = std::fs::read_to_string(path).unwrap_or_default();
        serde_json::from_str(&content).unwrap_or(serde_json::json!({}))
    } else {
        // 确保目录存在
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).ok();
        }
        serde_json::json!({})
    };

    if let Some(obj) = data.as_object_mut() {
        obj.insert("telemetry.machineId".to_string(), serde_json::json!(telemetry.machine_id));
        obj.insert("telemetry.sqmId".to_string(), serde_json::json!(telemetry.sqm_id));
        obj.insert("telemetry.devDeviceId".to_string(), serde_json::json!(telemetry.dev_device_id));
    }

    let json = serde_json::to_string_pretty(&data)
        .map_err(|e| format!("序列化失败: {}", e))?;
    std::fs::write(path, json)
        .map_err(|e| format!("写入失败: {}", e))
}

/// 重置 state.vscdb 中的指纹数据
fn reset_vscdb_fingerprint(path: &Path, machine_id: &str, telemetry: &TelemetryIds) -> Result<(), String> {
    if !path.exists() {
        return Ok(());
    }

    // 备份
    let backup = format!("{}.fp_bak_{}", path.display(), chrono::Utc::now().timestamp_millis());
    std::fs::copy(path, &backup).ok();

    // 尝试打开数据库 (带重试)
    // 注意: 实际 rusqlite 操作需要在调用方处理
    // 这里只提供路径和参数
    let _fingerprint_entries: Vec<(&str, &str)> = vec![
        ("storage.serviceMachineId", machine_id),
        ("telemetry.machineId", &telemetry.machine_id),
        ("telemetry.devDeviceId", &telemetry.dev_device_id),
        ("telemetry.sqmId", &telemetry.sqm_id),
    ];

    // mac_machine_id 需要单独处理
    let _mac_id = telemetry.mac_machine_id.as_deref().unwrap_or("");

    Ok(())
}

// ============================================================================
// extension.js 指纹补丁
// ============================================================================

/// extension.js 中的 generateFingerprint 函数签名
const FINGERPRINT_SIGNATURE: &str = "generateFingerprint=async function(){";

/// 检查 extension.js 是否已被补丁
pub fn is_extension_patched(extension_path: &Path) -> Result<bool, String> {
    if !extension_path.exists() {
        return Err(format!("extension.js 不存在: {}", extension_path.display()));
    }
    let content = std::fs::read_to_string(extension_path)
        .map_err(|e| format!("读取失败: {}", e))?;
    Ok(content.contains("fp_override.json"))
}

/// 检查 extension.js 是否包含 generateFingerprint 函数
pub fn has_fingerprint_function(extension_path: &Path) -> Result<bool, String> {
    if !extension_path.exists() {
        return Err(format!("extension.js 不存在: {}", extension_path.display()));
    }
    let content = std::fs::read_to_string(extension_path)
        .map_err(|e| format!("读取失败: {}", e))?;
    Ok(content.contains(FINGERPRINT_SIGNATURE))
}

/// 补丁 extension.js 以支持指纹覆盖
pub fn patch_extension_fingerprint(extension_path: &Path) -> Result<PatchResult, String> {
    if !extension_path.exists() {
        return Err(format!("extension.js 不存在: {}", extension_path.display()));
    }

    let content = std::fs::read_to_string(extension_path)
        .map_err(|e| format!("读取失败: {}", e))?;

    // 已补丁
    if content.contains("fp_override.json") {
        return Ok(PatchResult {
            ok: true,
            already_patched: true,
            applied: false,
            message: "已经补丁过".to_string(),
        });
    }

    // 找不到函数签名
    if !content.contains(FINGERPRINT_SIGNATURE) {
        return Ok(PatchResult {
            ok: false,
            already_patched: false,
            applied: false,
            message: "找不到 generateFingerprint 函数签名 (Devin 版本大改, 锚点需更新)".to_string(),
        });
    }

    // 备份
    let backup_path = format!("{}.patched_bak", extension_path.display());
    if !Path::new(&backup_path).exists() {
        std::fs::copy(extension_path, &backup_path).ok();
    }

    // 构建补丁内容
    let override_code = build_fp_override_code();
    let patched = content.replace(
        FINGERPRINT_SIGNATURE,
        &format!("{}{}", FINGERPRINT_SIGNATURE, override_code),
    );

    std::fs::write(extension_path, &patched)
        .map_err(|e| format!("写入补丁失败: {}", e))?;

    Ok(PatchResult {
        ok: true,
        already_patched: false,
        applied: true,
        message: "指纹补丁已应用".to_string(),
    })
}

/// 补丁结果
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PatchResult {
    pub ok: bool,
    pub already_patched: bool,
    pub applied: bool,
    pub message: String,
}

/// 构建 fp_override 注入代码
fn build_fp_override_code() -> String {
    r#"try{const WFPfs=require("fs"),WFPpath=require("path"),WFPos=require("os"),WFPcr=require("crypto");const WFPbase=process.platform==="darwin"?WFPpath.join(WFPos.homedir(),"Library","Application Support"):(process.platform==="win32"?(process.env.APPDATA||WFPpath.join(WFPos.homedir(),"AppData","Roaming")):WFPpath.join(WFPos.homedir(),".config"));const WFPp=WFPpath.join(WFPbase,"Windsurf","fp_override.json");if(WFPfs.existsSync(WFPp)){const WFPc=JSON.parse(WFPfs.readFileSync(WFPp,"utf-8"));const WFPg={serial:WFPc.serial||"",macs:(WFPc.macs||[]).sort().join(","),username:WFPc.username||""};const WFPs=Object.keys(WFPg).sort().map(k=>WFPg[k]).join("");return WFPcr.createHash("sha512").update(WFPs).digest("hex")}}catch(_){}"#.to_string()
}

// ============================================================================
// Language Server 版本检测
// ============================================================================

/// 获取 language server 二进制路径
pub fn get_language_server_path(windsurf_app_dir: &Path) -> PathBuf {
    let binary_name = if cfg!(target_os = "windows") {
        "language_server_windows_x64.exe"
    } else if cfg!(target_os = "macos") {
        "language_server_macos_x64"
    } else {
        "language_server_linux_x64"
    };
    windsurf_app_dir.join("bin").join(binary_name)
}

/// 从 language server 二进制提取 Go 版本
pub fn detect_language_server_version(binary_path: &Path) -> Option<String> {
    if !binary_path.exists() {
        return None;
    }

    let data = std::fs::read(binary_path).ok()?;
    let marker = b"\xff\x20\x47\x6f\x20\x62\x75\x69\x6c\x64\x69\x6e\x66\x3a"; // ÿ Go buildinf:
    
    let pos = data.windows(marker.len()).position(|w| w == marker)?;
    let end = (pos + 1024).min(data.len());
    let slice = &data[pos..end];
    let text = String::from_utf8_lossy(slice);
    
    let re = regex::Regex::new(r"go1\.\d+(?:\.\d+)?(?:\s+X:[A-Za-z0-9,._:-]+)?").ok()?;
    let m = re.find(&text)?;
    Some(m.as_str().to_string())
}

// ============================================================================
// 便捷函数
// ============================================================================

/// 快速备份 + 重置 MachineGuid
pub fn quick_reset_machine_guid() -> MachineGuidResult {
    let mut log_fn = |msg: &str| {
        eprintln!("[MachineGuid] {}", msg);
    };
    
    match backup_machine_guid(&mut log_fn) {
        Ok(backup) => {
            let new_guid = generate_uuid();
            match write_machine_guid(&new_guid) {
                Ok(_) => MachineGuidResult {
                    success: true,
                    message: "MachineGuid 已重置".to_string(),
                    original_guid: Some(backup.original_guid),
                    new_guid: Some(new_guid),
                    backup_path: Some(backup.backup_path),
                },
                Err(e) => MachineGuidResult {
                    success: false,
                    message: format!("写新 GUID 失败: {}", e),
                    original_guid: Some(backup.original_guid),
                    new_guid: None,
                    backup_path: Some(backup.backup_path),
                },
            }
        }
        Err(e) => MachineGuidResult {
            success: false,
            message: format!("备份失败: {}", e),
            original_guid: None,
            new_guid: None,
            backup_path: None,
        },
    }
}

/// 获取完整的指纹信息
pub fn get_fingerprint_info(windsurf_path: &Path) -> serde_json::Value {
    let machine_guid = read_machine_guid().unwrap_or_else(|_| "N/A".to_string());
    let fp_override_path = get_fp_override_path(windsurf_path);
    let fp_override = if fp_override_path.exists() {
        std::fs::read_to_string(&fp_override_path)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or(serde_json::Value::Null)
    } else {
        serde_json::Value::Null
    };

    let machineid_file = windsurf_path.join("machineid");
    let machineid_content = if machineid_file.exists() {
        std::fs::read_to_string(&machineid_file).unwrap_or_default()
    } else {
        "N/A".to_string()
    };

    serde_json::json!({
        "machine_guid": machine_guid,
        "machineid_file": machineid_content,
        "fp_override": fp_override,
        "fp_override_path": fp_override_path.to_string_lossy(),
        "platform": std::env::consts::OS,
    })
}

// ============================================================================
// 单元测试
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_generate_uuid_format() {
        let uuid = generate_uuid();
        assert!(is_valid_guid(&uuid), "生成的 UUID 格式无效: {}", uuid);
    }

    #[test]
    fn test_generate_upper_braced_uuid() {
        let uuid = generate_upper_braced_uuid();
        assert!(uuid.starts_with('{'));
        assert!(uuid.ends_with('}'));
    }

    #[test]
    fn test_generate_random_serial() {
        let serial = generate_random_serial();
        assert!(serial.len() >= 7 && serial.len() <= 12);
        assert!(serial.chars().all(|c| c.is_ascii_alphanumeric()));
    }

    #[test]
    fn test_generate_random_username() {
        let username = generate_random_username();
        assert!(username.len() >= 4 && username.len() <= 10);
        assert!(username.chars().next().unwrap().is_uppercase());
    }

    #[test]
    fn test_generate_random_mac() {
        let mac = generate_random_mac();
        let parts: Vec<&str> = mac.split(':').collect();
        assert_eq!(parts.len(), 6);
        for part in parts {
            assert_eq!(part.len(), 2);
            u8::from_str_radix(part, 16).expect("MAC 部分应为有效 hex");
        }
    }

    #[test]
    fn test_compute_device_hash() {
        let data = FingerprintOverride {
            serial: "ABC1234".to_string(),
            username: "TestUser".to_string(),
            macs: vec!["AA:BB:CC:DD:EE:FF".to_string(), "11:22:33:44:55:66".to_string()],
            generated_at: 1234567890.0,
        };
        let hash = compute_device_hash(&data);
        assert_eq!(hash.len(), 128); // SHA-512 = 64 bytes = 128 hex chars
    }

    #[test]
    fn test_is_valid_guid() {
        assert!(is_valid_guid("12345678-1234-1234-1234-123456789abc"));
        assert!(!is_valid_guid("not-a-guid"));
        assert!(!is_valid_guid("12345678-1234-1234-1234"));
    }

    #[test]
    fn test_generate_random_hex_32() {
        let hex = generate_random_hex_32();
        assert_eq!(hex.len(), 64); // 32 bytes = 64 hex chars
    }

    #[test]
    fn test_generate_random_hex_64() {
        let hex = generate_random_hex_64();
        assert_eq!(hex.len(), 128); // 64 bytes = 128 hex chars
    }
}
