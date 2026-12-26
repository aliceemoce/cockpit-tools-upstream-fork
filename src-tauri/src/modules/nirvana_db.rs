//! SQLCipher V4 数据库加密/解密模块 — 移植自 sqlcipher_restored.js (677 行)。
//!
//! 功能:
//! 1. 使用 AES-256-CBC 对 SQLite 数据库文件进行逐页加密/解密
//! 2. 密钥通过 PBKDF2 从 XOR 处理的 Base64 密钥材料派生
//! 3. 每页 4096 字节，含 HMAC-SHA512 完整性校验
//! 4. 提供用户数据替换功能（换号时替换 user_id）
//!
//! 密钥派生链:
//!   BASE64_KEY → XOR(111) → masterKey
//!   masterKey + SALT → PBKDF2-SHA256(100000轮) → encryptionKey (32 bytes)
//!   encryptionKey + userId(XOR 58) → PBKDF2-SHA512(2轮) → hmacKey (32 bytes)

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::Path;

use aes::cipher::{BlockDecryptMut, BlockEncryptMut, KeyIvInit};
use hmac::{Hmac, Mac};
use rusqlite::Connection;
use sha2::{Digest, Sha256, Sha512};

type Aes256CbcEnc = cbc::Encryptor<aes::Aes256>;
type Aes256CbcDec = cbc::Decryptor<aes::Aes256>;

// ──────────────────────────── 常量 ────────────────────────────

/// Base64 编码的原始密钥材料 (32 bytes 解码后)。
const BASE64_KEY: &str = "XiweLgQBDhYtFh9dPhUWATsMBCcoFT0AAlY=";

/// XOR 常量。
const XOR_CONSTANT: u8 = 111;

/// PBKDF2 盐值 (16 bytes)。
const PBKDF2_SALT: [u8; 16] = [
    0x12, 0x34, 0x56, 0x78, 0x9a, 0xbc, 0xde, 0xf0, 0x11, 0x22, 0x33, 0x44, 0x55, 0x66, 0x77,
    0x88,
];

/// PBKDF2 迭代次数。
const PBKDF2_ITERATIONS: u32 = 100000;

/// 加密页面大小 (字节)。
const PAGE_SIZE: usize = 4096;

/// HMAC 摘要占用空间 (字节)。
const HMAC_SIZE: usize = 80;

/// IV 大小 (字节)。
const IV_SIZE: usize = 16;

/// 每页有效载荷大小。
const PAYLOAD_SIZE: usize = PAGE_SIZE - HMAC_SIZE; // 4000

/// 需要替换 user_id 的表和列。
const USER_ID_TABLES: &[(&str, &str)] = &[
    ("project", "user_id"),
    ("model_config_cache", "user_id"),
    ("user_configuration", "user_id"),
    ("core_memory", "user_id"),
    ("agent", "user_id"),
    ("agent", "enterprise_user_id"),
    ("server_history_info", "user_id"),
];

// ──────────────────────────── 密钥派生 ────────────────────────────

/// 从 XOR 混淆的 Base64 密钥材料恢复主密钥（移植自 `deriveMasterKey()`）。
fn derive_master_key() -> [u8; 32] {
    let raw_key = base64_decode_simple(BASE64_KEY).unwrap();
    let mut result = [0u8; 32];
    for (i, &byte) in raw_key.iter().enumerate() {
        if i < 32 {
            result[i] = byte ^ XOR_CONSTANT;
        }
    }
    result
}

/// 获取 AES-256-CBC 加密密钥（移植自 `getEncryptionKey()`）。
fn get_encryption_key() -> [u8; 32] {
    let master_key = derive_master_key();
    let mut enc_key = [0u8; 32];
    pbkdf2::pbkdf2_hmac::<Sha256>(&master_key, &PBKDF2_SALT, PBKDF2_ITERATIONS, &mut enc_key);
    enc_key
}

/// 根据 userId 派生 HMAC 密钥（移植自 `deriveHmacKey()`）。
fn derive_hmac_key(enc_key: &[u8; 32], user_id: &[u8]) -> [u8; 32] {
    let derived_salt: Vec<u8> = user_id.iter().map(|&b| b ^ 58).collect();
    let mut hmac_key = [0u8; 32];
    pbkdf2::pbkdf2_hmac::<Sha512>(enc_key, &derived_salt, 2, &mut hmac_key);
    hmac_key
}

// ──────────────────────────── 解密 ────────────────────────────

