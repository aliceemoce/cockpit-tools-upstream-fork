//! 续杯管家换号审计与全局并发锁。
//!
//! 行为依据：`seamless_callbacks.py:50-53,60-73,117-126,142-153,191-214`；
//! 审计路径依据：`constants.py:63,86-87`。

use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, TryLockError};
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{json, Value};

pub const DEFAULT_SWITCH_REASON: &str = "api/auto-switch";
pub const SWITCH_IN_PROGRESS_MESSAGE: &str = "换号进行中，请稍后";
pub const PULL_IN_PROGRESS_MESSAGE: &str = "云端拉号进行中，请稍后";

const AUDIT_FILE_NAME: &str = "auto_switch_audit.jsonl";
const PULL_AUDIT_FILE_NAME: &str = "xubei_pull_audit.jsonl";

static SWITCH_LOCK: Mutex<()> = Mutex::new(());
static PULL_LOCK: Mutex<()> = Mutex::new(());
static AUDIT_LOCK: Mutex<()> = Mutex::new(());

pub struct XubeiSwitchGuard {
    // RAII 对应管家 seamless_callbacks.py:212-214 的 finally 解锁。
    _guard: MutexGuard<'static, ()>,
}

/// 云端 `/api/v1/switch` 的进程级单飞锁。
///
/// 手动按钮、IPC 和定时器最终都会经过同一个客户端函数；锁放在模块级，
/// 可以防止它们在同一进程内并发消耗服务端额度。
pub struct XubeiPullGuard {
    _guard: MutexGuard<'static, ()>,
}

pub fn try_acquire_switch() -> Option<XubeiSwitchGuard> {
    match SWITCH_LOCK.try_lock() {
        Ok(guard) => Some(XubeiSwitchGuard { _guard: guard }),
        Err(TryLockError::WouldBlock) => None,
        Err(TryLockError::Poisoned(poisoned)) => Some(XubeiSwitchGuard {
            _guard: poisoned.into_inner(),
        }),
    }
}

pub fn try_acquire_pull() -> Option<XubeiPullGuard> {
    match PULL_LOCK.try_lock() {
        Ok(guard) => Some(XubeiPullGuard { _guard: guard }),
        Err(TryLockError::WouldBlock) => None,
        Err(TryLockError::Poisoned(poisoned)) => Some(XubeiPullGuard {
            _guard: poisoned.into_inner(),
        }),
    }
}

pub fn switch_in_progress_record(reason: &str) -> Value {
    json!({
        "success": false,
        "result": "fail",
        "message": SWITCH_IN_PROGRESS_MESSAGE,
        "skipped_in_progress": true,
        "reason": reason,
    })
}

pub fn switch_failure_record(message: &str, reason: &str) -> Value {
    json!({
        "success": false,
        "result": "fail",
        "message": truncate_chars(message, 500),
        "reason": reason,
    })
}

pub fn switch_success_record(email: &str, reason: &str) -> Value {
    json!({
        "success": true,
        "result": "ok",
        "email": email,
        "message": format!("已切换至 {email}"),
        "reason": reason,
        "source": "rebuild_seamless_callback",
    })
}

pub fn write_switch_in_progress(reason: &str) {
    append_auto_switch_audit(&switch_in_progress_record(reason));
}

pub fn write_switch_failure(message: &str, reason: &str) {
    write_switch_failure_with_pull_request(message, reason, None);
}

pub fn write_switch_success(email: &str, reason: &str) {
    write_switch_success_with_pull_request(email, reason, None);
}

pub fn write_switch_failure_with_pull_request(
    message: &str,
    reason: &str,
    pull_request_id: Option<&str>,
) {
    let mut record = switch_failure_record(message, reason);
    add_pull_request_id(&mut record, pull_request_id);
    append_auto_switch_audit(&record);
}

pub fn write_switch_success_with_pull_request(
    email: &str,
    reason: &str,
    pull_request_id: Option<&str>,
) {
    let mut record = switch_success_record(email, reason);
    add_pull_request_id(&mut record, pull_request_id);
    append_auto_switch_audit(&record);
}

