//! 对话备份 / 导入 + 网络设置管理 —— 整块移植自「续杯管家」原版 `other_features.py`（571 行）。
//!
//! 权威源：`external/xubei_and_renewal/01_CursorXuBei_无感/decompiled/restored_source/xubei_restored/other_features.py`
//! 常量取自同包 `constants.py`。每个函数的注释标注对应管家源文件行号，禁止自造行为。
//!
//! 该模块在管家中**已接线**：`__init__.py:22/:179` 声明，GUI「其他功能」按钮调用
//! `gui.py:846-863`（`backup_all_chats` / `list_chat_backups` / `reset_session_network`）。

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use rusqlite::backup::{Backup, StepResult};
use rusqlite::{Connection, OpenFlags};
use serde_json::{json, Map, Value};

use crate::modules::logger;

/// 全量备份默认上限 512 MiB（管家 constants.py:148）
pub const DEFAULT_MAX_BACKUP_BYTES: u64 = 512 * 1024 * 1024;

/// 网络/代理相关配置项（管家 constants.py:176-182）
pub const NETWORK_KEYS: [&str; 5] = [
    "http.proxy",
    "http.proxySupport",
    "http.proxyStrictSSL",
    "http.noProxy",
    "http.proxyAuthorization",
];

// ───────── 路径（管家 constants.py:90/:93/:166/:169） ─────────

fn wuxian_dir() -> Result<PathBuf, String> {
    let home = dirs::home_dir().ok_or_else(|| "无法解析用户主目录".to_string())?;
    Ok(home.join(".wuxian-assistant"))
}

/// 对话备份目录 `~/.wuxian-assistant/chat_backups`（管家 other_features.py:82-92）
pub fn chat_backup_dir() -> Result<PathBuf, String> {
    let d = wuxian_dir()?.join("chat_backups");
    fs::create_dir_all(&d).map_err(|e| format!("创建备份目录失败: {}", e))?;
    Ok(d)
}

/// 网络设置备份文件（管家 :95-103）
fn network_backup_path() -> Result<PathBuf, String> {
    let p = wuxian_dir()?.join("network_settings_backup.json");
    if let Some(parent) = p.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("创建目录失败: {}", e))?;
    }
    Ok(p)
}

fn cursor_root() -> Result<PathBuf, String> {
    let appdata = std::env::var("APPDATA").map_err(|_| "APPDATA 环境变量未设置".to_string())?;
    Ok(PathBuf::from(appdata).join("Cursor"))
}

/// `%APPDATA%\Cursor\User\settings.json`（管家 :73-79）
fn cursor_settings_path() -> Result<PathBuf, String> {
    Ok(cursor_root()?.join("User").join("settings.json"))
}

/// 对话数据库 `User\globalStorage\state.vscdb`（管家 :62-70）
fn cursor_vscdb_path() -> Result<PathBuf, String> {
    Ok(cursor_root()?
        .join("User")
        .join("globalStorage")
        .join("state.vscdb"))
}

// ───────── 进程检测（管家 :110-129） ─────────

/// 检测 Cursor 是否在运行。管家明确「使用 tasklist 命令查询，不杀进程」。
pub fn cursor_running() -> bool {
    match Command::new("tasklist")
        .args(["/FI", "IMAGENAME eq Cursor.exe", "/NH"])
        .output()
    {
        Ok(out) => {
            let text = String::from_utf8_lossy(&out.stdout).to_string()
                + &String::from_utf8_lossy(&out.stderr);
            text.contains("Cursor.exe")
        }
        Err(_) => false,
    }
}

// ───────── 对话备份（管家 :136-150 / :150-280） ─────────

/// 列出所有对话备份，按修改时间倒序（管家 :136-147）。
pub fn list_chat_backups() -> Result<Vec<PathBuf>, String> {
    let dir = chat_backup_dir()?;
    let mut files: Vec<PathBuf> = fs::read_dir(&dir)
        .map_err(|e| format!("读取备份目录失败: {}", e))?
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .map(|n| n.starts_with("state_") && n.ends_with(".vscdb"))
                .unwrap_or(false)
        })
        .collect();
    files.sort_by_key(|p| {
        std::cmp::Reverse(
            p.metadata()
                .and_then(|m| m.modified())
                .unwrap_or(std::time::UNIX_EPOCH),
        )
    });
    Ok(files)
}

