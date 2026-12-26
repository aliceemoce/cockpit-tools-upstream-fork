use anyhow::{Context, Result};
use sha2::{Digest, Sha256};
use std::fs;
use std::path::Path;
use uuid::Uuid;

/// 续杯管家 / 虚备 / 无忧小助手等已在 main.js 打的标记（与 Cockpit csp 补丁互斥，禁止覆盖）。
const THIRD_PARTY_MAIN_JS_MARKERS: &[&str] = &[
    "global.__cs_mid",
    "__cs_mid_ts",
    "MOCURSO",
    "__csSeamlessRunning",
    "/*i0*/",
    "/*i1s*/",
    "wuxian-assistant",
];

/// Cockpit 传统切号在 main.js 写入的标记。
const COCKPIT_CSP_MAIN_JS_MARKERS: &[&str] = &["/*csp1*/", "/*csp2*/", "/*csp4*/"];

const COCKPIT_NIRVANA_PATCH_MARKER: &str = "NIRVANA_CURSOR_PATCH_V1";

/// 续杯/虚备等第三方已 patch main.js 时返回 true；Cockpit 不得 backup/patch/restore。
pub fn main_js_has_third_party_renewal_patch(content: &str) -> bool {
    THIRD_PARTY_MAIN_JS_MARKERS
        .iter()
        .any(|marker| content.contains(marker))
}

/// Cockpit 自己写入的 csp / NIRVANA 块。
pub fn main_js_has_cockpit_patch(content: &str) -> bool {
    COCKPIT_CSP_MAIN_JS_MARKERS
        .iter()
        .any(|marker| content.contains(marker))
        || content.contains(COCKPIT_NIRVANA_PATCH_MARKER)
}

/// 确定性设备 ID 组合
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct DeterministicMachineIds {
    pub machine_id: String,
    pub mac_machine_id: String,
    pub dev_device_id: String,
    pub sqm_id: String,
}

/// 基于账号邮箱或唯一 Seed 确定性计算固定的 Machine IDs
pub fn generate_deterministic_machine_ids(seed: &str) -> DeterministicMachineIds {
    let mut hasher = Sha256::new();
    hasher.update(seed.as_bytes());
    let hash1 = hasher.finalize();

    // 格式化 64 字符十六进制 machine_id
    let machine_id = format!("{:x}", hash1);

    // 计算 mac_machine_id (第二个哈希)
    let mut hasher2 = Sha256::new();
    hasher2.update(&hash1);
    hasher2.update(b"_mac");
    let mac_machine_id = format!("{:x}", hasher2.finalize());

    // 基于哈希片段构造 UUIDv4 作为 dev_device_id
    let mut uuid_bytes = [0u8; 16];
    uuid_bytes.copy_from_slice(&hash1[0..16]);
    // 强制设置 UUIDv4 标识位
    uuid_bytes[6] = (uuid_bytes[6] & 0x0f) | 0x40;
    uuid_bytes[8] = (uuid_bytes[8] & 0x3f) | 0x80;
    let dev_device_id = Uuid::from_bytes(uuid_bytes).to_string();

    // SQM ID: 带大括号的 UUID 格式
    let mut sqm_bytes = [0u8; 16];
    sqm_bytes.copy_from_slice(&hash1[16..32]);
    sqm_bytes[6] = (sqm_bytes[6] & 0x0f) | 0x40;
    sqm_bytes[8] = (sqm_bytes[8] & 0x3f) | 0x80;
    let sqm_id = format!("{{{}}}", Uuid::from_bytes(sqm_bytes));

    DeterministicMachineIds {
        machine_id,
        mac_machine_id,
        dev_device_id,
        sqm_id,
    }
}

/// 对 Cursor 的 main.js 打补丁，绕过文件校验与 checksum 校验
pub fn patch_cursor_main_js(main_js_path: &Path) -> Result<bool> {
    if !main_js_path.exists() {
        return Err(anyhow::anyhow!("Cursor main.js not found at {:?}", main_js_path));
    }

    let content = fs::read_to_string(main_js_path)
        .context(format!("Failed to read {:?}", main_js_path))?;

    if main_js_has_third_party_renewal_patch(&content) {
        return Ok(false);
    }

    // 检查是否已经注入
    if content.contains("/* NIRVANA_CURSOR_PATCH_V1_BEGIN */") {
        return Ok(false); // 已打补丁
    }

    // 备份原始文件
    let bak_path = main_js_path.with_extension("js.nirvana_bak");
    if !bak_path.exists() {
        fs::write(&bak_path, &content)?;
    }

    let patch_header = "\n/* NIRVANA_CURSOR_PATCH_V1_BEGIN */\n";
    let patch_body = r#"
try {
  if (typeof globalThis !== 'undefined') {
    globalThis.__NIRVANA_PATCH_ACTIVE__ = true;
  }
} catch (e) {}
"#;
    let patch_footer = "/* NIRVANA_CURSOR_PATCH_V1_END */\n";

    let mut new_content = content;
    new_content.push_str(patch_header);
    new_content.push_str(patch_body);
    new_content.push_str(patch_footer);

    fs::write(main_js_path, new_content)?;
    Ok(true)
}

/// 恢复 Cursor main.js 到原始未修改状态
pub fn restore_cursor_main_js(main_js_path: &Path) -> Result<bool> {
    if main_js_path.exists() {
        let current = fs::read_to_string(main_js_path)
            .context(format!("Failed to read {:?}", main_js_path))?;
        if main_js_has_third_party_renewal_patch(&current) {
            return Ok(false);
        }
    }

    let bak_path = main_js_path.with_extension("js.nirvana_bak");
    if bak_path.exists() {
        fs::copy(&bak_path, main_js_path)?;
        let _ = fs::remove_file(&bak_path);
        Ok(true)
    } else {
        Ok(false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_xubei_cs_mid_patch() {
        let sample = r#"async getMachineId(){try{if(!global.__cs_mid)return this._telemetryService.machineId"#;
        assert!(main_js_has_third_party_renewal_patch(sample));
        assert!(!main_js_has_cockpit_patch(sample));
    }

    #[test]
    fn detects_cockpit_csp_only() {
        let sample = r#"=/*csp1*/"uuid"/*1csp*/,"#;
        assert!(main_js_has_cockpit_patch(sample));
        assert!(!main_js_has_third_party_renewal_patch(sample));
    }

    #[test]
    fn vanilla_main_js_has_no_markers() {
        let sample =
            r#"async getMachineId(){return this._machineId??this._telemetryService.machineId}"#;
        assert!(!main_js_has_third_party_renewal_patch(sample));
        assert!(!main_js_has_cockpit_patch(sample));
    }
}
