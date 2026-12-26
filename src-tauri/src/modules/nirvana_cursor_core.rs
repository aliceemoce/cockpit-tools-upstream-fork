//! Cursor 核心模块 — 移植自 cursor-core.js (1346 行)。
//!
//! 包含：
//! - 路径管理：state.vscdb / storage.json / machineId / main.js / workbench
//! - ID 生成：machineId / macMachineId / devDeviceId / sqmId / macAddress
//! - 本地账号读取：从 state.vscdb 读取 cursorAuth/*
//! - API 请求：usage-summary / auth/me
//! - Token 管理：writeTokenToDb / switchTokensInDb
//! - 进程控制：closeCursor / startCursor
//! - 机器码重置：resetWindowsMachineGuid / resetStorageJsonIds / resetMachineIdFile
//! - 环境清理：cleanCursorEnvironment
//! - Patch：patchCursorMachineId / patchCursorWorkbench
//! - 恢复：restoreCursorMainJs / restoreOriginalMachineGuid

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use rand::Rng;
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256, Sha512};
use uuid::Uuid;

// ──────────────────────────── 路径管理 ────────────────────────────

/// 获取 Cursor state.vscdb 路径（移植自 `getCursorDbPath()`）。
pub fn get_cursor_db_path() -> PathBuf {
    if cfg!(target_os = "macos") {
        dirs::home_dir()
            .unwrap_or_default()
            .join("Library/Application Support/Cursor/User/globalStorage/state.vscdb")
    } else if cfg!(target_os = "windows") {
        PathBuf::from(std::env::var("APPDATA").unwrap_or_default())
            .join("Cursor/User/globalStorage/state.vscdb")
    } else {
        dirs::home_dir()
            .unwrap_or_default()
            .join(".config/Cursor/User/globalStorage/state.vscdb")
    }
}

/// 获取 Cursor storage.json 路径（移植自 `getCursorStorageJsonPath()`）。
pub fn get_cursor_storage_json_path() -> PathBuf {
    if cfg!(target_os = "macos") {
        dirs::home_dir()
            .unwrap_or_default()
            .join("Library/Application Support/Cursor/User/globalStorage/storage.json")
    } else if cfg!(target_os = "windows") {
        PathBuf::from(std::env::var("APPDATA").unwrap_or_default())
            .join("Cursor/User/globalStorage/storage.json")
    } else {
        dirs::home_dir()
            .unwrap_or_default()
            .join(".config/Cursor/User/globalStorage/storage.json")
    }
}

/// 获取 Cursor machineId 文件路径（移植自 `getCursorMachineIdPath()`）。
pub fn get_cursor_machine_id_path() -> PathBuf {
    if cfg!(target_os = "macos") {
        dirs::home_dir()
            .unwrap_or_default()
            .join("Library/Application Support/Cursor/machineId")
    } else if cfg!(target_os = "windows") {
        PathBuf::from(std::env::var("APPDATA").unwrap_or_default())
            .join("Cursor/machineId")
    } else {
        dirs::home_dir()
            .unwrap_or_default()
            .join(".config/cursor/machineid")
    }
}

/// 获取 Cursor main.js 路径（移植自 `getCursorMainJsPath()`）。
pub fn get_cursor_main_js_path() -> Option<PathBuf> {
    // 先尝试 findAppPath 逻辑（扫描常见位置）
    if let Some(app_path) = find_app_path_cursor() {
        let main_js = if cfg!(target_os = "windows") {
            if app_path.extension().map_or(false, |e| e == "exe") {
                app_path.parent().unwrap().join("resources/app/out/main.js")
            } else {
                app_path.join("resources/app/out/main.js")
            }
        } else if cfg!(target_os = "macos") {
            app_path.join("Contents/Resources/app/out/main.js")
        } else {
            app_path.join("resources/app/out/main.js")
        };
        if main_js.exists() {
            return Some(main_js);
        }
    }
    // 候选路径
    let candidates: Vec<PathBuf> = if cfg!(target_os = "macos") {
        vec!["/Applications/Cursor.app/Contents/Resources/app/out/main.js".into()]
    } else if cfg!(target_os = "windows") {
        let local = std::env::var("LOCALAPPDATA").unwrap_or_default();
        let pf = std::env::var("ProgramFiles").unwrap_or_else(|_| r"C:\Program Files".into());
        vec![
            PathBuf::from(&local).join("Programs/Cursor/resources/app/out/main.js"),
            PathBuf::from(&pf).join("Cursor/resources/app/out/main.js"),
        ]
    } else {
        vec!["/opt/Cursor/resources/app/out/main.js".into()]
    };
    for p in candidates {
        if p.exists() {
            return Some(p);
        }
    }
    None
}

/// 获取 Cursor workbench.desktop.main.js 路径（移植自 `getCursorWorkbenchPath()`）。
pub fn get_cursor_workbench_path() -> Option<PathBuf> {
    let main_js = get_cursor_main_js_path()?;
    let wb = main_js
        .parent()
        .unwrap()
        .join("vs/workbench/workbench.desktop.main.js");
    if wb.exists() {
        Some(wb)
    } else {
        None
    }
}