/// 一次备份操作的结果。字段对齐管家 :273-280。
#[derive(Debug, Clone)]
pub struct BackupOutcome {
    pub ok: bool,
    pub path: Option<String>,
    pub size: u64,
    pub method: String,
    pub elapsed_sec: f64,
    pub message: String,
    /// 管家 :187-200：源库超上限时 skipped=true、skip_reason=source_too_large
    pub skipped: bool,
    pub skip_reason: Option<String>,
}

/// 备份 Cursor 全部对话数据（管家 :150-280）。
///
/// 优先 SQLite online backup；Cursor 占库导致失败时回退文件副本。
/// 默认拒绝超大库全量拷贝。超时**不**回退 copy2（管家 :232-244）。
pub fn backup_all_chats(max_bytes: Option<u64>, allow_large: bool, timeout_sec: u64) -> BackupOutcome {
    let started = Instant::now();
    let max_bytes = max_bytes.unwrap_or(DEFAULT_MAX_BACKUP_BYTES);

    let src = match cursor_vscdb_path() {
        Ok(p) => p,
        Err(e) => {
            return BackupOutcome {
                ok: false,
                path: None,
                size: 0,
                method: "error".to_string(),
                elapsed_sec: 0.0,
                message: e,
                skipped: false,
                skip_reason: None,
            }
        }
    };
    if !src.exists() {
        return BackupOutcome {
            ok: false,
            path: None,
            size: 0,
            method: "error".to_string(),
            elapsed_sec: 0.0,
            message: format!("未找到对话数据库：{}", src.display()),
            skipped: false,
            skip_reason: None,
        };
    }

    let src_size = fs::metadata(&src).map(|m| m.len()).unwrap_or(0);

    // 大文件检查（管家 :184-200）
    if !allow_large && max_bytes > 0 && src_size > max_bytes {
        return BackupOutcome {
            ok: true,
            path: None,
            size: src_size,
            method: "skipped_large".to_string(),
            elapsed_sec: 0.0,
            message: format!(
                "已跳过全量对话备份：源库 {} 字节超过上限 {} 字节。\
                 禁止对超大 state.vscdb 做 SQLite backup/copy（会打满磁盘）。\
                 若确需全量备份，传入 allow_large=true 或提高 max_bytes。",
                src_size, max_bytes
            ),
            skipped: true,
            skip_reason: Some("source_too_large".to_string()),
        };
    }

    let dir = match chat_backup_dir() {
        Ok(d) => d,
        Err(e) => {
            return BackupOutcome {
                ok: false,
                path: None,
                size: src_size,
                method: "error".to_string(),
                elapsed_sec: started.elapsed().as_secs_f64(),
                message: e,
                skipped: false,
                skip_reason: None,
            }
        }
    };
    let ts = chrono_lite_timestamp();
    let dst = dir.join(format!("state_{}.vscdb", ts));

    // 优先 SQLite online backup（管家 :208-223）
    let mut method = "sqlite_backup".to_string();
    let backup_result: Result<(), String> = (|| {
        let src_conn = Connection::open_with_flags(&src, OpenFlags::SQLITE_OPEN_READ_ONLY)
            .map_err(|e| format!("{}", e))?;
        let mut dst_conn = Connection::open(&dst).map_err(|e| format!("{}", e))?;
        let backup = Backup::new(&src_conn, &mut dst_conn).map_err(|e| format!("{}", e))?;
        loop {
            match backup.step(100) {
                Ok(StepResult::Done) => break,
                // More 正常推进；Busy/Locked 对应管家 sqlite3 连接 timeout 内的等待重试
                // StepResult 为 non_exhaustive，其余变体同样按重试处理
                Ok(_) => {
                    if started.elapsed() > Duration::from_secs(timeout_sec) {
                        return Err(format!("sqlite_backup 超过 {}s", timeout_sec));
                    }
                    std::thread::sleep(Duration::from_millis(16));
                }
                Err(e) => return Err(format!("{}", e)),
            }
        }
        Ok(())
    })();

    if let Err(e1) = backup_result {
        // 清理失败的目标文件（管家 :224-230）
        if dst.exists() {
            let _ = fs::remove_file(&dst);
        }
        // 超时不再回退 copy2（管家 :232-244）
        if e1.contains("超过") {
            return BackupOutcome {
                ok: false,
                path: None,
                size: src_size,
                method: "aborted_timeout".to_string(),
                elapsed_sec: round2(started.elapsed().as_secs_f64()),
                message: format!("备份中止（超时）：{}。未做 copy2 全量回退。", e1),
                skipped: true,
                skip_reason: Some("timeout".to_string()),
            };
        }
        // 回退到文件副本（管家 :246-258）
        if !allow_large && max_bytes > 0 && src_size > max_bytes {
            let msg = format!("源库过大，禁止 copy2 回退; {}", e1);
            return BackupOutcome {
                ok: false,
                path: None,
                size: src_size,
                method: "error".to_string(),
                elapsed_sec: round2(started.elapsed().as_secs_f64()),
                message: if cursor_running() {
                    format!("Cursor 占用数据库，备份失败：{}", msg)
                } else {
                    format!("备份失败：{}", msg)
                },
                skipped: false,
                skip_reason: None,
            };
        }
        if started.elapsed() > Duration::from_secs(timeout_sec) {
            return BackupOutcome {
                ok: false,
                path: None,
                size: src_size,
                method: "aborted_timeout".to_string(),
                elapsed_sec: round2(started.elapsed().as_secs_f64()),
                message: "copy2 前已超时".to_string(),
                skipped: true,
                skip_reason: Some("timeout".to_string()),
            };
        }
        if let Err(e2) = fs::copy(&src, &dst) {
            let msg = format!("{}; fallback={}", e1, e2);
            return BackupOutcome {
                ok: false,
                path: None,
                size: src_size,
                method: "error".to_string(),
                elapsed_sec: round2(started.elapsed().as_secs_f64()),
                message: if cursor_running() {
                    format!("Cursor 占用数据库，备份失败：{}", msg)
                } else {
                    format!("备份失败：{}", msg)
                },
                skipped: false,
                skip_reason: None,
            };
        }
        method = "copy2_fallback".to_string();
    }

    // 验证备份结果（管家 :260-262）
    let dst_size = fs::metadata(&dst).map(|m| m.len()).unwrap_or(0);
    if dst_size == 0 {
        return BackupOutcome {
            ok: false,
            path: None,
            size: src_size,
            method: "error".to_string(),
            elapsed_sec: round2(started.elapsed().as_secs_f64()),
            message: "备份失败：目标文件为空".to_string(),
            skipped: false,
            skip_reason: None,
        };
    }

    let note = if method == "copy2_fallback" {
        "（Cursor 占用时用文件副本；导入前须退出 Cursor）"
    } else {
        ""
    };
    let message = format!(
        "已备份全部对话（{}，{} 字节）{}\n备份路径：存放 {}",
        dst.file_name().and_then(|n| n.to_str()).unwrap_or(""),
        dst_size,
        note,
        dir.display()
    );

    BackupOutcome {
        ok: true,
        path: Some(dst.to_string_lossy().to_string()),
        size: dst_size,
        method,
        elapsed_sec: round2(started.elapsed().as_secs_f64()),
        message,
        skipped: false,
        skip_reason: None,
    }
}

