//! 机器标识重置 —— 整块移植自「续杯管家」原版 `machine_reset.py`（477 行）。
//!
//! 权威源：`external/xubei_and_renewal/01_CursorXuBei_无感/decompiled/restored_source/xubei_restored/machine_reset.py`
//! 每个步骤均在注释中标注对应管家源文件行号，禁止自造行为。
//!
//! 本模块实现管家 `MachineIDResetter.reset()` 的九步（machine_reset.py:279-371）：
//!   1. 读旧指纹（:290 / :180-215）
//!   2. 生成 5 维新 ID（:126-134）
//!   3. 写 storage.json，含污染检测（:296-320）
//!   4. 写 Cursor/machineId 文件（:322-329）
//!   5. 写 wx_mid.json（:331-342）
//!   6. 写 wx_eh_map.json，old→new 累积映射上限 200 条（:344-350 / :219-245）
//!   7. 写 state.vscdb（:352-353 / :256-275）
//!   8. 写系统级 HKLM MachineGuid（:355-356 / :375-402）
//!   9. 写后回读校验（:358-369）
//! 附带：`write_token_file`（:67-74）、`clear_ratelimit_flag`（:100-107）。

use std::collections::HashMap;
use std::fs;
use std::path::Path;

use rand::RngCore;
use rusqlite::Connection;
use sha2::{Digest, Sha256, Sha512};
use uuid::Uuid;

use crate::modules::logger;

/// 5 维指纹键（管家 machine_reset.py:117-123）
pub const FINGERPRINT_KEYS: [&str; 5] = [
    "telemetry.devDeviceId",
    "telemetry.macMachineId",
    "telemetry.machineId",
    "telemetry.sqmId",
    "storage.serviceMachineId",
];

/// eh_map 累积映射上限，超出保留最新（管家 machine_reset.py:110 / :241-242）
pub const EH_MAP_MAX: usize = 200;

/// 污染前缀：hex("auth0|user_")（管家 machine_reset.py:113）
const POLLUTION_PREFIX_HEX: &str = "61757468307c757365725f";

/// 原子写文件。对应管家 `_atomic_write`（:460-477）：临时文件 → fsync → replace。
fn atomic_write(path: &Path, content: &str) -> Result<(), String> {
    crate::modules::atomic_write::write_string_atomic(path, content)
}

fn random_sha256_hex() -> String {
    let mut bytes = [0u8; 32];
    rand::thread_rng().fill_bytes(&mut bytes);
    format!("{:x}", Sha256::digest(bytes))
}

fn random_sha512_hex() -> String {
    let mut bytes = [0u8; 64];
    rand::thread_rng().fill_bytes(&mut bytes);
    format!("{:x}", Sha512::digest(bytes))
}

/// 生成 5 维新机器标识符。对应管家 `_generate_ids`（:126-134）。
pub fn generate_ids() -> HashMap<String, String> {
    let mut ids = HashMap::new();
    ids.insert(
        "telemetry.devDeviceId".to_string(),
        Uuid::new_v4().to_string(),
    );
    ids.insert("telemetry.macMachineId".to_string(), random_sha512_hex());
    ids.insert("telemetry.machineId".to_string(), random_sha256_hex());
    ids.insert(
        "telemetry.sqmId".to_string(),
        format!("{{{}}}", Uuid::new_v4().to_string().to_uppercase()),
    );
    ids.insert(
        "storage.serviceMachineId".to_string(),
        Uuid::new_v4().to_string(),
    );
    ids
}

/// 污染检测：telemetry.machineId 必须是 64 位小写 hex，否则判为污染。
/// 对应管家 `_detect_pollution`（:137-151）。
pub fn detect_pollution(data: &HashMap<String, String>) -> (bool, String) {
    let Some(mid) = data.get("telemetry.machineId") else {
        return (true, "telemetry.machineId 字段缺失".to_string());
    };
    let clean = mid.len() == 64
        && mid
            .chars()
            .all(|c| c.is_ascii_digit() || ('a'..='f').contains(&c));
    if clean {
        return (false, String::new());
    }
    let head32: String = mid.chars().take(32).collect();
    if mid.starts_with(POLLUTION_PREFIX_HEX) {
        return (
            true,
            format!(
                "telemetry.machineId 含 \"auth0|user_\" 污染前缀 (前 32 字符: {})",
                head32
            ),
        );
    }
    let head16: String = mid.chars().take(16).collect();
    (
        true,
        format!(
            "telemetry.machineId 不是 64 位小写 hex (长度 {}, 前 16 字符: {:?})",
            mid.len(),
            head16
        ),
    )
}