/// 扫描 Cursor 安装路径（移植自 `findAppPath("cursor")`）。
fn find_app_path_cursor() -> Option<PathBuf> {
    let local = std::env::var("LOCALAPPDATA").unwrap_or_default();
    let pf = std::env::var("ProgramFiles").unwrap_or_else(|_| r"C:\Program Files".into());
    let pf86 = std::env::var("ProgramFiles(x86)").unwrap_or_else(|_| r"C:\Program Files (x86)".into());

    let candidates: Vec<PathBuf> = if cfg!(target_os = "windows") {
        vec![
            PathBuf::from(&local).join("Programs/Cursor/Cursor.exe"),
            PathBuf::from(&local).join("Cursor/Cursor.exe"),
            PathBuf::from(&pf).join("Cursor/Cursor.exe"),
            PathBuf::from(&pf86).join("Cursor/Cursor.exe"),
        ]
    } else if cfg!(target_os = "macos") {
        vec!["/Applications/Cursor.app".into()]
    } else {
        vec!["/opt/Cursor".into()]
    };
    for p in candidates {
        if p.exists() {
            return Some(p);
        }
    }
    None
}

// ──────────────────────────── ID 生成 ────────────────────────────

/// 生成 machineId: 64 字符 hex (SHA256)（移植自 `generateMachineId()`）。
pub fn generate_machine_id() -> String {
    let mut rng = rand::thread_rng();
    let bytes: Vec<u8> = (0..32).map(|_| rng.gen()).collect();
    let mut hasher = Sha256::new();
    hasher.update(&bytes);
    format!("{:x}", hasher.finalize())
}

/// 生成 macMachineId: 128 字符 hex (SHA512)（移植自 `generateMacMachineId()`）。
pub fn generate_mac_machine_id() -> String {
    let mut rng = rand::thread_rng();
    let bytes: Vec<u8> = (0..64).map(|_| rng.gen()).collect();
    let mut hasher = Sha512::new();
    hasher.update(&bytes);
    format!("{:x}", hasher.finalize())
}

/// 生成 devDeviceId: UUID v4 格式（移植自 `generateDeviceId()`）。
pub fn generate_device_id() -> String {
    Uuid::new_v4().to_string()
}

/// 生成 sqmId: {UUID} 大写格式（移植自 `generateSqmId()`）。
pub fn generate_sqm_id() -> String {
    format!("{{{}}}", Uuid::new_v4().to_string().to_uppercase())
}

/// 生成随机 MAC 地址（移植自 `generateMacAddress()`）。
pub fn generate_mac_address() -> String {
    let hex_chars = "0123456789ABCDEF";
    let mut rng = rand::thread_rng();
    let mut mac = String::new();
    for i in 0..6 {
        if i > 0 {
            mac.push(':');
        }
        let a = hex_chars.chars().nth(rng.gen_range(0..16)).unwrap();
        let b = hex_chars.chars().nth(rng.gen_range(0..16)).unwrap();
        mac.push(a);
        mac.push(b);
    }
    if mac == "00:00:00:00:00:00" || mac == "FF:FF:FF:FF:FF:FF" {
        return generate_mac_address();
    }
    mac
}

// ──────────────────────────── 本地账号读取 ────────────────────────────

/// 本地 Cursor 账号信息。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CursorLocalAccount {
    pub email: String,
    pub access_token: String,
    pub refresh_token: String,
    pub sign_up_type: Option<String>,
    pub membership_type: Option<String>,
    pub onboarding_date: Option<String>,
    pub user_id: Option<String>,
}

/// 从 Cursor 本地 state.vscdb 读取登录账号（移植自 `getLocalCursorAccount()`）。
pub fn get_local_cursor_account() -> Option<CursorLocalAccount> {
    let db_path = get_cursor_db_path();
    if !db_path.exists() {
        return None;
    }
    let conn = Connection::open(&db_path).ok()?;
    let mut stmt = conn
        .prepare("SELECT key, value FROM ItemTable WHERE key LIKE 'cursorAuth%'")
        .ok()?;
    let rows: Vec<(String, String)> = stmt
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
        .ok()?
        .filter_map(|r| r.ok())
        .collect();
    drop(stmt);

    if rows.is_empty() {
        return None;
    }

    let mut auth: std::collections::HashMap<String, String> = std::collections::HashMap::new();
    for (key, value) in &rows {
        let k = key.replace("cursorAuth/", "");
        auth.insert(k, value.clone());
    }

    let email = auth.get("cachedEmail")?.clone();
    let access_token = auth.get("accessToken")?.clone();
    if email.is_empty() || access_token.is_empty() {
        return None;
    }

    let refresh_token = auth
        .get("refreshToken")
        .cloned()
        .unwrap_or_else(|| access_token.clone());

    // 从 JWT 提取 userId
    let user_id = extract_jwt_sub(&access_token);

    Some(CursorLocalAccount {
        email,
        access_token,
        refresh_token,
        sign_up_type: auth.get("cachedSignUpType").cloned(),
        membership_type: auth.get("stripeMembershipType").cloned(),
        onboarding_date: auth.get("onboardingDate").cloned(),
        user_id,
    })
}

/// 从 JWT token 的 payload 提取 sub 字段。
fn extract_jwt_sub(token: &str) -> Option<String> {
    let parts: Vec<&str> = token.split('.').collect();
    if parts.len() != 3 {
        return None;
    }
    let decoded = base64_decode(parts[1])?;
    let json: Value = serde_json::from_slice(&decoded).ok()?;
    json.get("sub").and_then(|v| v.as_str()).map(|s| s.to_string())
}

/// 安全 base64 解码（含 URL-safe 变体）。
fn base64_decode(input: &str) -> Option<Vec<u8>> {
    // 简单 base64 解码，补齐 padding
    let mut s = input.replace('-', "+").replace('_', "/");
    while s.len() % 4 != 0 {
        s.push('=');
    }
    // 使用内置的 base64 解码（通过 reqwest 间接依赖 base64）
    // 这里手动实现一个简单的 base64 解码
    base64_decode_impl(&s)
}

