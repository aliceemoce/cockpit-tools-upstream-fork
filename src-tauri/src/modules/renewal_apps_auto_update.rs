//! 三续费程序自动更新：后台 spawn Python 同步脚本，供 Cockpit 启动与续费控制台调用。

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Condvar, Mutex};
use std::thread;
use std::time::Duration;

#[cfg(windows)]
use std::os::windows::process::CommandExt;

/// 禁止弹出可见控制台（续费台进页同步时用户会看到 PowerShell 黑窗）。
#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

use serde::Serialize;
use serde_json::Value;

use crate::modules::logger;

static RENEWAL_SYNC_RUNNING: AtomicBool = AtomicBool::new(false);
/// 同步完成时 notify_all，替代 busy-wait 轮询。
static RENEWAL_SYNC_DONE: (Mutex<bool>, Condvar) = (Mutex::new(false), Condvar::new());

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RenewalAppsSyncResult {
    pub ok: bool,
    pub report_path: String,
    pub report: Option<Value>,
    pub error: Option<String>,
}

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

fn scripts_dir() -> PathBuf {
    repo_root().join("scripts")
}

fn external_report_path() -> PathBuf {
    scripts_dir().join("_external_renewal_sync_report.json")
}

fn resolve_python() -> String {
    if let Ok(py) = std::env::var("COCKPIT_PYTHON") {
        if !py.trim().is_empty() {
            return py;
        }
    }
    "python".to_string()
}

fn run_powershell_sync(launch_xubei: bool) -> Result<(), String> {
    let root = repo_root();
    let ps1 = scripts_dir().join("sync_external_renewal_apps.ps1");
    if !ps1.is_file() {
        return Err(format!("缺少同步脚本: {}", ps1.display()));
    }
    let mut cmd = Command::new("powershell");
    cmd.arg("-NoProfile")
        .arg("-WindowStyle")
        .arg("Hidden")
        .arg("-ExecutionPolicy")
        .arg("Bypass")
        .arg("-File")
        .arg(&ps1)
        .current_dir(&root);
    #[cfg(windows)]
    {
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    if launch_xubei {
        cmd.arg("-Launch");
    }
    let output = cmd
        .output()
        .map_err(|e| format!("启动续费程序同步失败: {}", e))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let stdout = String::from_utf8_lossy(&output.stdout);
        return Err(format!(
            "续费程序同步退出码 {}: {}{}",
            output.status,
            stderr,
            stdout
        ));
    }
    Ok(())
}

pub fn read_external_sync_report() -> RenewalAppsSyncResult {
    let report_path = external_report_path();
    if !report_path.is_file() {
        return RenewalAppsSyncResult {
            ok: false,
            report_path: report_path.display().to_string(),
            report: None,
            error: Some("尚未生成同步报告".into()),
        };
    }
    match fs::read(&report_path) {
        Ok(bytes) => {
            let raw = if bytes.starts_with(&[0xEF, 0xBB, 0xBF]) {
                String::from_utf8_lossy(&bytes[3..]).into_owned()
            } else {
                String::from_utf8_lossy(&bytes).into_owned()
            };
            match serde_json::from_str::<Value>(&raw) {
            Ok(report) => {
                let ok = report
                    .get("xubei")
                    .and_then(|x| x.get("ok"))
                    .and_then(|x| x.as_bool())
                    .unwrap_or(false)
                    || report
                        .get("assistant")
                        .and_then(|x| x.get("ok"))
                        .and_then(|x| x.as_bool())
                        .unwrap_or(false)
                    || report
                        .get("nirvana")
                        .and_then(|x| x.get("ok"))
                        .and_then(|x| x.as_bool())
                        .unwrap_or(false);
                RenewalAppsSyncResult {
                    ok,
                    report_path: report_path.display().to_string(),
                    report: Some(report),
                    error: None,
                }
            }
            Err(err) => RenewalAppsSyncResult {
                ok: false,
                report_path: report_path.display().to_string(),
                report: None,
                error: Some(format!("解析同步报告失败: {}", err)),
            },
            }
        }
        Err(err) => RenewalAppsSyncResult {
            ok: false,
            report_path: report_path.display().to_string(),
            report: None,
            error: Some(format!("读取同步报告失败: {}", err)),
        },
    }
}