/// 截断映射表到上限，保留最新。对应管家 :241-242（`existing[-_EH_MAP_MAX:]`）。
/// 抽成纯函数便于单测。
pub fn trim_eh_map(mut entries: Vec<serde_json::Value>, max: usize) -> Vec<serde_json::Value> {
    if max == 0 {
        return Vec::new();
    }
    if entries.len() > max {
        let split_at = entries.len() - max;
        entries = entries.split_off(split_at);
    }
    entries
}

/// 读取重置前的旧指纹（5 维），供 old→new 映射使用。
/// 来源优先级：wx_mid.json → storage.json 补齐。对应管家 :180-215。
fn read_old_fingerprint_ids(cursor_root: &Path) -> HashMap<String, String> {
    let mut old: HashMap<String, String> = HashMap::new();

    // wx_mid.json（管家 :193-202）
    let wx_path = cursor_root.join("wx_mid.json");
    if wx_path.exists() {
        if let Ok(txt) = fs::read_to_string(&wx_path) {
            if let Ok(doc) = serde_json::from_str::<serde_json::Value>(&txt) {
                if let Some(v) = doc.get("machineId").and_then(|x| x.as_str()) {
                    if !v.is_empty() {
                        old.insert("telemetry.machineId".to_string(), v.to_string());
                    }
                }
                if let Some(v) = doc.get("macMachineId").and_then(|x| x.as_str()) {
                    if !v.is_empty() {
                        old.insert("telemetry.macMachineId".to_string(), v.to_string());
                    }
                }
                if let Some(v) = doc.get("devDeviceId").and_then(|x| x.as_str()) {
                    if !v.is_empty() {
                        old.insert("telemetry.devDeviceId".to_string(), v.to_string());
                    }
                }
            }
        }
    }

    // storage.json 补齐（管家 :204-213）
    let storage_path = cursor_root.join("storage.json");
    if storage_path.exists() {
        if let Ok(txt) = fs::read_to_string(&storage_path) {
            if let Ok(doc) = serde_json::from_str::<serde_json::Value>(&txt) {
                for k in FINGERPRINT_KEYS {
                    if old.contains_key(k) {
                        continue;
                    }
                    if let Some(v) = doc.get(k).and_then(|x| x.as_str()) {
                        if !v.is_empty() {
                            old.insert(k.to_string(), v.to_string());
                        }
                    }
                }
            }
        }
    }

    old
}

/// 把 old→new 追加进 wx_eh_map.json。对应管家 :219-245。
fn update_eh_fingerprint_map(
    cursor_root: &Path,
    old_ids: &HashMap<String, String>,
    new_ids: &HashMap<String, String>,
) -> Result<(), String> {
    let map_path = cursor_root.join("wx_eh_map.json");
    let mut existing: Vec<serde_json::Value> = Vec::new();
    if map_path.exists() {
        if let Ok(txt) = fs::read_to_string(&map_path) {
            if let Ok(doc) = serde_json::from_str::<serde_json::Value>(&txt) {
                if let Some(arr) = doc.get("mappings").and_then(|v| v.as_array()) {
                    existing = arr.clone();
                }
            }
        }
    }

    for k in FINGERPRINT_KEYS {
        let (Some(o), Some(n)) = (old_ids.get(k), new_ids.get(k)) else {
            continue;
        };
        // 管家 :235 只记录「等长且不同」的一对
        if o != n && o.len() == n.len() {
            let entry = serde_json::json!({ "old": o, "new": n });
            if !existing.contains(&entry) {
                existing.push(entry);
            }
        }
    }

    existing = trim_eh_map(existing, EH_MAP_MAX);

    let doc = serde_json::json!({ "mappings": existing });
    atomic_write(&map_path, &doc.to_string())
}

/// 把 5 维 ID 同步进 state.vscdb。对应管家 `_update_sqlite_db`（:256-275）。
fn update_sqlite_db(db_path: &Path, new_ids: &HashMap<String, String>) -> bool {
    if !db_path.exists() {
        return true;
    }
    match Connection::open(db_path) {
        Ok(conn) => {
            for (k, v) in new_ids {
                if v.is_empty() {
                    continue;
                }
                let _ = conn.execute(
                    "INSERT OR REPLACE INTO ItemTable (key, value) VALUES (?1, ?2)",
                    rusqlite::params![k, v],
                );
            }
            true
        }
        Err(e) => {
            logger::log_warn(&format!(
                "[MachineReset] state.vscdb 打开失败（不阻断）: {}",
                e
            ));
            false
        }
    }
}