fn base64_decode_impl(input: &str) -> Option<Vec<u8>> {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut output = Vec::new();
    let bytes: Vec<u8> = input.bytes().filter(|&b| b != b'=').collect();
    let mut buf: u32 = 0;
    let mut bits: u32 = 0;
    for &b in &bytes {
        let val = TABLE.iter().position(|&t| t == b)? as u32;
        buf = (buf << 6) | val;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            output.push((buf >> bits) as u8);
            buf &= (1 << bits) - 1;
        }
    }
    Some(output)
}

// ──────────────────────────── buildSessionToken ────────────────────────────

/// 构建 Session Token（userId::token 格式）（移植自 `buildSessionToken()`）。
pub fn build_session_token(token: &str) -> String {
    if token.contains("::") {
        return token.to_string();
    }
    if token.starts_with("eyJ") {
        if let Some(sub) = extract_jwt_sub(token) {
            return format!("{}::{}", sub, token);
        }
    }
    token.to_string()
}

// ──────────────────────────── Token 写入数据库 ────────────────────────────

/// Token 写入结果。
#[derive(Debug, Serialize, Deserialize)]
pub struct TokenWriteResult {
    pub success: bool,
    pub message: Option<String>,
}

/// 将登录 Token 写入 Cursor 数据库（移植自 `writeTokenToDb()`）。
pub fn write_token_to_db(session_token: &str, email: &str) -> TokenWriteResult {
    let db_path = get_cursor_db_path();
    if !db_path.exists() {
        return TokenWriteResult {
            success: false,
            message: Some("Cursor 数据库不存在".into()),
        };
    }
    let decoded_token = urlencoding_decode(session_token);
    let access_token = if decoded_token.contains("::") {
        decoded_token.split("::").nth(1).unwrap_or(&decoded_token).to_string()
    } else {
        decoded_token.clone()
    };

    let conn = match Connection::open(&db_path) {
        Ok(c) => c,
        Err(e) => {
            return TokenWriteResult {
                success: false,
                message: Some(format!("打开数据库失败: {e}")),
            }
        }
    };
    let entries: [(&str, &str); 4] = [
        ("cursorAuth/accessToken", &access_token),
        ("cursorAuth/refreshToken", &decoded_token),
        ("cursorAuth/cachedEmail", email),
        ("cursorAuth/cachedSignUpType", "Auth_0"),
    ];
    for (k, v) in &entries {
        if conn
            .execute(
                "INSERT OR REPLACE INTO ItemTable (key, value) VALUES (?1, ?2)",
                rusqlite::params![k, v],
            )
            .is_err()
        {
            return TokenWriteResult {
                success: false,
                message: Some("写入数据库失败".into()),
            };
        }
    }
    TokenWriteResult {
        success: true,
        message: None,
    }
}

/// 写入多个 Token 到数据库（移植自 `writeTokensToDb()`）。
pub fn write_tokens_to_db(access_token: &str, refresh_token: &str, email: &str) -> TokenWriteResult {
    let db_path = get_cursor_db_path();
    if !db_path.exists() {
        return TokenWriteResult {
            success: false,
            message: Some("Cursor 数据库不存在".into()),
        };
    }
    let conn = match Connection::open(&db_path) {
        Ok(c) => c,
        Err(e) => {
            return TokenWriteResult {
                success: false,
                message: Some(format!("打开数据库失败: {e}")),
            }
        }
    };
    let entries = [
        ("cursorAuth/accessToken", access_token),
        ("cursorAuth/refreshToken", refresh_token),
        ("cursorAuth/cachedEmail", email),
        ("cursorAuth/cachedSignUpType", "Auth_0"),
    ];
    for (k, v) in &entries {
        if conn
            .execute(
                "INSERT OR REPLACE INTO ItemTable (key, value) VALUES (?1, ?2)",
                rusqlite::params![k, v],
            )
            .is_err()
        {
            return TokenWriteResult {
                success: false,
                message: Some("写入数据库失败".into()),
            };
        }
    }
    TokenWriteResult {
        success: true,
        message: None,
    }
}

