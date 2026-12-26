//! 无忧小助手 — Windsurf 指纹重置模块。
//!
//! 移植自 main_restored.js 行 19524-19649（`hg` / `resetFingerprint` 函数）。
//! 功能：重置 machineid 文件、storage.json 中的 telemetry 字段、
//!       state.vscdb 中的指纹数据、清理缓存目录、Windows 注册表 MachineGuid。

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::Value;

use super::nirvana_common::*;

/// 指纹重置结果。
#[derive(Debug, Clone, serde::Serialize)]
pub struct FingerprintResetResult {
    pub success: bool,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub new_machine_id: Option<String>,
}

/// 重置 Windsurf 本地指纹。
/// 移植自原版 `hg()` 函数。
pub fn reset_fingerprint(windsurf_path: &Path) -> Result<FingerprintResetResult, String> {
    if !windsurf_path.exists() {
        return Ok(FingerprintResetResult {
            success: false,
            message: "Devin 配置目录不存在，跳过指纹重置".to_string(),
            new_machine_id: None,
        });
    }

    // 1. 重置 machineid 文件
    let machineid_path = windsurf_path.join("machineid");
    let new_machine_id = generate_uuid_v4();
    if machineid_path.exists() {
        let backup = format!("{}.bak_{}", machineid_path.display(), chrono_timestamp());
        let _ = fs::copy(&machineid_path, &backup);
    }
    match fs::write(&machineid_path, &new_machine_id) {
        Ok(_) => eprintln!("[FingerprintReset] machineid 已重置: {}", &new_machine_id[..16.min(new_machine_id.len())]),
        Err(e) => eprintln!("[FingerprintReset] machineid 写入失败: {}", e),
    }

    // 2. 重置 storage.json 中的 telemetry 字段
    let storage_json_path = windsurf_path.join("User").join("globalStorage").join("storage.json");
    let telemetry_data = serde_json::json!({
        "telemetry.machineId": generate_random_hex(32),
        "telemetry.sqmId": generate_upper_uuid(),
        "telemetry.devDeviceId": generate_uuid_v4()
    });

    if storage_json_path.exists() {
        let backup = format!("{}.bak_{}", storage_json_path.display(), chrono_timestamp());
        let _ = fs::copy(&storage_json_path, &backup);
        match fs::read_to_string(&storage_json_path) {
            Ok(content) => {
                let mut existing: Value = serde_json::from_str(&content).unwrap_or_default();
                if let (Some(obj), Some(telemetry)) = (existing.as_object_mut(), telemetry_data.as_object()) {
                    for (k, v) in telemetry {
                        obj.insert(k.clone(), v.clone());
                    }
                }
                if let Err(e) = fs::write(&storage_json_path, serde_json::to_string_pretty(&existing).unwrap_or_default()) {
                    eprintln!("[FingerprintReset] storage.json 写入失败: {}", e);
                } else {
                    eprintln!("[FingerprintReset] storage.json telemetry.* 已重置");
                }
            }
            Err(_) => {
                let _ = fs::write(&storage_json_path, serde_json::to_string_pretty(&telemetry_data).unwrap_or_default());
            }
        }
    } else {
        if let Some(parent) = storage_json_path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let _ = fs::write(&storage_json_path, serde_json::to_string_pretty(&telemetry_data).unwrap_or_default());
        eprintln!("[FingerprintReset] storage.json telemetry.* 已重置（新建）");
    }

    // 3. 重置 state.vscdb 中的指纹数据
    let vscdb_path = windsurf_path.join("User").join("globalStorage").join("state.vscdb");
    if vscdb_path.exists() {
        let backup = format!("{}.fp_bak_{}", vscdb_path.display(), chrono_timestamp());
        let _ = fs::copy(&vscdb_path, &backup);

        // 尝试打开数据库（重试 5 次）
        let mut conn = None;
        for attempt in 0..5 {
            match rusqlite::Connection::open(&vscdb_path) {
                Ok(c) => { conn = Some(c); break; }
                Err(_) => {
                    if attempt < 4 {
                        std::thread::sleep(std::time::Duration::from_millis(500));
                    }
                }
            }
        }

        if let Some(conn) = conn {
            let _ = conn.execute(
                "CREATE TABLE IF NOT EXISTS ItemTable (key TEXT PRIMARY KEY, value TEXT)",
                [],
            );

            let fingerprint_data = serde_json::json!({
                "storage.serviceMachineId": &new_machine_id,
                "telemetry.machineId": telemetry_data["telemetry.machineId"],
                "telemetry.macMachineId": generate_random_hex(64),
                "telemetry.devDeviceId": telemetry_data["telemetry.devDeviceId"],
                "telemetry.sqmId": telemetry_data["telemetry.sqmId"],
            });

            let tx = conn.unchecked_transaction();
            if let Ok(tx) = tx {
                if let Ok(mut stmt) = conn.prepare("INSERT OR REPLACE INTO ItemTable (key, value) VALUES (?, ?)") {
                    if let Some(obj) = fingerprint_data.as_object() {
                        for (k, v) in obj {
                            let val_str = v.as_str().unwrap_or("").to_string();
                            let _ = stmt.execute(rusqlite::params![k, val_str]);
                        }
                    }
                }
                let _ = tx.commit();
            }
            eprintln!("[FingerprintReset] state.vscdb 指纹 5 项已重置");
        } else {
            return Ok(FingerprintResetResult {
                success: false,
                message: "state.vscdb 打开失败（可能 Devin 未完全关闭）".to_string(),
                new_machine_id: Some(new_machine_id),
            });
        }
    }

    // 4. 清理缓存目录
    let cache_dirs = ["Local Storage", "Session Storage", "IndexedDB", "Network"];
    for dir_name in &cache_dirs {
        let path = windsurf_path.join(dir_name);
        if path.exists() {
            match fs::remove_dir_all(&path) {
                Ok(_) => eprintln!("[FingerprintReset] 已清理 {}", dir_name),
                Err(e) => eprintln!("[FingerprintReset] 清理 {} 失败: {}", dir_name, e),
            }
        }
    }

    // 5. 清理 Cookies 文件
    let cookie_files = ["Cookies", "Cookies-journal"];
    for file_name in &cookie_files {
        let path = windsurf_path.join(file_name);
        if path.exists() {
            let _ = fs::remove_file(&path);
        }
    }

    // 6. Windows: 重置注册表 MachineGuid
    #[cfg(target_os = "windows")]
    {
        match super::nirvana_common::reset_windows_machine_guid() {
            Ok(_) => eprintln!("[FingerprintReset] 注册表 MachineGuid 已重置"),
            Err(e) => eprintln!("[FingerprintReset] MachineGuid 重置跳过 (通常是非管理员): {}", e),
        }
    }

    Ok(FingerprintResetResult {
        success: true,
        message: "机器指纹已重置".to_string(),
        new_machine_id: Some(new_machine_id),
    })
}