/// 重置系统级 MachineGuid。对应管家 `_reset_windows_system_guid`（:375-402）。
///
/// 需要管理员权限；权限不足（UAC 拒绝）时**只记 diagnostics，不阻断整个换号流程**。
pub fn reset_windows_system_guid() -> Result<(), String> {
    use winreg::enums::{HKEY_LOCAL_MACHINE, KEY_SET_VALUE, KEY_WOW64_64KEY};
    use winreg::RegKey;

    let new_guid = Uuid::new_v4().to_string();
    let hklm = RegKey::predef(HKEY_LOCAL_MACHINE);
    let key = hklm
        .open_subkey_with_flags(
            "SOFTWARE\\Microsoft\\Cryptography",
            KEY_SET_VALUE | KEY_WOW64_64KEY,
        )
        .map_err(|e| format!("UAC 拒绝或无管理员权限: {}", e))?;
    key.set_value("MachineGuid", &new_guid)
        .map_err(|e| format!("写入 MachineGuid 失败: {}", e))
}

/// 重写 wx_token.txt。对应管家 `write_token_file`（:67-74）。
pub fn write_token_file(cursor_root: &Path, token: &str) -> bool {
    atomic_write(&cursor_root.join("wx_token.txt"), token).is_ok()
}

/// 删除限流标记文件（换号后调用，避免重复触发）。对应管家 `clear_ratelimit_flag`（:100-107）。
pub fn clear_ratelimit_flag(cursor_root: &Path) {
    let path = cursor_root.join("wx_ratelimit.flag");
    if path.exists() {
        let _ = fs::remove_file(&path);
    }
}

/// 一次完整重置的结果。对应管家 `reset_and_export_switch_ids`（:421-443）。
#[derive(Debug, Clone, Default)]
pub struct MachineResetOutcome {
    /// 5 维全键新 ID（telemetry.* / storage.*）
    pub ids: HashMap<String, String>,
    /// switch_flow 短键形式。对应管家 `ids_for_switch_flow`（:410-418）
    pub short: HashMap<String, String>,
    pub diagnostics: HashMap<String, String>,
    pub ok: bool,
    /// 系统级 GUID 是否成功（管家 :437 `guid_ok = "system_guid" not in diag`）
    pub guid_ok: bool,
}

/// 完整机器标识重置九步。对应管家 `MachineIDResetter.reset()`（:279-371）。
///
/// `cursor_root` 为 Cursor 应用数据根目录（Windows 下即 `%APPDATA%\Cursor`）。
pub fn reset_machine_ids(cursor_root: &Path) -> MachineResetOutcome {
    let mut out = MachineResetOutcome::default();

    // 1. 读旧指纹（:290）
    let old_ids = read_old_fingerprint_ids(cursor_root);

    // 2. 生成 5 维新 ID（:291）
    let new_ids = generate_ids();
    out.ids = new_ids.clone();

    let mut results: Vec<bool> = Vec::new();

    // 3. storage.json（:296-320）—— 含污染检测
    let storage_path = cursor_root.join("storage.json");
    match patch_storage_json_with_pollution_check(&storage_path, &new_ids) {
        Ok(msg) => {
            if let Some(m) = msg {
                out.diagnostics.insert("pollution".to_string(), m);
            }
            results.push(true);
        }
        Err(e) => {
            out.diagnostics
                .insert("storage_json".to_string(), e.clone());
            logger::log_warn(&format!(
                "[MachineReset] storage.json 写入失败（不阻断）: {}",
                e
            ));
            results.push(false);
        }
    }

    // 4. machineId 文件（:322-329）
    let mid_val = new_ids.get("telemetry.machineId").cloned().unwrap_or_default();
    match atomic_write(&cursor_root.join("machineId"), &mid_val) {
        Ok(()) => results.push(true),
        Err(e) => {
            out.diagnostics
                .insert("machine_id_file".to_string(), e.clone());
            results.push(false);
        }
    }

    // 5. wx_mid.json 覆盖文件（:331-342）
    let wx_doc = serde_json::json!({
        "machineId": new_ids.get("telemetry.machineId"),
        "macMachineId": new_ids.get("telemetry.macMachineId"),
        "devDeviceId": new_ids.get("telemetry.devDeviceId"),
    });
    match atomic_write(&cursor_root.join("wx_mid.json"), &wx_doc.to_string()) {
        Ok(()) => results.push(true),
        Err(e) => {
            out.diagnostics.insert("wx_mid_json".to_string(), e.clone());
            results.push(false);
        }
    }

    // 6. eh_map 累积映射（:344-350）
    match update_eh_fingerprint_map(cursor_root, &old_ids, &new_ids) {
        Ok(()) => results.push(true),
        Err(e) => {
            out.diagnostics.insert("eh_map".to_string(), e.clone());
            results.push(false);
        }
    }

    // 7. state.vscdb（:352-353）
    let db_path = cursor_root.join("User").join("globalStorage").join("state.vscdb");
    results.push(update_sqlite_db(&db_path, &new_ids));

    // 8. 系统级 MachineGuid（:355-356）—— 失败不阻断
    match reset_windows_system_guid() {
        Ok(()) => results.push(true),
        Err(e) => {
            out.diagnostics
                .insert("system_guid".to_string(), e.clone());
            logger::log_warn(&format!(
                "[MachineReset] 系统级 MachineGuid 未重置（不阻断换号）: {}",
                e
            ));
            results.push(false);
        }
    }

    // 9. 写后回读校验（:358-369）
    verify_written(&storage_path, &new_ids, &mut out.diagnostics);

    out.ok = results.iter().any(|r| *r);
    out.guid_ok = !out.diagnostics.contains_key("system_guid");
    out.short = ids_for_switch_flow(&out.ids);
    out
}