fn add_pull_request_id(record: &mut Value, pull_request_id: Option<&str>) {
    if let Some(request_id) = pull_request_id.filter(|value| !value.trim().is_empty()) {
        if let Some(object) = record.as_object_mut() {
            object.insert("pull_request_id".to_string(), json!(request_id));
        }
    }
}

pub fn append_auto_switch_audit(row: &Value) {
    let Some(path) = audit_path() else {
        return;
    };
    append_auto_switch_audit_at(&path, row);
}

/// 拉号审计单独落在续杯管家认证目录，便于与服务端每日额度记录逐条比对。
pub fn append_pull_audit(row: &Value) {
    let Some(path) = dirs::home_dir().map(|home| {
        home.join(".cursor-switch-assistant")
            .join(PULL_AUDIT_FILE_NAME)
    }) else {
        return;
    };
    append_auto_switch_audit_at(&path, row);
}

fn audit_path() -> Option<PathBuf> {
    dirs::home_dir().map(|home| home.join(".wuxian-assistant").join(AUDIT_FILE_NAME))
}

fn append_auto_switch_audit_at(path: &Path, row: &Value) {
    let _guard = AUDIT_LOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let _ = try_append_auto_switch_audit(path, row, unix_timestamp());
}

fn try_append_auto_switch_audit(path: &Path, row: &Value, timestamp: f64) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let record = record_with_default_timestamp(row, timestamp);
    let encoded = serde_json::to_string(&record)
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
    let mut file = OpenOptions::new().create(true).append(true).open(path)?;
    writeln!(file, "{encoded}")
}

fn record_with_default_timestamp(row: &Value, timestamp: f64) -> Value {
    let mut record = row.as_object().cloned().unwrap_or_default();
    record.entry("ts".to_string()).or_insert(json!(timestamp));
    Value::Object(record)
}

fn truncate_chars(value: &str, max_chars: usize) -> String {
    value.chars().take(max_chars).collect()
}

fn unix_timestamp() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs_f64()
}

#[cfg(test)]
mod tests {
    use super::*;
    use uuid::Uuid;

    fn temp_path(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!("cockpit-xubei-{name}-{}", Uuid::new_v4()))
    }

    #[test]
    fn xubei_switch_lock_is_non_blocking_and_released_by_drop() {
        let first = try_acquire_switch().expect("首次取锁应成功");
        assert!(try_acquire_switch().is_none(), "同线程二次取锁应立即失败");
        drop(first);
        assert!(try_acquire_switch().is_some(), "释放后应能再次取锁");
    }

    #[test]
    fn xubei_audit_appends_one_json_record() {
        let dir = temp_path("audit");
        let path = dir.join(AUDIT_FILE_NAME);
        let record = switch_success_record("test@example.com", DEFAULT_SWITCH_REASON);

        append_auto_switch_audit_at(&path, &record);

        let content = fs::read_to_string(&path).expect("应写入审计文件");
        let lines: Vec<_> = content.lines().collect();
        assert_eq!(lines.len(), 1);
        let saved: Value = serde_json::from_str(lines[0]).expect("审计行应为有效 JSON");
        assert_eq!(saved["success"], true);
        assert_eq!(saved["result"], "ok");
        assert_eq!(saved["email"], "test@example.com");
        assert_eq!(saved["message"], "已切换至 test@example.com");
        assert_eq!(saved["reason"], DEFAULT_SWITCH_REASON);
        assert_eq!(saved["source"], "rebuild_seamless_callback");
        assert!(saved["ts"].is_number());

        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn xubei_audit_write_failure_does_not_panic() {
        let path = temp_path("audit-failure");
        fs::create_dir_all(&path).expect("应创建同名目录模拟打开文件失败");
        let record = switch_failure_record("写入失败测试", DEFAULT_SWITCH_REASON);

        let result = std::panic::catch_unwind(|| append_auto_switch_audit_at(&path, &record));

        assert!(result.is_ok());
        let _ = fs::remove_dir_all(path);
    }

    #[test]
    fn xubei_audit_keeps_existing_timestamp() {
        let row = json!({"success": false, "ts": 123.5});
        let record = record_with_default_timestamp(&row, 999.0);
        assert_eq!(record["ts"], 123.5);
    }
}