/// 解密 SQLCipher V4 加密的数据库文件（移植自 `decryptDatabase()`）。
fn decrypt_database(encrypted_db_path: &Path, output_plain_path: &Path) -> Result<usize, String> {
    let file_buffer = fs::read(encrypted_db_path)
        .map_err(|e| format!("读取加密文件失败: {e}"))?;

    if file_buffer.is_empty() || file_buffer.len() % PAGE_SIZE != 0 {
        return Err(format!(
            "db 文件大小异常: {} 不是 {PAGE_SIZE} 倍数",
            file_buffer.len()
        ));
    }

    let total_pages = file_buffer.len() / PAGE_SIZE;
    let mut output_buffer = vec![0u8; file_buffer.len()];
    let enc_key = get_encryption_key();

    for page_no in 1..=total_pages {
        let page_offset = (page_no - 1) * PAGE_SIZE;
        let skip_header = if page_no == 1 { 16 } else { 0 };

        let ciphertext = &file_buffer[page_offset + skip_header..page_offset + PAYLOAD_SIZE];
        let iv = &file_buffer[page_offset + PAYLOAD_SIZE..page_offset + PAYLOAD_SIZE + IV_SIZE];

        let mut plaintext = ciphertext.to_vec();
        let dec = Aes256CbcDec::new_from_slices(&enc_key, iv)
            .map_err(|e| format!("创建解密器失败: {e}"))?;
        let decrypted = dec
            .decrypt_padded_mut::<cipher::block_padding::NoPadding>(&mut plaintext)
            .map_err(|e| format!("解密页 {page_no} 失败: {e}"))?;

        if page_no == 1 {
            // 首页: 先写入 SQLite 文件头
            let header = b"SQLite format 3\0";
            output_buffer[page_offset..page_offset + 16].copy_from_slice(header);
            output_buffer[page_offset + 16..page_offset + 16 + decrypted.len()]
                .copy_from_slice(decrypted);
        } else {
            output_buffer[page_offset..page_offset + decrypted.len()].copy_from_slice(decrypted);
        }
    }

    fs::write(output_plain_path, &output_buffer)
        .map_err(|e| format!("写入明文文件失败: {e}"))?;
    Ok(total_pages)
}

// ──────────────────────────── 加密 ────────────────────────────

/// 加密明文数据库文件为 SQLCipher V4 格式（移植自 `encryptDatabase()`）。
fn encrypt_database(
    plain_db_path: &Path,
    output_enc_path: &Path,
    user_id: &[u8],
) -> Result<usize, String> {
    let file_buffer =
        fs::read(plain_db_path).map_err(|e| format!("读取明文文件失败: {e}"))?;

    if file_buffer.len() % PAGE_SIZE != 0 {
        return Err(format!("plain db 大小异常: {}", file_buffer.len()));
    }
    if user_id.len() != 16 {
        return Err(format!("salt 长度必须 16, 实际 {}", user_id.len()));
    }

    let total_pages = file_buffer.len() / PAGE_SIZE;
    let mut output_buffer = vec![0u8; file_buffer.len()];
    let enc_key = get_encryption_key();
    let hmac_key = derive_hmac_key(&enc_key, user_id);

    let mut rng = rand::thread_rng();

    for page_no in 1..=total_pages {
        let page_offset = (page_no - 1) * PAGE_SIZE;

        let plaintext = if page_no == 1 {
            &file_buffer[page_offset + 16..page_offset + PAYLOAD_SIZE]
        } else {
            &file_buffer[page_offset..page_offset + PAYLOAD_SIZE]
        };

        // 生成随机 IV
        let mut iv = [0u8; IV_SIZE];
        rand::Rng::fill(&mut rng, &mut iv);

        // AES-256-CBC 加密
        let mut ciphertext = plaintext.to_vec();
        let enc = Aes256CbcEnc::new_from_slices(&enc_key, &iv)
            .map_err(|e| format!("创建加密器失败: {e}"))?;
        let encrypted = enc
            .encrypt_padded_mut::<cipher::block_padding::NoPadding>(&mut ciphertext, plaintext.len())
            .map_err(|e| format!("加密页 {page_no} 失败: {e}"))?;

        // 写入加密数据
        if page_no == 1 {
            output_buffer[page_offset..page_offset + 16].copy_from_slice(user_id);
            output_buffer[page_offset + 16..page_offset + 16 + encrypted.len()]
                .copy_from_slice(encrypted);
        } else {
            output_buffer[page_offset..page_offset + encrypted.len()].copy_from_slice(encrypted);
        }

        // 写入 IV
        output_buffer[page_offset + PAYLOAD_SIZE..page_offset + PAYLOAD_SIZE + IV_SIZE]
            .copy_from_slice(&iv);

        // 计算 HMAC: SHA512(ciphertext + iv + pageNo_LE32)
        let mut page_no_buf = [0u8; 4];
        page_no_buf.copy_from_slice(&(page_no as u32).to_le_bytes());

        let mut mac =
            Hmac::<Sha512>::new_from_slice(&hmac_key).map_err(|e| format!("HMAC 创建失败: {e}"))?;
        mac.update(encrypted);
        mac.update(&iv);
        mac.update(&page_no_buf);
        let hmac_digest = mac.finalize().into_bytes();

        output_buffer[page_offset + PAYLOAD_SIZE + IV_SIZE
            ..page_offset + PAYLOAD_SIZE + IV_SIZE + HMAC_SIZE]
            .copy_from_slice(&hmac_digest);
    }

    fs::write(output_enc_path, &output_buffer)
        .map_err(|e| format!("写入加密文件失败: {e}"))?;
    Ok(total_pages)
}