// ───────── 导入（管家 :283-350） ─────────

#[derive(Debug, Clone)]
pub struct ImportOutcome {
    pub ok: bool,
    pub imported: Option<String>,
    pub safety: Option<String>,
    pub message: String,
}

/// 导入对话备份到 Cursor（管家 :283-350）。
///
/// 管家 :296-301：Cursor 仍在运行时拒绝导入，并明确「本程序不会结束 Cursor」。
pub fn import_latest_chat(filename: Option<&str>) -> ImportOutcome {
    if cursor_running() {
        return ImportOutcome {
            ok: false,
            imported: None,
            safety: None,
            message: "请先确保 Cursor 已完全退出后再导入。（本程序不会结束 Cursor）".to_string(),
        };
    }

    let backups = match list_chat_backups() {
        Ok(b) => b,
        Err(e) => {
            return ImportOutcome {
                ok: false,
                imported: None,
                safety: None,
                message: e,
            }
        }
    };
    if backups.is_empty() {
        return ImportOutcome {
            ok: false,
            imported: None,
            safety: None,
            message: "没有可用的对话备份".to_string(),
        };
    }

    let src: PathBuf = match filename {
        Some(name) => {
            let cand = match chat_backup_dir() {
                Ok(d) => d.join(name),
                Err(e) => {
                    return ImportOutcome {
                        ok: false,
                        imported: None,
                        safety: None,
                        message: e,
                    }
                }
            };
            if !cand.exists() {
                return ImportOutcome {
                    ok: false,
                    imported: None,
                    safety: None,
                    message: format!("备份不存在：{}", name),
                };
            }
            cand
        }
        None => backups[0].clone(),
    };

    let dst = match cursor_vscdb_path() {
        Ok(p) => p,
        Err(e) => {
            return ImportOutcome {
                ok: false,
                imported: None,
                safety: None,
                message: e,
            }
        }
    };

    // 安全备份（管家 :321-338）
    let safety_name = format!(
        "state.vscdb.before_import_{}",
        chrono_lite_timestamp()
    );
    let safety = dst
        .parent()
        .map(|p| p.join(safety_name))
        .unwrap_or_else(|| dst.clone());

    if dst.exists() {
        let safety_result: Result<(), String> = (|| {
            let sconn = Connection::open_with_flags(&dst, OpenFlags::SQLITE_OPEN_READ_ONLY)
                .map_err(|e| format!("{}", e))?;
            let mut dconn = Connection::open(&safety).map_err(|e| format!("{}", e))?;
            let backup = Backup::new(&sconn, &mut dconn).map_err(|e| format!("{}", e))?;
            loop {
                match backup.step(100) {
                    Ok(StepResult::Done) => break,
                    // 安全备份无独立超时参数，Busy/Locked 按重试处理（管家此处用 sqlite3 默认 timeout）
                    // StepResult 为 non_exhaustive，其余变体同样按重试处理
                    Ok(_) => std::thread::sleep(Duration::from_millis(16)),
                    Err(e) => return Err(format!("{}", e)),
                }
            }
            Ok(())
        })();
        // SQLite backup 失败则回退文件副本（管家 :337-338）
        if safety_result.is_err() {
            let _ = fs::copy(&dst, &safety);
        }
    }

    if let Err(e) = fs::copy(&src, &dst) {
        return ImportOutcome {
            ok: false,
            imported: None,
            safety: None,
            message: format!("导入失败：{}", e),
        };
    }

    ImportOutcome {
        ok: true,
        imported: Some(src.to_string_lossy().to_string()),
        safety: if safety.exists() {
            Some(safety.to_string_lossy().to_string())
        } else {
            None
        },
        message: format!(
            "已导入对话备份：{}\n请重新打开 Cursor 查看历史对话。",
            src.file_name().and_then(|n| n.to_str()).unwrap_or("")
        ),
    }
}