/// 在数据库中切换 Token — 核心换号函数（移植自 `switchTokensInDb()`）。
///
/// 1. 清理 WAL/SHM 文件
/// 2. 删除旧的认证数据
/// 3. 重置设备指纹 (telemetry IDs)
/// 4. 写入新的 Token
pub fn switch_tokens_in_db(access_token: &str, refresh_token: &str, email: &str) -> TokenWriteResult {
    let db_path = get_cursor_db_path();
    if !db_path.exists() {
        return TokenWriteResult {
            success: false,
            message: Some("Cursor 数据库不存在".into()),
        };
    }
    // 清理 WAL/SHM
    for suffix in &["-wal", "-shm"] {
        let f = format!("{}{}", db_path.display(), suffix);
        let _ = fs::remove_file(&f);
    }
    let conn = match Connection::open(&db_path) {
        Ok(c) => c,
        Err(e) => {
            return TokenWriteResult {
                success: false,
                message: Some(format!("打开数据库失败: {e}")),
            };
        }
    };
    // 删除旧认证数据
    let del_keys = [
        "cursorAuth/accessToken",
        "cursorAuth/refreshToken",
        "cursorAuth/cachedEmail",
        "cursorAuth/cachedSignUpType",
        "cursorAuth/stripeMembershipType",
    ];
    for key in &del_keys {
        let _ = conn.execute("DELETE FROM ItemTable WHERE key = ?1", rusqlite::params![key]);
    }
    // 重置设备指纹
    let _ = conn.execute(
        "INSERT OR REPLACE INTO ItemTable (key, value) VALUES (?1, ?2)",
        rusqlite::params!["storage.serviceMachineId", Uuid::new_v4().to_string()],
    );
    let _ = conn.execute(
        "INSERT OR REPLACE INTO ItemTable (key, value) VALUES (?1, ?2)",
        rusqlite::params!["telemetry.machineId", generate_machine_id()],
    );
    let _ = conn.execute(
        "INSERT OR REPLACE INTO ItemTable (key, value) VALUES (?1, ?2)",
        rusqlite::params!["telemetry.macMachineId", generate_mac_machine_id()],
    );
    let _ = conn.execute(
        "INSERT OR REPLACE INTO ItemTable (key, value) VALUES (?1, ?2)",
        rusqlite::params!["telemetry.devDeviceId", generate_device_id()],
    );
    let _ = conn.execute(
        "INSERT OR REPLACE INTO ItemTable (key, value) VALUES (?1, ?2)",
        rusqlite::params!["telemetry.sqmId", generate_sqm_id()],
    );
    // 写入新 Token
    let entries = [
        ("cursorAuth/accessToken", access_token),
        ("cursorAuth/refreshToken", refresh_token),
        ("cursorAuth/cachedEmail", email),
        ("cursorAuth/cachedSignUpType", "Auth_0"),
    ];
    for (k, v) in &entries {
        let _ = conn.execute(
            "INSERT OR REPLACE INTO ItemTable (key, value) VALUES (?1, ?2)",
            rusqlite::params![k, v],
        );
    }
    TokenWriteResult {
        success: true,
        message: Some("换号完成: Token 已替换 + 指纹已重置".into()),
    }
}

// ──────────────────────────── 进程控制 ────────────────────────────

/// 关闭 Cursor 进程（移植自 `closeCursor()`）。
pub fn close_cursor() -> Result<(), String> {
    if cfg!(target_os = "windows") {
        let _ = std::process::Command::new("taskkill")
            .args(["/IM", "Cursor.exe"])
            .output();
        // 等待退出
        for _ in 0..10 {
            std::thread::sleep(std::time::Duration::from_millis(500));
            let output = std::process::Command::new("tasklist")
                .args(["/FI", "IMAGENAME eq Cursor.exe", "/FO", "CSV", "/NH"])
                .output();
            if let Ok(o) = output {
                let stdout = String::from_utf8_lossy(&o.stdout);
                if !stdout.to_lowercase().contains("cursor.exe") {
                    return Ok(());
                }
            } else {
                return Ok(());
            }
        }
        // 强制结束
        let _ = std::process::Command::new("taskkill")
            .args(["/F", "/IM", "Cursor.exe", "/T"])
            .output();
        std::thread::sleep(std::time::Duration::from_millis(500));
    } else if cfg!(target_os = "macos") {
        let _ = std::process::Command::new("pkill")
            .args(["-x", "Cursor"])
            .output();
        std::thread::sleep(std::time::Duration::from_millis(3000));
        let _ = std::process::Command::new("pkill")
            .args(["-9", "-x", "Cursor"])
            .output();
        std::thread::sleep(std::time::Duration::from_millis(500));
    }
    Ok(())
}

/// 启动 Cursor 进程（移植自 `startCursor()`）。
pub fn start_cursor() -> Result<(), String> {
    if cfg!(target_os = "windows") {
        let app_path = find_app_path_cursor()
            .ok_or_else(|| "未找到 Cursor 安装路径".to_string())?;
        let exe = if app_path.extension().map_or(false, |e| e == "exe") {
            app_path.clone()
        } else {
            app_path.join("Cursor.exe")
        };
        std::process::Command::new("explorer.exe")
            .arg(&exe)
            .spawn()
            .map_err(|e| format!("启动 Cursor 失败: {e}"))?;
    } else if cfg!(target_os = "macos") {
        // 清理 Saved Application State
        let state_dir = dirs::home_dir()
            .unwrap_or_default()
            .join("Library/Saved Application State");
        if state_dir.exists() {
            if let Ok(entries) = fs::read_dir(&state_dir) {
                for entry in entries.flatten() {
                    let name = entry.file_name().to_string_lossy().to_lowercase();
                    if name.contains("cursor") && name.ends_with(".savedstate") {
                        let _ = fs::remove_dir_all(entry.path());
                    }
                }
            }
        }
        std::process::Command::new("open")
            .args(["-n", "-a", "Cursor"])
            .spawn()
            .map_err(|e| format!("启动 Cursor 失败: {e}"))?;
    }
    Ok(())
}

// ──────────────────────────── 机器码重置 ────────────────────────────

/// 重置结果。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResetResult {
    pub success: bool,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub old_guid: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub new_guid: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub backup_file: Option<String>,
}