/// 用 Condvar 等待同步完成，替代 busy-wait 轮询（最长等 timeout_secs 秒）。
fn wait_for_sync_done(timeout_secs: u64) -> bool {
    let lock = &RENEWAL_SYNC_DONE.0;
    let cvar = &RENEWAL_SYNC_DONE.1;
    let mut done = lock.lock().unwrap();
    let deadline = std::time::Instant::now() + Duration::from_secs(timeout_secs);
    while !*done && RENEWAL_SYNC_RUNNING.load(Ordering::SeqCst) {
        let remaining = deadline.saturating_duration_since(std::time::Instant::now());
        if remaining.is_zero() {
            return false; // 超时
        }
        let (guard, _timeout) = cvar.wait_timeout(done, remaining).unwrap();
        done = guard;
    }
    // 重置 done 标志供下一轮使用
    *done = false;
    true
}

fn signal_sync_done() {
    let lock = &RENEWAL_SYNC_DONE.0;
    let cvar = &RENEWAL_SYNC_DONE.1;
    if let Ok(mut done) = lock.lock() {
        *done = true;
    }
    cvar.notify_all();
}

pub fn sync_renewal_apps_now(launch_xubei: bool) -> RenewalAppsSyncResult {
    // 启动时后台同步可能仍在跑：用 Condvar 等待结束，不占 CPU。
    if RENEWAL_SYNC_RUNNING.load(Ordering::SeqCst) {
        if !wait_for_sync_done(240) {
            return RenewalAppsSyncResult {
                ok: false,
                report_path: external_report_path().display().to_string(),
                report: read_external_sync_report().report,
                error: Some("续费程序同步超时".into()),
            };
        }
        return read_external_sync_report();
    }
    if RENEWAL_SYNC_RUNNING
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .is_err()
    {
        // 另一个线程抢先启动同步，等待它完成
        if !wait_for_sync_done(240) {
            return RenewalAppsSyncResult {
                ok: false,
                report_path: external_report_path().display().to_string(),
                report: read_external_sync_report().report,
                error: Some("续费程序同步超时".into()),
            };
        }
        return read_external_sync_report();
    }
    let result = match run_powershell_sync(launch_xubei) {
        Ok(()) => read_external_sync_report(),
        Err(err) => {
            logger::log_warn(&format!("[RenewalSync] {}", err));
            RenewalAppsSyncResult {
                ok: false,
                report_path: external_report_path().display().to_string(),
                report: None,
                error: Some(err),
            }
        }
    };
    RENEWAL_SYNC_RUNNING.store(false, Ordering::SeqCst);
    signal_sync_done();
    result
}

pub fn spawn_renewal_apps_auto_update_background() {
    if RENEWAL_SYNC_RUNNING
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .is_err()
    {
        return;
    }
    thread::spawn(|| {
        thread::sleep(Duration::from_secs(2));
        let _ = run_powershell_sync(false);
        RENEWAL_SYNC_RUNNING.store(false, Ordering::SeqCst);
        signal_sync_done();
    });
}

pub fn read_xubei_local_version() -> Option<String> {
    let local_appdata = std::env::var("LOCALAPPDATA").ok()?;
    let install = PathBuf::from(local_appdata).join("Programs").join("CursorXuBei");
    let version_file = install.join("version.json");
    if version_file.is_file() {
        if let Ok(raw) = fs::read_to_string(&version_file) {
            if let Ok(v) = serde_json::from_str::<Value>(&raw) {
                if let Some(ver) = v.get("version").and_then(|x| x.as_str()) {
                    if !ver.trim().is_empty() {
                        return Some(ver.trim().to_string());
                    }
                }
            }
        }
    }
    let app_dir = install.join("app");
    if !app_dir.is_dir() {
        return None;
    }
    let mut best: Option<(String, (u32, u32, u32))> = None;
    if let Ok(entries) = fs::read_dir(&app_dir) {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
                if let Some(caps) = regex::Regex::new(r"v(\d+)\.(\d+)\.(\d+)")
                    .ok()
                    .and_then(|re| re.captures(&name))
            {
                let tuple = (
                    caps.get(1)?.as_str().parse().ok()?,
                    caps.get(2)?.as_str().parse().ok()?,
                    caps.get(3)?.as_str().parse().ok()?,
                );
                if name.ends_with(".exe") {
                    if best.as_ref().map(|(_, t)| tuple > *t).unwrap_or(true) {
                        best = Some((format!("{}.{}.{}", tuple.0, tuple.1, tuple.2), tuple));
                    }
                }
            }
        }
    }
    best.map(|(v, _)| v)
}