// ───────── 网络设置（管家 :357-393 / :393-484 / :549-571） ─────────

/// 读取 settings.json（管家 :357-372）。文件不存在返回空对象。
fn read_settings() -> Result<Map<String, Value>, String> {
    let p = cursor_settings_path()?;
    if !p.exists() {
        return Ok(Map::new());
    }
    let txt = fs::read_to_string(&p).map_err(|_| "无法读取 Cursor settings.json（格式错误）".to_string())?;
    let parsed: Value =
        serde_json::from_str(&txt).map_err(|_| "无法读取 Cursor settings.json（格式错误）".to_string())?;
    match parsed {
        Value::Object(m) => Ok(m),
        _ => Err("无法读取 Cursor settings.json（内容不是合法 JSON）".to_string()),
    }
}

/// 原子写入 settings.json（管家 :375-390）：tmp + rename。
fn write_settings(data: &Map<String, Value>) -> Result<(), String> {
    let p = cursor_settings_path()?;
    if let Some(parent) = p.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("{}", e))?;
    }
    let tmp = p.with_extension("tmp");
    let txt = serde_json::to_string_pretty(data).map_err(|e| format!("{}", e))?;
    fs::write(&tmp, txt).map_err(|e| format!("{}", e))?;
    fs::rename(&tmp, &p).map_err(|e| {
        let _ = fs::remove_file(&tmp);
        format!("{}", e)
    })
}