// ──────────────────────────── 用户数据替换 ────────────────────────────

/// 替换统计。
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct ReplaceStats {
    pub project_merged: u32,
    pub session_redirected: u32,
    pub sessions_remounted: u32,
    pub server_history_deleted: u32,
    pub server_task_cleared: u32,
    pub failed_4015_turns_cleared: u32,
    pub extra: HashMap<String, String>,
}

/// 在明文数据库中替换用户 ID（移植自 `replaceUserData()`）。
fn replace_user_data(db_path: &Path, new_user_id: &str) -> Result<ReplaceStats, String> {
    let conn = Connection::open(db_path).map_err(|e| format!("打开数据库失败: {e}"))?;
    let mut stats = ReplaceStats {
        project_merged: 0,
        session_redirected: 0,
        sessions_remounted: 0,
        server_history_deleted: 0,
        server_task_cleared: 0,
        failed_4015_turns_cleared: 0,
        extra: HashMap::new(),
    };

    // Step 1: 合并重复 project
    let projects: Vec<(String, String, String)> = conn
        .prepare("SELECT project_id, user_id, absolute_path FROM project")
        .map_err(|e| format!("查询 project 失败: {e}"))?
        .query_map([], |row| {
            Ok((row.get(0)?, row.get(1)?, row.get(2)?))
        })
        .map_err(|e| format!("映射 project 失败: {e}"))?
        .filter_map(|r| r.ok())
        .collect();

    let mut path_groups: HashMap<String, Vec<(String, String)>> = HashMap::new();
    for (project_id, user_id, absolute_path) in &projects {
        if !absolute_path.is_empty() {
            path_groups
                .entry(absolute_path.clone())
                .or_default()
                .push((project_id.clone(), user_id.clone()));
        }
    }

    let mut new_session_ids = Vec::new();
    let mut used_ids: HashSet<String> = HashSet::new();

    for (_path, group) in &path_groups {
        if group.len() <= 1 {
            continue;
        }
        let keeper = group
            .iter()
            .find(|(_, uid)| uid == new_user_id)
            .or(group.first())
            .unwrap();
        for (dup_pid, _) in group.iter().filter(|(pid, _)| pid != &keeper.0) {
            // 转移 session
            let changes = conn
                .execute(
                    "UPDATE chat_session SET project_id = ?1 WHERE project_id = ?2",
                    rusqlite::params![keeper.0, dup_pid],
                )
                .unwrap_or(0);
            stats.session_redirected += changes as u32;

            // 删除重复 project
            let _ = conn.execute("DELETE FROM project WHERE project_id = ?1", rusqlite::params![dup_pid]);
            stats.project_merged += 1;
        }
    }

    // Step 2: 更新所有表的 user_id
    for (table_name, column_name) in USER_ID_TABLES {
        if *table_name == "project" {
            let changes = conn
                .execute(
                    "UPDATE project SET user_id = ?1 WHERE user_id IS NOT NULL AND user_id != '' AND user_id != ?1",
                    rusqlite::params![new_user_id],
                )
                .unwrap_or(0);
            stats.extra.insert(format!("{table_name}.{column_name}"), format!("updated={changes}"));
            continue;
        }

        // 检查表是否存在
        let exists: bool = conn
            .query_row(
                "SELECT 1 FROM sqlite_master WHERE type='table' AND name=?1",
                rusqlite::params![table_name],
                |_| Ok(true),
            )
            .unwrap_or(false);
        if !exists {
            continue;
        }

        let deleted = conn
            .execute(
                &format!("DELETE FROM `{table_name}` WHERE `{column_name}` = ?1"),
                rusqlite::params![new_user_id],
            )
            .unwrap_or(0);
        let updated = conn
            .execute(
                &format!(
                    "UPDATE `{table_name}` SET `{column_name}` = ?1 WHERE `{column_name}` IS NOT NULL AND `{column_name}` != '' AND `{column_name}` != ?1"
                ),
                rusqlite::params![new_user_id],
            )
            .unwrap_or(0);

        if deleted == 0 && updated == 0 {
            stats.extra.insert(format!("{table_name}.{column_name}"), "no_change".into());
        } else {
            stats.extra.insert(
                format!("{table_name}.{column_name}"),
                format!("deleted={deleted} updated={updated}"),
            );
        }
    }

    // Step 3: 重定向 session
    remount_sessions(&conn, &mut stats, &mut used_ids, &mut new_session_ids);

    Ok(stats)
}