/// 重置 Windows 注册表 MachineGuid（移植自 `resetWindowsMachineGuid()`）。
pub fn reset_windows_machine_guid() -> ResetResult {
    if !cfg!(target_os = "windows") {
        return ResetResult {
            success: false,
            message: "仅支持 Windows 系统".into(),
            old_guid: None,
            new_guid: None,
            backup_file: None,
        };
    }
    let home = dirs::home_dir().unwrap_or_default();
    let backup_dir = home.join("MachineGuid_Backups");
    let _ = fs::create_dir_all(&backup_dir);

    // 读取当前 GUID
    let current_guid = read_current_machine_guid().unwrap_or_default();

    // 备份原始值
    let backup_file = if !current_guid.is_empty() {
        let backups: Vec<_> = fs::read_dir(&backup_dir)
            .map(|entries| {
                entries
                    .flatten()
                    .map(|e| e.file_name().to_string_lossy().to_string())
                    .filter(|n| n.starts_with("MachineGuid_") && n.ends_with(".txt"))
                    .collect()
            })
            .unwrap_or_default();
        if backups.is_empty() {
            let ts = now_ts_string();
            let bf = backup_dir.join(format!("MachineGuid_{ts}.txt"));
            let _ = fs::write(&bf, &current_guid);
            Some(bf.to_string_lossy().to_string())
        } else {
            Some(backup_dir.join(&backups[0]).to_string_lossy().to_string())
        }
    } else {
        None
    };

    let new_guid = generate_device_id().to_uppercase();

    // 写入注册表
    let set_result = std::process::Command::new("powershell")
        .args([
            "-Command",
            &format!(
                "Set-ItemProperty -Path 'HKLM:\\SOFTWARE\\Microsoft\\Cryptography' -Name MachineGuid -Value '{new_guid}'"
            ),
        ])
        .output();

    match set_result {
        Ok(o) if o.status.success() => {
            // 验证
            let verify = read_current_machine_guid().unwrap_or_default();
            if verify == new_guid {
                ResetResult {
                    success: true,
                    message: "注册表 MachineGuid 重置成功".into(),
                    old_guid: if current_guid.is_empty() { None } else { Some(current_guid) },
                    new_guid: Some(new_guid),
                    backup_file,
                }
            } else {
                ResetResult {
                    success: false,
                    message: format!("验证失败：当前值 {verify} 与预期 {new_guid} 不匹配"),
                    old_guid: None,
                    new_guid: None,
                    backup_file: None,
                }
            }
        }
        Ok(o) => {
            let stderr = String::from_utf8_lossy(&o.stderr).to_string();
            if stderr.contains("Access is denied") || stderr.contains("拒绝访问") {
                ResetResult {
                    success: false,
                    message: "权限不足：需要以管理员身份运行本程序".into(),
                    old_guid: None,
                    new_guid: None,
                    backup_file: None,
                }
            } else {
                ResetResult {
                    success: false,
                    message: format!("写入注册表失败: {stderr}"),
                    old_guid: None,
                    new_guid: None,
                    backup_file: None,
                }
            }
        }
        Err(e) => ResetResult {
            success: false,
            message: format!("执行失败: {e}"),
            old_guid: None,
            new_guid: None,
            backup_file: None,
        },
    }
}

fn read_current_machine_guid() -> Option<String> {
    let output = std::process::Command::new("powershell")
        .args([
            "-Command",
            "Get-ItemProperty -Path 'HKLM:\\SOFTWARE\\Microsoft\\Cryptography' -Name MachineGuid | Select-Object -ExpandProperty MachineGuid",
        ])
        .output()
        .ok()?;
    let s = String::from_utf8_lossy(&output.stdout).trim().to_string();
    if s.is_empty() { None } else { Some(s) }
}

/// 重置 storage.json 中的 telemetry IDs（移植自 `resetStorageJsonIds()`）。
pub fn reset_storage_json_ids() -> ResetResult {
    let storage_path = get_cursor_storage_json_path();
    let dir = storage_path.parent().unwrap();
    let _ = fs::create_dir_all(dir);

    let mut data: Value = if storage_path.exists() {
        fs::read_to_string(&storage_path)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_else(|| serde_json::json!({}))
    } else {
        serde_json::json!({})
    };

    if let Some(obj) = data.as_object_mut() {
        obj.insert("telemetry.machineId".into(), serde_json::json!(generate_machine_id()));
        obj.insert("telemetry.macMachineId".into(), serde_json::json!(generate_mac_machine_id()));
        obj.insert("telemetry.devDeviceId".into(), serde_json::json!(generate_device_id()));
        obj.insert("telemetry.sqmId".into(), serde_json::json!(generate_sqm_id()));
    }

    match fs::write(&storage_path, serde_json::to_string_pretty(&data).unwrap()) {
        Ok(_) => ResetResult {
            success: true,
            message: "storage.json telemetry IDs 已重置".into(),
            old_guid: None,
            new_guid: None,
            backup_file: None,
        },
        Err(e) => ResetResult {
            success: false,
            message: format!("写入 storage.json 失败: {e}"),
            old_guid: None,
            new_guid: None,
            backup_file: None,
        },
    }
}

/// 重置 machineId 文件（移植自 `resetMachineIdFile()`）。
pub fn reset_machine_id_file() -> ResetResult {
    let machine_id_path = get_cursor_machine_id_path();
    let dir = machine_id_path.parent().unwrap();
    let _ = fs::create_dir_all(dir);
    let new_id = generate_device_id();
    match fs::write(&machine_id_path, &new_id) {
        Ok(_) => ResetResult {
            success: true,
            message: format!("machineId 文件已重置: {}...", &new_id[..8.min(new_id.len())]),
            old_guid: None,
            new_guid: None,
            backup_file: None,
        },
        Err(e) => ResetResult {
            success: false,
            message: format!("重置 machineId 文件失败: {e}"),
            old_guid: None,
            new_guid: None,
            backup_file: None,
        },
    }
}

// ──────────────────────────── 环境清理 ────────────────────────────