// ──────────────────────────── 辅助函数 ────────────────────────────

/// 生成 UUID v4。
fn generate_uuid_v4() -> String {
    let r1 = rand_u32();
    let r2 = rand_u32();
    let r3 = (rand_u16() & 0x0FFF) | 0x4000;
    let r4 = (rand_u16() & 0x3FFF) | 0x8000;
    let r5 = rand_u64();
    format!(
        "{:08x}-{:04x}-{:04x}-{:04x}-{:012x}",
        r1,
        r2 & 0xFFFF,
        r3,
        r4,
        r5 & 0xFFFFFFFFFFFF
    )
}

/// 生成大写 UUID（带花括号）。
fn generate_upper_uuid() -> String {
    let r1 = rand_u32();
    let r2 = rand_u32();
    let r3 = rand_u32();
    let r4a = rand_u16();
    let r4b = rand_u16();
    let r5 = rand_u64();
    format!(
        "{{{:08X}-{:04X}-{:04X}-{:04X}-{:012X}}}",
        r1,
        r2 & 0xFFFF,
        r3 & 0xFFFF,
        (r4a & 0xFFFF),
        r5 & 0xFFFFFFFFFFFF
    )
}

/// 生成随机 hex 字符串。
fn generate_random_hex(bytes: usize) -> String {
    let mut result = String::with_capacity(bytes * 2);
    for _ in 0..bytes {
        result.push_str(&format!("{:02x}", rand_u32() as u8));
    }
    result
}

/// 获取当前时间戳。
fn chrono_timestamp() -> String {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    format!("{}", now)
}

/// 随机数辅助。
fn rand_u32() -> u32 {
    use std::collections::hash_map::RandomState;
    use std::hash::{BuildHasher, Hasher};
    let s = RandomState::new();
    let mut h = s.build_hasher();
    h.write_usize(std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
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