/// 重置 Cursor 会话配置（清除代理设置），重置前备份原配置（管家 :393-432）。
pub fn reset_session_network() -> Result<Value, String> {
    let mut data = read_settings()?;
    let backup_path = network_backup_path()?;

    // 保存快照：存在的键进 present，缺失的进 absent（管家 :407-417）
    let mut present = Map::new();
    let mut absent: Vec<Value> = Vec::new();
    for k in NETWORK_KEYS {
        match data.get(k) {
            Some(v) => {
                present.insert(k.to_string(), v.clone());
            }
            None => absent.push(Value::String(k.to_string())),
        }
    }
    let snapshot = json!({ "present": present, "absent": absent });
    fs::write(
        &backup_path,
        serde_json::to_string_pretty(&snapshot).map_err(|e| format!("{}", e))?,
    )
    .map_err(|e| format!("写入网络配置备份失败: {}", e))?;

    // 清除代理设置（管家 :419-421）
    data.insert("http.proxySupport".to_string(), Value::String("off".to_string()));
    data.insert("http.proxy".to_string(), Value::String(String::new()));
    write_settings(&data).map_err(|e| format!("重置会话配置失败：{}", e))?;

    Ok(json!({
        "ok": true,
        "message": "已重置 Cursor 会话配置。请完全退出并重新打开 Cursor 后生效。",
        "backup": backup_path.to_string_lossy(),
    }))
}

/// 从备份恢复 Cursor 会话配置（管家 :435-484）。
pub fn restore_session_network() -> Result<Value, String> {
    let bp = network_backup_path()?;
    if !bp.exists() {
        return Ok(json!({
            "ok": false,
            "error": "没有可恢复的配置备份，请先使用「重置 Cursor 会话配置」",
        }));
    }
    let txt = fs::read_to_string(&bp).map_err(|_| "配置备份损坏，无法恢复".to_string())?;
    let snap: Value =
        serde_json::from_str(&txt).map_err(|_| "配置备份损坏，无法恢复".to_string())?;
    let snap_obj = snap
        .as_object()
        .ok_or_else(|| "配置备份格式无效，无法恢复".to_string())?;
    if !snap_obj.contains_key("present") {
        return Ok(json!({
            "ok": false,
            "error": "配置备份格式无效，无法恢复",
        }));
    }
    let present = snap_obj
        .get("present")
        .and_then(|v| v.as_object())
        .ok_or_else(|| "配置备份格式无效，无法恢复".to_string())?;
    let absent = snap_obj.get("absent").and_then(|v| v.as_array()).cloned().unwrap_or_default();

    let mut data = read_settings()?;
    for (k, v) in present {
        data.insert(k.clone(), v.clone());
    }
    for k in absent {
        if let Some(key) = k.as_str() {
            data.remove(key);
        }
    }
    write_settings(&data).map_err(|e| format!("恢复配置失败：{}", e))?;

    Ok(json!({
        "ok": true,
        "message": "已恢复配置。请完全退出并重新打开 Cursor 后生效。",
    }))
}

/// 获取当前网络设置（管家 :549-562）。
pub fn get_network_settings() -> Map<String, Value> {
    let mut result = Map::new();
    if let Ok(data) = read_settings() {
        for k in NETWORK_KEYS {
            if let Some(v) = data.get(k) {
                result.insert(k.to_string(), v.clone());
            }
        }
    }
    result
}

/// 是否存在网络设置备份（管家 :565-571）。
pub fn has_network_backup() -> bool {
    network_backup_path().map(|p| p.exists()).unwrap_or(false)
}

// ───────── 备份管理（管家 :491-547） ─────────

/// 备份元信息，对齐管家 :499-508 的字段。
#[derive(Debug, Clone, serde::Serialize)]
pub struct BackupMeta {
    pub path: String,
    pub name: String,
    pub size_bytes: u64,
    pub size_mb: f64,
    pub created_at: f64,
}

pub fn list_all_backups() -> Result<Vec<BackupMeta>, String> {
    let files = list_chat_backups()?;
    let mut out = Vec::new();
    for p in files {
        let size = fs::metadata(&p).map(|m| m.len()).unwrap_or(0);
        let mtime = fs::metadata(&p)
            .and_then(|m| m.modified())
            .map(|t| t.duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_secs_f64())
            .unwrap_or(0.0);
        out.push(BackupMeta {
            path: p.to_string_lossy().to_string(),
            name: p.file_name().and_then(|n| n.to_str()).unwrap_or("").to_string(),
            size_bytes: size,
            size_mb: round2(size as f64 / (1024.0 * 1024.0)),
            created_at: mtime,
        });
    }
    Ok(out)
}

