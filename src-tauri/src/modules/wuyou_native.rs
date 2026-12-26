//! 无忧小助手原生适配器：安装/样本 ASAR 指纹与能力判定（fail-closed）。

use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

use serde::Serialize;
use sha2::{Digest, Sha256};

const REFERENCE_ASAR_REL: &[&str] = &[
    "external",
    "xubei_and_renewal",
    "03_nirvana_无忧",
    "resources",
    "app.asar",
];

const INSTALL_ASAR_CANDIDATES: &[&str] = &[
    r"C:\Program Files\nirvana\resources\app.asar",
    r"C:\Program Files (x86)\nirvana\resources\app.asar",
];

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WuyouNativeStatus {
    pub material_ready: bool,
    pub installed: bool,
    pub fingerprint_verified: bool,
    pub traditional_switch_ready: bool,
    pub cloud_pull_available: bool,
    pub seamless_available: bool,
    pub backend_ready: bool,
    pub reference_asar_sha256: Option<String>,
    pub install_asar_sha256: Option<String>,
    pub install_asar_path: Option<String>,
    pub reference_asar_path: Option<String>,
    pub account_source_tag: String,
    pub note: String,
}

pub fn collect_status() -> WuyouNativeStatus {
    let reference_path = reference_asar_path();
    let install_path = detect_install_asar_path();

    let reference_sha = reference_path
        .as_ref()
        .and_then(|p| sha256_file_hex(p).ok());
    let install_sha = install_path
        .as_ref()
        .and_then(|p| sha256_file_hex(p).ok());

    let material_ready = reference_sha.is_some() || install_sha.is_some();
    let installed = install_sha.is_some();
    let fingerprint_verified = match (&reference_sha, &install_sha) {
        (Some(a), Some(b)) => a.eq_ignore_ascii_case(b),
        // 仅有安装包、无工作区样本时，以安装包为准，允许传统切号。
        (None, Some(_)) => true,
        _ => false,
    };
    let traditional_switch_ready = material_ready && fingerprint_verified;
    let cloud_pull_available = false;
    let seamless_available = false;
    let backend_ready = traditional_switch_ready;

    let note = if !material_ready {
        "未找到无忧样本或安装 ASAR".to_string()
    } else if !installed {
        "工作区样本就绪，但本机未检测到无忧安装包".to_string()
    } else if !fingerprint_verified {
        format!(
            "ASAR 指纹不一致（fail-closed）。样本={} 安装={}",
            reference_sha
                .as_deref()
                .map(short_sha)
                .unwrap_or_else(|| "无".to_string()),
            install_sha
                .as_deref()
                .map(short_sha)
                .unwrap_or_else(|| "无".to_string())
        )
    } else {
        format!(
            "无忧原生就绪；传统切号可用；云端拉号未开放；无感不纳入交付。ASAR={}",
            install_sha
                .as_ref()
                .or(reference_sha.as_ref())
                .map(|s| short_sha(s))
                .unwrap_or_else(|| "无".to_string())
        )
    };

    WuyouNativeStatus {
        material_ready,
        installed,
        fingerprint_verified,
        traditional_switch_ready,
        cloud_pull_available,
        seamless_available,
        backend_ready,
        reference_asar_sha256: reference_sha,
        install_asar_sha256: install_sha,
        install_asar_path: install_path.map(|p| p.display().to_string()),
        reference_asar_path: reference_path.map(|p| p.display().to_string()),
        account_source_tag: "wuyou".to_string(),
        note,
    }
}

pub fn require_traditional_switch_ready() -> Result<WuyouNativeStatus, String> {
    let status = collect_status();
    if status.traditional_switch_ready && status.backend_ready {
        Ok(status)
    } else {
        Err(format!("无忧传统切号未就绪：{}", status.note))
    }
}

fn reference_asar_path() -> Option<PathBuf> {
    let mut p = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    p.push("..");
    for part in REFERENCE_ASAR_REL {
        p.push(part);
    }
    if p.is_file() {
        Some(p)
    } else {
        None
    }
}