/// 重定向所有 session 关联（移植自 `remountSessions()`）。
fn remount_sessions(
    conn: &Connection,
    stats: &mut ReplaceStats,
    used_ids: &mut HashSet<String>,
    new_session_ids: &mut Vec<String>,
) {
    // 检查 chat_session 表是否存在
    let exists: bool = conn
        .query_row(
            "SELECT 1 FROM sqlite_master WHERE type='table' AND name='chat_session'",
            [],
            |_| Ok(true),
        )
        .unwrap_or(false);
    if !exists {
        return;
    }

    let sessions: Vec<String> = conn
        .prepare("SELECT session_id FROM chat_session WHERE session_id IS NOT NULL AND session_id != ''")
        .map(|mut stmt| {
            stmt.query_map([], |row| row.get(0))
                .unwrap()
                .filter_map(|r| r.ok())
                .collect()
        })
        .unwrap_or_default();

    if sessions.is_empty() {
        return;
    }

    for sid in &used_ids.clone() {
        used_ids.insert(sid.clone());
    }
    for s in &sessions {
        used_ids.insert(s.clone());
    }

    for old_session_id in &sessions {
        let new_session_id = generate_unique_id(used_ids);
        new_session_ids.push(new_session_id.clone());

        // 获取所有表和 TEXT 列
        let tables: Vec<String> = conn
            .prepare("SELECT name FROM sqlite_master WHERE type='table'")
            .map(|mut stmt| {
                stmt.query_map([], |row| row.get(0))
                    .unwrap()
                    .filter_map(|r| r.ok())
                    .collect()
            })
            .unwrap_or_default();

        for table_name in &tables {
            let text_cols = get_text_columns(conn, table_name);
            for col_name in &text_cols {
                let _ = conn.execute(
                    &format!(
                        "UPDATE `{table_name}` SET `{col_name}` = REPLACE(`{col_name}`, ?1, ?2) WHERE `{col_name}` LIKE ?3"
                    ),
                    rusqlite::params![old_session_id, new_session_id, format!("%{old_session_id}%")],
                );
            }
        }
        stats.sessions_remounted += 1;
    }

    // 清理 server_history_info
    if !new_session_ids.is_empty() {
        let exists: bool = conn
            .query_row(
                "SELECT 1 FROM sqlite_master WHERE type='table' AND name='server_history_info'",
                [],
                |_| Ok(true),
            )
            .unwrap_or(false);
        if exists {
            for new_id in new_session_ids.iter() {
                let changes = conn
                    .execute(
                        "DELETE FROM server_history_info WHERE conversation_id = ?1",
                        rusqlite::params![new_id],
                    )
                    .unwrap_or(0);
                stats.server_history_deleted += changes as u32;
            }
        }

        // 清理 task 表
        let exists: bool = conn
            .query_row(
                "SELECT 1 FROM sqlite_master WHERE type='table' AND name='task'",
                [],
                |_| Ok(true),
            )
            .unwrap_or(false);
        if exists {
            for new_id in new_session_ids.iter() {
                let changes = conn
                    .execute(
                        "UPDATE task SET server_task_id = NULL WHERE session_id = ?1 AND server_task_id IS NOT NULL",
                        rusqlite::params![new_id],
                    )
                    .unwrap_or(0);
                stats.server_task_cleared += changes as u32;
            }
        }

        // 修复 chat_turn 中 4015 错误
        let exists: bool = conn
            .query_row(
                "SELECT 1 FROM sqlite_master WHERE type='table' AND name='chat_turn'",
                [],
                |_| Ok(true),
            )
            .unwrap_or(false);
        if exists {
            for new_id in new_session_ids.iter() {
                let changes = conn
                    .execute(
                        "UPDATE chat_turn SET turn_status = 'completed', error_message = '' WHERE session_id = ?1 AND turn_status = 'failed' AND error_message LIKE '%4015%'",
                        rusqlite::params![new_id],
                    )
                    .unwrap_or(0);
                stats.failed_4015_turns_cleared += changes as u32;
            }
        }
    }
}