/// 写 storage.json，含污染检测。对应管家 :296-320。
///
/// 污染判定命中时：清空所有 `telemetry.` 与 `storage.` 前缀的键（管家 :309-311）；
/// 未命中时：只更新 5 维键（管家 :313-314）。
/// 返回 `Some(污染说明)` 或 `None`。
fn patch_storage_json_with_pollution_check(
    storage_path: &Path,
    new_ids: &HashMap<String, String>,
) -> Result<Option<String>, String> {
    let mut data: HashMap<String, String> = HashMap::new();
    if storage_path.exists() {
        let txt = fs::read_to_string(storage_path)
            .map_err(|e| format!("读取 storage.json 失败: {}", e))?;
        let parsed: HashMap<String, String> = serde_json::from_str(&txt).unwrap_or_default();
        data = parsed;
    }

    let (polluted, msg) = detect_pollution(&data);
    if polluted {
        // 管家 :309-311：命中污染 → 清空 telemetry/storage 命名空间
        let keys: Vec<String> = data.keys().cloned().collect();
        for k in keys {
            if k.starts_with("telemetry.") || k.starts_with("storage.") {
                let v = new_ids.get(&k).cloned().unwrap_or_default();
                data.insert(k, v);
            }
        }
    } else {
        // 管家 :313-314：未污染 → 只更新 5 维
        for (k, v) in new_ids {
            data.insert(k.clone(), v.clone());
        }
    }

    let serialized = serde_json::to_string_pretty(&data).map_err(|e| e.to_string())?;
    atomic_write(storage_path, &serialized)?;
    Ok(if polluted { Some(msg) } else { None })
}

/// 写后回读校验。对应管家 :358-369。
fn verify_written(
    storage_path: &Path,
    new_ids: &HashMap<String, String>,
    diagnostics: &mut HashMap<String, String>,
) {
    if !storage_path.exists() {
        return;
    }
    let Ok(txt) = fs::read_to_string(storage_path) else {
        return;
    };
    let Ok(verify): Result<HashMap<String, String>, _> = serde_json::from_str(&txt) else {
        return;
    };
    for (k, v) in new_ids {
        if v.is_empty() {
            continue;
        }
        if verify.get(k).map(|s| s.as_str()) != Some(v.as_str()) {
            let got = verify.get(k).cloned().unwrap_or_default();
            let wrote: String = v.chars().take(16).collect();
            let read: String = got.chars().take(16).collect();
            diagnostics.insert(
                format!("verify_{}", k),
                format!("回读不一致: 写 {}... 读 {}...", wrote, read),
            );
        }
    }
}