/// 清理 Cursor 环境（移植自 `cleanCursorEnvironment()`）。
pub fn clean_cursor_environment() -> Value {
    let mut result = serde_json::json!({
        "success": true,
        "message": "环境清理完成",
        "storageJsonStatus": "failed",
    });

    // 1. 重置 storage.json
    let storage_result = reset_storage_json_ids();
    if storage_result.success {
        result["storageJsonStatus"] = serde_json::json!("updated");
    }
    result["storageJsonPath"] = serde_json::json!(get_cursor_storage_json_path().to_string_lossy());

    // 2. 清理 state.vscdb
    let db_path = get_cursor_db_path();
    if db_path.exists() {
        for suffix in &["-wal", "-shm"] {
            let _ = fs::remove_file(format!("{}{}", db_path.display(), suffix));
        }
        if let Ok(conn) = Connection::open(&db_path) {
            let del_keys = [
                "cursorAuth/accessToken",
                "cursorAuth/refreshToken",
                "cursorAuth/cachedEmail",
                "cursorAuth/cachedSignUpType",
                "cursorAuth/stripeMembershipType",
                "cursorAuth/onboardingDate",
                "telemetry.firstSessionDate",
                "telemetry.lastSessionDate",
                "telemetry.currentSessionDate",
            ];
            for key in &del_keys {
                let _ = conn.execute("DELETE FROM ItemTable WHERE key = ?1", rusqlite::params![key]);
            }
            let _ = conn.execute(
                "INSERT OR REPLACE INTO ItemTable (key, value) VALUES (?1, ?2)",
                rusqlite::params!["storage.serviceMachineId", Uuid::new_v4().to_string()],
            );
            let _ = conn.execute(
                "DELETE FROM ItemTable WHERE key LIKE 'workbench.panel.composerChatViewPane.%'",
                [],
            );
            let _ = conn.execute(
                "DELETE FROM ItemTable WHERE key = ?1",
                rusqlite::params!["editorOverrideService.cache"],
            );
        }
    }

    // 3. 重置 machineId 文件
    let _ = reset_machine_id_file();

    // 4. 平台特定清理
    if cfg!(target_os = "windows") {
        let guid_result = reset_windows_machine_guid();
        result["oldGuid"] = serde_json::json!(guid_result.old_guid);
        result["newGuid"] = serde_json::json!(guid_result.new_guid);
        result["registryCleanSuccess"] = serde_json::json!(guid_result.success);
    }

    result
}

// ──────────────────────────── Patch ────────────────────────────

/// Patch 结果。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PatchResult {
    pub success: bool,
    pub message: String,
    pub patched: bool,
}

/// Patch Cursor main.js（替换硬件 ID 读取命令）（移植自 `patchCursorMachineId()`）。
///
/// 注意：永久禁用 MacAddress `/*csp2*/` patch（按项目规则）。
pub fn patch_cursor_machine_id() -> PatchResult {
    let main_js_path = match get_cursor_main_js_path() {
        Some(p) => p,
        None => {
            return PatchResult {
                success: false,
                message: "未找到 Cursor 安装路径".into(),
                patched: false,
            }
        }
    };
    let content = match fs::read_to_string(&main_js_path) {
        Ok(c) => c,
        Err(e) => {
            return PatchResult {
                success: false,
                message: format!("读取 main.js 失败: {e}"),
                patched: false,
            }
        }
    };
    // 检查是否已 patch
    if content.contains("/*csp1*/") {
        return PatchResult {
            success: true,
            message: "main.js 已经 patch 过".into(),
            patched: false,
        };
    }
    // 备份
    backup_file_if_needed(&main_js_path, "main.js.bak");

    let mut modified = content.clone();
    let mut patched_items = Vec::new();

    let machine_id = Uuid::new_v4().to_string();
    let _mac_addr = generate_mac_address();
    let device_id = Uuid::new_v4().to_string();

    // Pattern 1: timeout 替换
    let timeout_pattern = regex::Regex::new(r"=.{0,50}timeout.{0,10}5e3.*?,").ok();
    if let Some(pat) = timeout_pattern {
        if let Some(m) = pat.find(&modified) {
            let replacement = format!("=/*csp1*/\"{machine_id}\"/*1csp*/,");
            modified = format!("{}{}{}", &modified[..m.start()], replacement, &modified[m.end()..]);
            patched_items.push("MachineId");
        }
    }

    // Pattern 3: Device ID
    let dev_pattern = regex::Regex::new(r"return.{0,50}vscode/deviceid.*?getDeviceId\(\)").ok();
    if let Some(pat) = dev_pattern {
        if let Some(m) = pat.find(&modified) {
            let replacement = format!("return/*csp4*/\"{device_id}\"/*4csp*/");
            modified = format!("{}{}{}", &modified[..m.start()], replacement, &modified[m.end()..]);
            patched_items.push("DeviceId");
        }
    }

    // Pattern 4: getMachineId / getMacMachineId
    for (pattern_str, replacement, name) in [
        (
            r"async getMachineId\(\)\{return[^}]*?\?\?([^}]+)\}",
            "async getMachineId(){return $1}",
            "getMachineId",
        ),
        (
            r"async getMacMachineId\(\)\{return[^}]*?\?\?([^}]+)\}",
            "async getMacMachineId(){return $1}",
            "getMacMachineId",
        ),
    ] {
        if let Ok(pat) = regex::Regex::new(pattern_str) {
            let result = pat.replace_all(&modified, replacement).to_string();
            if result != modified {
                patched_items.push(name);
                modified = result;
            }
        }
    }

    if patched_items.is_empty() {
        return PatchResult {
            success: true,
            message: "未找到需要 patch 的模式".into(),
            patched: false,
        };
    }

    match fs::write(&main_js_path, &modified) {
        Ok(_) => PatchResult {
            success: true,
            message: format!("Patch 成功: {}", patched_items.join(", ")),
            patched: true,
        },
        Err(_) => PatchResult {
            success: true,
            message: "main.js 写入失败，已跳过".into(),
            patched: false,
        },
    }
}