fn detect_install_asar_path() -> Option<PathBuf> {
    for c in INSTALL_ASAR_CANDIDATES {
        let p = PathBuf::from(c);
        if p.is_file() {
            return Some(p);
        }
    }
    // 快捷方式常见目标旁路：%LOCALAPPDATA%\Programs\nirvana
    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        let p = PathBuf::from(local)
            .join("Programs")
            .join("nirvana")
            .join("resources")
            .join("app.asar");
        if p.is_file() {
            return Some(p);
        }
    }
    None
}

fn sha256_file_hex(path: &Path) -> Result<String, String> {
    let mut file = fs::File::open(path).map_err(|e| format!("打开 {} 失败: {e}", path.display()))?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 1024 * 64];
    loop {
        let n = file
            .read(&mut buf)
            .map_err(|e| format!("读取 {} 失败: {e}", path.display()))?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(format!("{:X}", hasher.finalize()))
}

fn short_sha(sha: &str) -> String {
    if sha.len() <= 12 {
        sha.to_string()
    } else {
        format!("{}…{}", &sha[..8], &sha[sha.len() - 6..])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uses_a_distinct_account_source_tag() {
        let status = collect_status();
        assert_eq!(status.account_source_tag, "wuyou");
        assert!(!status.cloud_pull_available);
        assert!(!status.seamless_available);
    }

    #[test]
    fn live_machine_fingerprint_and_gate() {
        let status = collect_status();
        eprintln!(
            "[wuyou live] installed={} fingerprint={} traditional={} backend={} note={}",
            status.installed,
            status.fingerprint_verified,
            status.traditional_switch_ready,
            status.backend_ready,
            status.note
        );
        assert!(
            status.material_ready,
            "expected reference or install ASAR on this machine"
        );
        assert!(status.installed, "expected C:\\Program Files\\nirvana install");
        assert!(
            status.fingerprint_verified,
            "sample/install ASAR must match after provenance sync: {}",
            status.note
        );
        assert!(status.traditional_switch_ready);
        assert!(status.backend_ready);
        assert!(require_traditional_switch_ready().is_ok());
    }

    /// 解密本机 Cockpit 账号池，确认至少有一个可走无忧切号门闸的账号。
    #[test]
    fn live_decrypt_finds_switch_ready_account() {
        require_traditional_switch_ready().expect("wuyou gate");
        let page = crate::modules::cursor_account::list_accounts_page_for_ui(0, 30);
        assert!(page.total > 0, "Cockpit cursor pool empty");
        let mut ready = None;
        // UI 列表去令牌，必须再 load_account 解密。
        for summary in page.accounts.iter().take(30) {
            let Some(full) = crate::modules::cursor_account::load_account(&summary.id) else {
                continue;
            };
            if crate::modules::cursor_account::is_cursor_switch_ready_account(&full) {
                ready = Some(full);
                break;
            }
        }
        if ready.is_none() {
            // 前 30 可能都异常；扩大扫描索引前 200。
            let page2 = crate::modules::cursor_account::list_accounts_page_for_ui(0, 200);
            for summary in page2.accounts {
                let Some(full) = crate::modules::cursor_account::load_account(&summary.id) else {
                    continue;
                };
                if crate::modules::cursor_account::is_cursor_switch_ready_account(&full) {
                    ready = Some(full);
                    break;
                }
            }
        }
        let account = ready.expect("no switch-ready decrypted account in first 200");
        eprintln!(
            "[wuyou live] ready account id={} email={} token_len={}",
            account.id,
            account.email,
            account.access_token.len()
        );
        assert!(!account.id.trim().is_empty());
        assert!(!account.access_token.trim().is_empty());
        std::fs::write(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("..")
                .join("docs")
                .join("qa")
                .join("_wuyou_live_ready_account.json"),
            serde_json::json!({
                "id": account.id,
                "email": account.email,
                "access_token_len": account.access_token.len(),
            })
            .to_string(),
        )
        .expect("write ready account evidence");
    }
}