/// 转成 switch_flow 短键形式。对应管家 `ids_for_switch_flow`（:410-418）。
pub fn ids_for_switch_flow(ids: &HashMap<String, String>) -> HashMap<String, String> {
    let mut m = HashMap::new();
    m.insert(
        "machineId".to_string(),
        ids.get("telemetry.machineId").cloned().unwrap_or_default(),
    );
    m.insert(
        "macMachineId".to_string(),
        ids.get("telemetry.macMachineId")
            .cloned()
            .unwrap_or_default(),
    );
    m.insert(
        "devDeviceId".to_string(),
        ids.get("telemetry.devDeviceId")
            .cloned()
            .unwrap_or_default(),
    );
    m.insert(
        "sqmId".to_string(),
        ids.get("telemetry.sqmId").cloned().unwrap_or_default(),
    );
    m
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 管家 :126-134：5 维齐全，且格式符合约定。
    #[test]
    fn generate_ids_produces_five_dimensions_with_expected_shape() {
        let ids = generate_ids();
        assert_eq!(ids.len(), 5);
        for k in FINGERPRINT_KEYS {
            assert!(ids.contains_key(k), "缺少 {}", k);
            assert!(!ids[k].is_empty());
        }
        // machineId = sha256 → 64 位小写 hex
        let mid = &ids["telemetry.machineId"];
        assert_eq!(mid.len(), 64);
        assert!(mid.chars().all(|c| c.is_ascii_digit() || ('a'..='f').contains(&c)));
        // macMachineId = sha512 → 128 位小写 hex
        assert_eq!(ids["telemetry.macMachineId"].len(), 128);
        // sqmId = {大写 UUID}
        let sqm = &ids["telemetry.sqmId"];
        assert!(sqm.starts_with('{') && sqm.ends_with('}'));
        // devDeviceId / serviceMachineId = uuid4
        assert_eq!(ids["telemetry.devDeviceId"].len(), 36);
        assert_eq!(ids["storage.serviceMachineId"].len(), 36);
    }

    /// 管家 :137-151：污染检测三种分支。
    #[test]
    fn detect_pollution_covers_missing_prefixed_and_non_hex() {
        let mut empty = HashMap::new();
        let (p, _) = detect_pollution(&empty);
        assert!(p, "字段缺失应判为污染");

        let mut clean = HashMap::new();
        clean.insert("telemetry.machineId".to_string(), "a".repeat(64));
        let (p, _) = detect_pollution(&clean);
        assert!(!p, "64 位小写 hex 不应判为污染");

        let mut polluted = HashMap::new();
        polluted.insert(
            "telemetry.machineId".to_string(),
            format!("{}{}", POLLUTION_PREFIX_HEX, "b".repeat(40)),
        );
        let (p, msg) = detect_pollution(&polluted);
        assert!(p);
        assert!(msg.contains("auth0|user_"));

        let mut short_hex = HashMap::new();
        short_hex.insert("telemetry.machineId".to_string(), "abc123".to_string());
        let (p, msg) = detect_pollution(&short_hex);
        assert!(p);
        assert!(msg.contains("不是 64 位小写 hex"));
    }

    /// 管家 :241-242：超过上限保留最新 N 条。
    #[test]
    fn trim_eh_map_keeps_newest_up_to_max() {
        let entries: Vec<serde_json::Value> = (0..250)
            .map(|i| serde_json::json!({ "old": format!("o{}", i), "new": format!("n{}", i) }))
            .collect();
        let trimmed = trim_eh_map(entries, EH_MAP_MAX);
        assert_eq!(trimmed.len(), 200);
        // 保留的是最新 200 条：首条应为 o50，末条应为 o249
        assert_eq!(trimmed[0]["old"], serde_json::json!("o50"));
        assert_eq!(trimmed[199]["old"], serde_json::json!("o249"));
    }

    #[test]
    fn trim_eh_map_no_trim_when_under_max() {
        let entries: Vec<serde_json::Value> = (0..5)
            .map(|i| serde_json::json!({ "old": format!("o{}", i), "new": format!("n{}", i) }))
            .collect();
        assert_eq!(trim_eh_map(entries, EH_MAP_MAX).len(), 5);
    }

    /// 管家 :410-418：短键转换。
    #[test]
    fn ids_for_switch_flow_maps_short_keys() {
        let ids = generate_ids();
        let short = ids_for_switch_flow(&ids);
        assert_eq!(short.len(), 4);
        assert_eq!(short["machineId"], ids["telemetry.machineId"]);
        assert_eq!(short["macMachineId"], ids["telemetry.macMachineId"]);
        assert_eq!(short["devDeviceId"], ids["telemetry.devDeviceId"]);
        assert_eq!(short["sqmId"], ids["telemetry.sqmId"]);
    }
}