/// Patch Cursor workbench.desktop.main.js（注入 auth bridge）（移植自 `patchCursorWorkbench()`）。
pub fn patch_cursor_workbench() -> PatchResult {
    let wb_path = match get_cursor_workbench_path() {
        Some(p) => p,
        None => {
            return PatchResult {
                success: false,
                message: "未找到 workbench.desktop.main.js 路径".into(),
                patched: false,
            }
        }
    };
    let content = match fs::read_to_string(&wb_path) {
        Ok(c) => c,
        Err(e) => {
            return PatchResult {
                success: false,
                message: format!("读取 workbench 失败: {e}"),
                patched: false,
            }
        }
    };
    if content.contains("/*jzzcg-auth-bridge*/") {
        return PatchResult {
            success: true,
            message: "workbench 已经 patch 过".into(),
            patched: false,
        };
    }
    // 备份
    backup_file_if_needed(&wb_path, "workbench.desktop.main.js.bak");

    let inject_point = match content.find("this.logout=") {
        Some(p) => p,
        None => {
            return PatchResult {
                success: false,
                message: "未找到 this.logout= 注入点".into(),
                patched: false,
            }
        }
    };

    let bridge = "/*jzzcg-auth-bridge*/globalThis.__cursorAuthBridge={switchAccount:(at,rt,em,st)=>{this.storeAccessRefreshToken(at,rt);em&&(this.storageService.store(\"cursorAuth/cachedEmail\",em,-1,1),this.storageService.store(\"cursorAuth/cachedSignUpType\",st||\"Auth_0\",-1,1));this.refreshMembership()}},/*jzzcg-auth-bridge-end*/";
    let modified = format!("{}{}{}", &content[..inject_point], bridge, &content[inject_point..]);

    match fs::write(&wb_path, &modified) {
        Ok(_) => {
            // 更新 product.json checksums
            update_product_json_checksum(&wb_path);
            PatchResult {
                success: true,
                message: "workbench patch 成功，已注入 auth bridge".into(),
                patched: true,
            }
        }
        Err(_) => PatchResult {
            success: true,
            message: "workbench 写入失败，已跳过".into(),
            patched: false,
        },
    }
}

// ──────────────────────────── 恢复 ────────────────────────────

/// 恢复 Cursor main.js 备份（移植自 `restoreCursorMainJs()`）。
pub fn restore_cursor_main_js() -> PatchResult {
    let main_js_path = match get_cursor_main_js_path() {
        Some(p) => p,
        None => {
            return PatchResult {
                success: false,
                message: "未找到 Cursor 安装路径".into(),
                patched: false,
            }
        }
    };
    let bak1 = format!("{}.bak", main_js_path.display());
    let bak2 = dirs::home_dir()
        .unwrap_or_default()
        .join(".cursor-backups/main.js.bak");

    let backup_path = if Path::new(&bak1).exists() {
        Some(PathBuf::from(&bak1))
    } else if bak2.exists() {
        Some(bak2)
    } else {
        None
    };

    match backup_path {
        Some(bp) => match fs::copy(&bp, &main_js_path) {
            Ok(_) => PatchResult {
                success: true,
                message: "已恢复备份".into(),
                patched: false,
            },
            Err(e) => PatchResult {
                success: false,
                message: format!("恢复失败: {e}"),
                patched: false,
            },
        },
        None => PatchResult {
            success: false,
            message: "未找到备份文件".into(),
            patched: false,
        },
    }
}

/// 还原 Windows 原始 MachineGuid（从备份文件）（移植自 `restoreOriginalMachineGuid()`）。
pub fn restore_original_machine_guid() -> ResetResult {
    let home = dirs::home_dir().unwrap_or_default();
    let backup_dir = home.join("MachineGuid_Backups");
    if !backup_dir.exists() {
        return ResetResult {
            success: false,
            message: "未找到备份目录".into(),
            old_guid: None,
            new_guid: None,
            backup_file: None,
        };
    }
    let mut backups: Vec<String> = fs::read_dir(&backup_dir)
        .map(|entries| {
            entries
                .flatten()
                .map(|e| e.file_name().to_string_lossy().to_string())
                .filter(|n| n.starts_with("MachineGuid_") && n.ends_with(".txt"))
                .collect()
        })
        .unwrap_or_default();
    backups.sort();
    if backups.is_empty() {
        return ResetResult {
            success: false,
            message: "未找到任何机器码备份文件".into(),
            old_guid: None,
            new_guid: None,
            backup_file: None,
        };
    }
    let original_guid =
        fs::read_to_string(backup_dir.join(&backups[0])).unwrap_or_default().trim().to_string();
    if original_guid.is_empty() {
        return ResetResult {
            success: false,
            message: "备份文件为空".into(),
            old_guid: None,
            new_guid: None,
            backup_file: None,
        };
    }
    let set_result = std::process::Command::new("powershell")
        .args([
            "-Command",
            &format!(
                "Set-ItemProperty -Path 'HKLM:\\SOFTWARE\\Microsoft\\Cryptography' -Name MachineGuid -Value '{original_guid}'"
            ),
        ])
        .output();

    match set_result {
        Ok(_) => {
            let verify = read_current_machine_guid().unwrap_or_default();
            if verify == original_guid {
                ResetResult {
                    success: true,
                    message: format!("已成功恢复原始机器码: {original_guid}"),
                    old_guid: None,
                    new_guid: Some(original_guid),
                    backup_file: None,
                }
            } else {
                ResetResult {
                    success: false,
                    message: "恢复后验证失败".into(),
                    old_guid: None,
                    new_guid: None,
                    backup_file: None,
                }
            }
        }
        Err(e) => ResetResult {
            success: false,
            message: format!("恢复失败: {e}"),
            old_guid: None,
            new_guid: None,
            backup_file: None,
        },
    }
}