pub fn get_backup_count() -> Result<usize, String> {
    Ok(list_chat_backups()?.len())
}

pub fn get_latest_backup() -> Result<Option<PathBuf>, String> {
    Ok(list_chat_backups()?.into_iter().next())
}

/// 删除指定备份（管家 :530-546）。只允许删备份目录下的文件名。
pub fn delete_backup(filename: &str) -> Result<bool, String> {
    // 防目录穿越：只接受纯文件名
    if filename.is_empty()
        || filename.contains('/')
        || filename.contains('\\')
        || filename.contains("..")
    {
        return Ok(false);
    }
    let p = chat_backup_dir()?.join(filename);
    if p.exists() {
        fs::remove_file(&p).map_err(|e| format!("删除失败: {}", e))?;
        return Ok(true);
    }
    Ok(false)
}

// ───────── 内部工具 ─────────

/// 生成 `YYYYMMDD_HHMMSS` 时间戳（管家 :203 用 datetime.now().strftime）。
fn chrono_lite_timestamp() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    // 由 Unix 秒换算为本地日历时间（不引第三方时间库）
    let days = (secs / 86_400) as i64;
    let time_of_day = secs % 86_400;
    let (y, m, d) = civil_from_days(days + 719_163);
    let hour = time_of_day / 3600;
    let minute = (time_of_day % 3600) / 60;
    let second = time_of_day % 60;
    format!(
        "{:04}{:02}{:02}_{:02}{:02}{:02}",
        y, m, d, hour, minute, second
    )
}

/// Howard Hinnant 的 days_from_civil 逆运算，用于秒→年月日。
fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as i64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let y = if m <= 2 { y + 1 } else { y };
    (y, m, d)
}

fn round2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

/// 供上层调用前记录日志（管家 gui.py 按钮侧有日志）。
pub fn log_op(name: &str, ok: bool, detail: &str) {
    logger::log_info(&format!(
        "[OtherFeatures] {} {}: {}",
        name,
        if ok { "成功" } else { "失败" },
        detail
    ));
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 管家 constants.py:148：默认上限 512 MiB。
    #[test]
    fn default_max_backup_bytes_is_512_mib() {
        assert_eq!(DEFAULT_MAX_BACKUP_BYTES, 512 * 1024 * 1024);
    }

    /// 管家 constants.py:176-182：五个网络键齐全且顺序一致。
    #[test]
    fn network_keys_match_butler_order() {
        assert_eq!(
            NETWORK_KEYS,
            [
                "http.proxy",
                "http.proxySupport",
                "http.proxyStrictSSL",
                "http.noProxy",
                "http.proxyAuthorization"
            ]
        );
    }

    /// 时间戳格式 `YYYYMMDD_HHMMSS`（管家 :203）。
    #[test]
    fn timestamp_shape_is_valid() {
        let ts = chrono_lite_timestamp();
        assert_eq!(ts.len(), 15, "实际: {}", ts);
        assert_eq!(&ts[8..9], "_");
        assert!(ts[..8].chars().all(|c| c.is_ascii_digit()));
        assert!(ts[9..].chars().all(|c| c.is_ascii_digit()));
    }

    /// 秒→年月日换算：Unix 秒 1787295600 = 2026-08-21 07:00:00 UTC。
    #[test]
    fn civil_from_days_known_value() {
        let secs: u64 = 1_787_295_600;
        // civil_from_days 内部自带 1970 纪元偏移，此处只传「距 1970-01-01 的天数」
        let days = (secs / 86_400) as i64;
        assert_eq!(days, 20_686);
        let (y, m, d) = civil_from_days(days);
        assert_eq!((y, m, d), (2026, 8, 21));
    }

    /// 删除备份的目录穿越防护。
    #[test]
    fn delete_backup_rejects_traversal() {
        assert!(!delete_backup("..\\..\\state.vscdb").unwrap_or(true));
        assert!(!delete_backup("").unwrap_or(true));
        assert!(!delete_backup("a/b.vscdb").unwrap_or(true));
    }

    /// round2 四舍五入到两位。
    #[test]
    fn round2_keeps_two_decimals() {
        assert_eq!(round2(1.234), 1.23);
        assert_eq!(round2(1.235), 1.24);
        assert_eq!(round2(0.0), 0.0);
    }
}