fn get_text_columns(conn: &Connection, table_name: &str) -> Vec<String> {
    conn.prepare(&format!("PRAGMA table_info(`{table_name}`)"))
        .map(|mut stmt| {
            stmt.query_map([], |row| {
                let col_name: String = row.get(1)?;
                let col_type: String = row.get(2)?;
                Ok((col_name, col_type))
            })
            .unwrap()
            .filter_map(|r| r.ok())
            .filter(|(_, t)| {
                let upper = t.to_uppercase();
                upper.contains("TEXT") || upper.contains("CHAR") || upper.contains("CLOB")
            })
            .map(|(name, _)| name)
            .collect()
        })
        .unwrap_or_default()
}

fn generate_unique_id(existing: &mut HashSet<String>) -> String {
    use rand::Rng;
    let mut rng = rand::thread_rng();
    loop {
        let bytes: [u8; 12] = rng.gen();
        let id = bytes.iter().map(|b| format!("{b:02x}")).collect::<String>();
        if existing.insert(id.clone()) {
            return id;
        }
    }
}

// ──────────────────────────── 主入口 ────────────────────────────

/// 数据库换号结果。
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SwapResult {
    pub ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stats: Option<ReplaceStats>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pages: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// 完整的数据库换号流程（移植自 `swapDbAndReplaceUser()`）。
///
/// 1. 读取加密数据库的前 16 字节 (原始 SQLite 头 / userId)
/// 2. 解密整个数据库 → 临时明文文件
/// 3. 在明文中替换用户数据
/// 4. 重新加密 → 覆盖原文件
/// 5. 清理临时文件
pub fn swap_db_and_replace_user(enc_db_path: &str, new_user_id: &str) -> SwapResult {
    let db_path = Path::new(enc_db_path);
    if !db_path.exists() {
        return SwapResult {
            ok: false,
            stats: None,
            pages: None,
            error: Some(format!("db 不存在: {enc_db_path}")),
        };
    }

    let temp_plain_path = db_path.with_extension("db.plain.tmp");

    // 保存原始文件头
    let original_header = match fs::read(db_path) {
        Ok(buf) if buf.len() >= 16 => buf[..16].to_vec(),
        _ => {
            return SwapResult {
                ok: false,
                stats: None,
                pages: None,
                error: Some("读取文件头失败".into()),
            }
        }
    };

    // Step 1: 解密
    let decrypted_pages = match decrypt_database(db_path, &temp_plain_path) {
        Ok(n) => n,
        Err(e) => {
            let _ = fs::remove_file(&temp_plain_path);
            return SwapResult {
                ok: false,
                stats: None,
                pages: None,
                error: Some(e),
            };
        }
    };

    // Step 2: 替换用户数据
    let replace_stats = match replace_user_data(&temp_plain_path, new_user_id) {
        Ok(s) => s,
        Err(e) => {
            let _ = fs::remove_file(&temp_plain_path);
            return SwapResult {
                ok: false,
                stats: None,
                pages: None,
                error: Some(e),
            };
        }
    };

    // Step 3: 重新加密
    let encrypted_pages = match encrypt_database(&temp_plain_path, db_path, &original_header) {
        Ok(n) => n,
        Err(e) => {
            let _ = fs::remove_file(&temp_plain_path);
            return SwapResult {
                ok: false,
                stats: None,
                pages: None,
                error: Some(e),
            };
        }
    };

    // 清理临时文件
    let _ = fs::remove_file(&temp_plain_path);

    if decrypted_pages != encrypted_pages {
        return SwapResult {
            ok: false,
            stats: None,
            pages: None,
            error: Some(format!(
                "pages 不一致 dec={decrypted_pages} enc={encrypted_pages}"
            )),
        };
    }

    SwapResult {
        ok: true,
        stats: Some(replace_stats),
        pages: Some(encrypted_pages),
        error: None,
    }
}

// ──────────────────────────── 辅助函数 ────────────────────────────

fn base64_decode_simple(input: &str) -> Option<Vec<u8>> {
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