/// 获取机器码备份信息（移植自 `getMachineGuidBackupInfo()`）。
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MachineGuidBackupInfo {
    pub success: bool,
    pub backups: Vec<Value>,
    pub has_mac_backup: bool,
}

pub fn get_machine_guid_backup_info() -> MachineGuidBackupInfo {
    let mut backups = Vec::new();
    let home = dirs::home_dir().unwrap_or_default();
    let backup_dir = home.join("MachineGuid_Backups");
    if backup_dir.exists() {
        if let Ok(entries) = fs::read_dir(&backup_dir) {
            let mut files: Vec<String> = entries
                .flatten()
                .map(|e| e.file_name().to_string_lossy().to_string())
                .filter(|n| n.starts_with("MachineGuid_") && n.ends_with(".txt"))
                .collect();
            files.sort();
            for f in files {
                let full_path = backup_dir.join(&f);
                let guid = fs::read_to_string(&full_path)
                    .unwrap_or_default()
                    .trim()
                    .to_string();
                let ts = f
                    .replace("MachineGuid_", "")
                    .replace(".txt", "");
                backups.push(serde_json::json!({
                    "file": f,
                    "timestamp": ts,
                    "guid": guid,
                }));
            }
        }
    }
    let has_mac_backup = if cfg!(target_os = "macos") {
        Path::new("/Applications/Cursor.backup.app").exists()
            || dirs::home_dir()
                .map(|h| h.join(".cursor-backups/main.js.bak").exists())
                .unwrap_or(false)
    } else {
        false
    };
    MachineGuidBackupInfo {
        success: true,
        backups,
        has_mac_backup,
    }
}

// ──────────────────────────── 辅助函数 ────────────────────────────

fn backup_file_if_needed(file_path: &Path, backup_name: &str) {
    let backup_dir = dirs::home_dir()
        .unwrap_or_default()
        .join(".cursor-backups");
    let _ = fs::create_dir_all(&backup_dir);
    let backup_path = backup_dir.join(backup_name);
    if !backup_path.exists() {
        let _ = fs::copy(file_path, &backup_path);
    }
}

fn update_product_json_checksum(wb_path: &Path) {
    let product_json_path = wb_path
        .parent()
        .unwrap()
        .join("../../product.json");
    if !product_json_path.exists() {
        return;
    }
    let Ok(product_data_str) = fs::read_to_string(&product_json_path) else {
        return;
    };
    let Ok(mut product_data): Result<Value, _> = serde_json::from_str(&product_data_str) else {
        return;
    };
    // 计算新 SHA256 hash
    let Ok(wb_content) = fs::read(wb_path) else {
        return;
    };
    use sha2::Sha256;
    let hash = {
        let mut hasher = Sha256::new();
        hasher.update(&wb_content);
        let result = hasher.finalize();
        // base64 encode, trim trailing '='
        let b64 = base64_encode(&result);
        b64.trim_end_matches('=').to_string()
    };
    if let Some(checksums) = product_data.get_mut("checksums") {
        if let Some(obj) = checksums.as_object_mut() {
            obj.insert(
                "vs/workbench/workbench.desktop.main.js".into(),
                serde_json::json!(hash),
            );
            let _ = fs::write(
                &product_json_path,
                serde_json::to_string_pretty(&product_data).unwrap(),
            );
        }
    }
}

fn base64_encode(data: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut result = String::new();
    let mut i = 0;
    while i < data.len() {
        let b0 = data[i] as u32;
        let b1 = if i + 1 < data.len() { data[i + 1] as u32 } else { 0 };
        let b2 = if i + 2 < data.len() { data[i + 2] as u32 } else { 0 };
        let triple = (b0 << 16) | (b1 << 8) | b2;
        result.push(TABLE[((triple >> 18) & 0x3F) as usize] as char);
        result.push(TABLE[((triple >> 12) & 0x3F) as usize] as char);
        if i + 1 < data.len() {
            result.push(TABLE[((triple >> 6) & 0x3F) as usize] as char);
        } else {
            result.push('=');
        }
        if i + 2 < data.len() {
            result.push(TABLE[(triple & 0x3F) as usize] as char);
        } else {
            result.push('=');
        }
        i += 3;
    }
    result
}

fn urlencoding_decode(input: &str) -> String {
    let mut result = String::new();
    let mut chars = input.bytes();
    while let Some(b) = chars.next() {
        if b == b'%' {
            let h = chars.next().unwrap_or(0);
            let l = chars.next().unwrap_or(0);
            let hex = format!("{}{}", h as char, l as char);
            if let Ok(val) = u8::from_str_radix(&hex, 16) {
                result.push(val as char);
            }
        } else if b == b'+' {
            result.push(' ');
        } else {
            result.push(b as char);
        }
    }
    result
}

fn now_ts_string() -> String {
    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    format!("{ts}")
}
