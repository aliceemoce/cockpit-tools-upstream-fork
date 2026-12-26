/**
 * SQLCipher V4 数据库加密/解密模块
 *
 * 移植自: sqlcipher_restored.js (677 行)
 *
 * 功能:
 *   1. AES-256-CBC 逐页加密/解密 SQLite 数据库文件
 *   2. PBKDF2 密钥派生 (SHA-256 加密密钥 + SHA-512 HMAC 密钥)
 *   3. 每页 4096 字节: [密文 4000] [IV 16] [HMAC 80]
 *   4. 用户数据替换 (换号时替换 user_id)
 *   5. Session 重定向 (随机化 session_id 解除与原用户关联)
 */

use aes::cipher::{BlockDecryptMut, BlockEncryptMut, KeyIvInit};
use hmac::{Hmac, Mac};
use pbkdf2::pbkdf2_hmac;
use rusqlite::Connection;
use sha2::{Digest, Sha256, Sha512};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

type Aes256CbcEnc = cbc::Encryptor<aes::Aes256>;
type Aes256CbcDec = cbc::Decryptor<aes::Aes256>;

// ============================================================================
// 常量定义
// ============================================================================

/// Base64 编码的原始密钥材料 (32 bytes 解码后)
const BASE64_KEY: &str = "XiweLgQBDhY+HB0JJ1YtFh9dPhUWATsMBCcoFT0AAlY=";

/// XOR 常量，用于对 Base64 解码后的密钥进行二次混淆
const XOR_CONSTANT: u8 = 111;

/// PBKDF2 盐值 (16 bytes)
const PBKDF2_SALT: &[u8] = &[
    0x12, 0x34, 0x56, 0x78, 0x9a, 0xbc, 0xde, 0xf0, 0x11, 0x22, 0x33, 0x44, 0x55, 0x66, 0x77,
    0x88,
];

/// PBKDF2 迭代次数
const PBKDF2_ITERATIONS: u32 = 100_000;

/// 加密页面大小 (字节)
const PAGE_SIZE: usize = 4096;

/// HMAC 摘要占用空间 (字节) — SHA-512 = 64 bytes + 16 bytes 填充
const HMAC_SIZE: usize = 80;

/// IV (初始化向量) 大小 (字节) — AES-CBC 固定 16 bytes
const IV_SIZE: usize = 16;

/// 每页有效载荷大小 = PAGE_SIZE - HMAC_SIZE = 4000 bytes
const PAYLOAD_SIZE: usize = PAGE_SIZE - HMAC_SIZE;

/// SQLite 文件头魔数
const SQLITE_HEADER: &[u8; 16] = b"SQLite format 3\0";

/// HMAC 密钥派生用 XOR 常量
const USER_ID_XOR: u8 = 58;

// ============================================================================
// 需要替换 user_id 的表和列映射
// ============================================================================

const USER_ID_TABLES: &[(&str, &str)] = &[
    ("project", "user_id"),
    ("model_config_cache", "user_id"),
    ("user_configuration", "user_id"),
    ("core_memory", "user_id"),
    ("agent", "user_id"),
    ("agent", "enterprise_user_id"),
    ("server_history_info", "user_id"),
];

// ============================================================================
// 密钥派生函数
// ============================================================================

/// 从 XOR 混淆的 Base64 密钥材料恢复主密钥
///
/// 过程:
///   1. Base64 解码 BASE64_KEY → 32 bytes raw key
///   2. 每个字节 XOR 111 → 还原真实主密钥
fn derive_master_key() -> Vec<u8> {
    use base64::Engine;
    let raw_key = base64::engine::general_purpose::STANDARD
        .decode(BASE64_KEY)
        .expect("BASE64_KEY 解码失败");
    raw_key.iter().map(|&b| b ^ XOR_CONSTANT).collect()
}

/// 获取 AES-256-CBC 加密密钥
///
/// 使用 PBKDF2-SHA256 从主密钥派生:
///   PBKDF2(masterKey, SALT, 100000 iterations, 32 bytes, SHA-256)
fn get_encryption_key() -> Vec<u8> {
    let master_key = derive_master_key();
    let mut encryption_key = vec![0u8; 32];
    pbkdf2_hmac::<Sha256>(&master_key, PBKDF2_SALT, PBKDF2_ITERATIONS, &mut encryption_key);
    encryption_key
}

/// 根据 userId 派生 HMAC 密钥 (用于页面完整性校验)
///
/// 过程:
///   1. userId 每个字节 XOR 58 → 派生盐
///   2. PBKDF2-SHA512(encryptionKey, derivedSalt, 2 iterations, 32 bytes)
fn derive_hmac_key(user_id: &[u8]) -> Vec<u8> {
    let derived_salt: Vec<u8> = user_id.iter().map(|&b| b ^ USER_ID_XOR).collect();
    let encryption_key = get_encryption_key();
    let mut hmac_key = vec![0u8; 32];
    pbkdf2_hmac::<Sha512>(&encryption_key, &derived_salt, 2, &mut hmac_key);
    hmac_key
}

// ============================================================================
// 解密函数
// ============================================================================

/// 解密 SQLCipher V4 加密的数据库文件
///
/// 逐页解密过程 (页码从 1 开始):
///   1. 计算页偏移: offset = (pageNo - 1) * 4096
///   2. 首页跳过前 16 字节 SQLite 文件头
///   3. 读取密文 (4000 bytes) + IV (16 bytes)
///   4. AES-256-CBC 解密 (无填充)
///   5. 首页恢复 SQLite magic: "SQLite format 3\0"
pub fn decrypt_database(encrypted_db_path: &Path, output_plain_path: &Path) -> Result<usize, String> {
    let file_buffer = fs::read(encrypted_db_path)
        .map_err(|e| format!("读取加密数据库失败: {}", e))?;

    if file_buffer.is_empty() || file_buffer.len() % PAGE_SIZE != 0 {
        return Err(format!(
            "db 文件大小异常: {} 不是 {} 倍数",
            file_buffer.len(),
            PAGE_SIZE
        ));
    }

    let total_pages = file_buffer.len() / PAGE_SIZE;
    let mut output_buffer = vec![0u8; file_buffer.len()];
    let encryption_key = get_encryption_key();

    for page_no in 1..=total_pages {
        let page_offset = (page_no - 1) * PAGE_SIZE;
        let skip_header = if page_no == 1 { 16 } else { 0 };

        let ciphertext_start = page_offset + skip_header;
        let ciphertext_end = page_offset + PAYLOAD_SIZE;
        let iv_start = ciphertext_end;
        let iv_end = iv_start + IV_SIZE;

        let ciphertext = &file_buffer[ciphertext_start..ciphertext_end];
        let iv = &file_buffer[iv_start..iv_end];

        let mut plaintext = ciphertext.to_vec();
        let dec = Aes256CbcDec::new_from_slices(&encryption_key, iv)
            .map_err(|e| format!("AES 解密初始化失败: {}", e))?;
        let decrypted = dec
            .decrypt_padded_mut::<cipher::block_padding::NoPadding>(&mut plaintext)
            .map_err(|e| format!("AES 解密失败: {}", e))?;

        if page_no == 1 {
            output_buffer[page_offset..page_offset + 16].copy_from_slice(SQLITE_HEADER);
            output_buffer[page_offset + 16..page_offset + 16 + decrypted.len()]
                .copy_from_slice(decrypted);
        } else {
            output_buffer[page_offset..page_offset + decrypted.len()]
                .copy_from_slice(decrypted);
        }
    }

    fs::write(output_plain_path, &output_buffer)
        .map_err(|e| format!("写入明文数据库失败: {}", e))?;
    Ok(total_pages)
}

// ============================================================================
// 加密函数
// ============================================================================

/// 加密明文数据库文件为 SQLCipher V4 格式
///
/// 逐页加密过程 (页码从 1 开始):
///   1. 提取明文数据 (首页跳过 16 字节 SQLite 头)
///   2. 生成随机 IV (16 bytes)
///   3. AES-256-CBC 加密 (无填充)
///   4. 计算 HMAC-SHA512(ciphertext + iv + pageNo_LE32)
///   5. 写入: [密文(4000)] [IV(16)] [HMAC(80)]
///   6. 首页: 在密文位置写入原始 SQLite 文件头 (16 bytes)
pub fn encrypt_database(
    plain_db_path: &Path,
    output_enc_path: &Path,
    user_id: &[u8],
) -> Result<usize, String> {
    let file_buffer = fs::read(plain_db_path)
        .map_err(|e| format!("读取明文数据库失败: {}", e))?;

    if file_buffer.len() % PAGE_SIZE != 0 {
        return Err(format!("plain db 大小异常: {}", file_buffer.len()));
    }
    if user_id.len() != 16 {
        return Err(format!("salt 长度必须 16, 实际 {}", user_id.len()));
    }

    let total_pages = file_buffer.len() / PAGE_SIZE;
    let mut output_buffer = vec![0u8; file_buffer.len()];
    let encryption_key = get_encryption_key();
    let hmac_key = derive_hmac_key(user_id);

    for page_no in 1..=total_pages {
        let page_offset = (page_no - 1) * PAGE_SIZE;

        let plaintext = if page_no == 1 {
            &file_buffer[page_offset + 16..page_offset + PAYLOAD_SIZE]
        } else {
            &file_buffer[page_offset..page_offset + PAYLOAD_SIZE]
        };

        if plaintext.len() % 16 != 0 {
            return Err(format!(
                "page {} pt 长度 {} 不对齐",
                page_no,
                plaintext.len()
            ));
        }

        // 生成随机 IV 并加密
        let iv: [u8; IV_SIZE] = rand::random();
        let mut ciphertext = plaintext.to_vec();
        let enc = Aes256CbcEnc::new_from_slices(&encryption_key, &iv)
            .map_err(|e| format!("AES 加密初始化失败: {}", e))?;
        let encrypted = enc
            .encrypt_padded_mut::<cipher::block_padding::NoPadding>(
                &mut ciphertext,
                plaintext.len(),
            )
            .map_err(|e| format!("AES 加密失败: {}", e))?;

        // 计算 HMAC: SHA512(ciphertext + iv + pageNo作为4字节LE)
        let page_no_bytes = (page_no as u32).to_le_bytes();
        let mut hmac = Hmac::<Sha512>::new_from_slice(&hmac_key)
            .map_err(|e| format!("HMAC 初始化失败: {}", e))?;
        hmac.update(encrypted);
        hmac.update(&iv);
        hmac.update(&page_no_bytes);
        let hmac_digest = hmac.finalize().into_bytes();

        // 写入加密数据到输出缓冲区
        if page_no == 1 {
            output_buffer[page_offset..page_offset + 16].copy_from_slice(user_id);
            output_buffer[page_offset + 16..page_offset + 16 + encrypted.len()]
                .copy_from_slice(encrypted);
        } else {
            output_buffer[page_offset..page_offset + encrypted.len()].copy_from_slice(encrypted);
        }

        // 写入 IV 和 HMAC
        let iv_offset = page_offset + PAYLOAD_SIZE;
        output_buffer[iv_offset..iv_offset + IV_SIZE].copy_from_slice(&iv);
        let hmac_offset = iv_offset + IV_SIZE;
        output_buffer[hmac_offset..hmac_offset + HMAC_SIZE]
            .copy_from_slice(&hmac_digest[..HMAC_SIZE]);
    }

    fs::write(output_enc_path, &output_buffer)
        .map_err(|e| format!("写入加密数据库失败: {}", e))?;
    Ok(total_pages)
}

// ============================================================================
// SQL 辅助函数
// ============================================================================

/// 转义 SQL 标识符 (防止 SQL 注入)
fn escape_sql_identifier(identifier: &str) -> String {
    format!("`{}`", identifier.replace('`', "``"))
}

/// 检查数据库中是否存在指定表
fn table_exists(conn: &Connection, table_name: &str) -> bool {
    conn.query_row(
        "SELECT 1 FROM sqlite_master WHERE type='table' AND name=?1",
        [table_name],
        |row| row.get::<_, i32>(0),
    )
    .is_ok()
}

/// 生成唯一的随机 ID (24 字符 hex)
fn generate_unique_id(existing_ids: &mut HashSet<String>) -> String {
    loop {
        let bytes: [u8; 12] = rand::random();
        let id = bytes.iter().map(|b| format!("{:02x}", b)).collect::<String>();
        if existing_ids.insert(id.clone()) {
            return id;
        }
    }
}

/// 获取表中所有 TEXT 类型的列名
fn get_text_columns(conn: &Connection, table_name: &str) -> Vec<String> {
    let escaped = escape_sql_identifier(table_name);
    let query = format!("PRAGMA table_info({})", escaped);
    let mut columns = Vec::new();
    if let Ok(mut stmt) = conn.prepare(&query) {
        if let Ok(rows) = stmt.query_map([], |row| {
            let col_name: String = row.get(1)?;
            let col_type: String = row.get(2).unwrap_or_default();
            Ok((col_name, col_type))
        }) {
            for row in rows.flatten() {
                let (name, col_type) = row;
                if col_type.to_uppercase().contains("TEXT")
                    || col_type.to_uppercase().contains("CHAR")
                    || col_type.to_uppercase().contains("CLOB")
                {
                    columns.push(name);
                }
            }
        }
    }
    columns
}

// ============================================================================
// Session 重定向 — 核心换号逻辑
// ============================================================================

/// 重定向操作统计
#[derive(Debug, Default, Clone)]
pub struct RemountStats {
    pub sessions_remounted: usize,
    pub server_history_deleted: usize,
    pub server_task_cleared: usize,
    pub failed_4015_turns_cleared: usize,
}

/// 重定向所有 session 关联: 将旧 session_id 替换为新的随机 ID
pub fn remount_sessions(conn: &Connection, stats: &mut RemountStats) -> Result<(), String> {
    if !table_exists(conn, "chat_session") {
        return Ok(());
    }

    let mut stmt = conn
        .prepare("SELECT session_id FROM chat_session WHERE session_id IS NOT NULL AND session_id != ''")
        .map_err(|e| format!("查询 chat_session 失败: {}", e))?;
    let sessions: Vec<String> = stmt
        .query_map([], |row| row.get(0))
        .map_err(|e| format!("遍历 session 失败: {}", e))?
        .filter_map(|r| r.ok())
        .collect();

    if sessions.is_empty() {
        return Ok(());
    }

    // 获取所有表及其 TEXT 列
    let mut table_stmt = conn
        .prepare("SELECT name FROM sqlite_master WHERE type='table'")
        .map_err(|e| format!("查询表列表失败: {}", e))?;
    let all_tables: Vec<(String, Vec<String>)> = table_stmt
        .query_map([], |row| row.get(0))
        .map_err(|e| format!("遍历表失败: {}", e))?
        .filter_map(|r| r.ok())
        .map(|name: String| (name.clone(), get_text_columns(conn, &name)))
        .collect();

    let mut used_ids: HashSet<String> = sessions.iter().cloned().collect();
    let mut new_session_ids: Vec<String> = Vec::new();

    for old_session_id in &sessions {
        let new_session_id = generate_unique_id(&mut used_ids);
        new_session_ids.push(new_session_id.clone());

        // 在所有 TEXT 列中替换旧 ID 为新 ID
        for (table_name, text_columns) in &all_tables {
            let escaped_table = escape_sql_identifier(table_name);
            for col_name in text_columns {
                let escaped_col = escape_sql_identifier(col_name);
                let update_sql = format!(
                    "UPDATE {} SET {} = REPLACE({}, ?1, ?2) WHERE {} LIKE ?3",
                    escaped_table, escaped_col, escaped_col, escaped_col
                );
                let pattern = format!("%{}%", old_session_id);
                let _ = conn.execute(&update_sql, rusqlite::params![old_session_id, &new_session_id, &pattern]);
            }
        }
        stats.sessions_remounted += 1;
    }

    // 清理 server_history_info
    if !new_session_ids.is_empty() {
        if table_exists(conn, "server_history_info") {
            for new_id in &new_session_ids {
                let changes = conn
                    .execute(
                        "DELETE FROM server_history_info WHERE conversation_id = ?1",
                        [new_id],
                    )
                    .unwrap_or(0);
                stats.server_history_deleted += changes;
            }
        }

        // 清理 task 表中的 server_task_id
        if table_exists(conn, "task") {
            for new_id in &new_session_ids {
                let changes = conn
                    .execute(
                        "UPDATE task SET server_task_id = NULL WHERE session_id = ?1 AND server_task_id IS NOT NULL",
                        [new_id],
                    )
                    .unwrap_or(0);
                stats.server_task_cleared += changes;
            }
        }

        // 修复 chat_turn 中 4015 错误的失败记录
        if table_exists(conn, "chat_turn") {
            for new_id in &new_session_ids {
                let pattern = "%4015%";
                let changes = conn
                    .execute(
                        "UPDATE chat_turn SET turn_status = 'completed', error_message = '' WHERE session_id = ?1 AND turn_status = 'failed' AND error_message LIKE ?2",
                        rusqlite::params![new_id, pattern],
                    )
                    .unwrap_or(0);
                stats.failed_4015_turns_cleared += changes;
            }
        }
    }

    Ok(())
}

// ============================================================================
// 用户数据替换 — 主函数
// ============================================================================

/// 替换操作统计
#[derive(Debug, Default, Clone)]
pub struct ReplaceStats {
    pub project_merged: usize,
    pub session_redirected: usize,
    pub remount: RemountStats,
    pub table_updates: HashMap<String, String>,
}

/// 在明文数据库中替换用户 ID 和相关关联数据
pub fn replace_user_data(db_path: &Path, new_user_id: &str) -> Result<ReplaceStats, String> {
    let conn = Connection::open(db_path)
        .map_err(|e| format!("打开数据库失败: {}", e))?;

    let _ = conn.execute("PRAGMA foreign_keys = OFF", []);

    let mut stats = ReplaceStats::default();

    // ---- Step 1: 合并重复 project ----
    {
        let mut proj_stmt = conn
            .prepare("SELECT project_id, user_id, absolute_path FROM project")
            .map_err(|e| format!("查询 project 失败: {}", e))?;
        let projects: Vec<(String, String, String)> = proj_stmt
            .query_map([], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                ))
            })
            .map_err(|e| format!("遍历 project 失败: {}", e))?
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

        let mut merged_count = 0usize;
        let mut redirected_sessions = 0usize;

        for (_path, group) in &path_groups {
            if group.len() <= 1 {
                continue;
            }

            let keeper = group
                .iter()
                .find(|(_, uid)| uid == new_user_id)
                .unwrap_or(&group[0]);
            let duplicates: Vec<_> = group
                .iter()
                .filter(|(pid, _)| pid != &keeper.0)
                .collect();

            for (dup_pid, _) in duplicates {
                // 将重复项目的 session 转移到保留的 project
                let changes = conn
                    .execute(
                        "UPDATE chat_session SET project_id = ?1 WHERE project_id = ?2",
                        rusqlite::params![&keeper.0, dup_pid],
                    )
                    .unwrap_or(0);
                redirected_sessions += changes;

                // 同时更新 snapshot 和 session_project 表
                let _ = conn.execute(
                    "UPDATE snapshot SET project_id = ?1 WHERE project_id = ?2",
                    rusqlite::params![&keeper.0, dup_pid],
                );
                let _ = conn.execute(
                    "UPDATE OR REPLACE session_project SET project_id = ?1 WHERE project_id = ?2",
                    rusqlite::params![&keeper.0, dup_pid],
                );

                // 删除重复的 project 记录
                let _ = conn.execute("DELETE FROM project WHERE project_id = ?1", [dup_pid]);
                merged_count += 1;
            }
        }

        stats.project_merged = merged_count;
        stats.session_redirected = redirected_sessions;
    }

    // ---- Step 2: 更新所有表的 user_id ----
    {
        let changes = conn
            .execute(
                "UPDATE project SET user_id = ?1 WHERE user_id IS NOT NULL AND user_id != '' AND user_id != ?1",
                [new_user_id],
            )
            .unwrap_or(0);
        stats
            .table_updates
            .insert("project.user_id".to_string(), format!("updated={}", changes));

        for &(table_name, column_name) in USER_ID_TABLES {
            if table_name == "project" {
                continue;
            }
            if !table_exists(&conn, table_name) {
                continue;
            }

            let escaped_table = escape_sql_identifier(table_name);
            let escaped_col = escape_sql_identifier(column_name);

            // 先删除目标用户的旧数据行
            let delete_sql = format!(
                "DELETE FROM {} WHERE {} = ?1",
                escaped_table, escaped_col
            );
            let deleted = conn.execute(&delete_sql, [new_user_id]).unwrap_or(0);

            // 再将其他用户的数据更新为目标用户
            let update_sql = format!(
                "UPDATE {} SET {} = ?1 WHERE {} IS NOT NULL AND {} != '' AND {} != ?1",
                escaped_table, escaped_col, escaped_col, escaped_col, escaped_col
            );
            let updated = conn.execute(&update_sql, [new_user_id]).unwrap_or(0);

            let key = format!("{}.{}", table_name, column_name);
            let value = if deleted == 0 && updated == 0 {
                "no_change".to_string()
            } else {
                format!("deleted={} updated={}", deleted, updated)
            };
            stats.table_updates.insert(key, value);
        }
    }

    // ---- Step 3: 重定向 session ----
    remount_sessions(&conn, &mut stats.remount)?;

    Ok(stats)
}

// ============================================================================
// 主入口函数 — 解密 → 替换用户 → 重新加密
// ============================================================================

/// 数据库换号结果
#[derive(Debug)]
pub struct SwapResult {
    pub ok: bool,
    pub stats: Option<ReplaceStats>,
    pub pages: Option<usize>,
    pub error: Option<String>,
}

/// 完整的数据库换号流程:
///   1. 读取加密数据库的前 16 字节 (原始 SQLite 头 / userId)
///   2. 解密整个数据库 → 临时明文文件
///   3. 在明文中替换用户数据
///   4. 重新加密 → 覆盖原文件
///   5. 清理临时文件
pub fn swap_db_and_replace_user(enc_db_path: &Path, new_user_id: &str) -> SwapResult {
    if !enc_db_path.exists() {
        return SwapResult {
            ok: false,
            stats: None,
            pages: None,
            error: Some(format!("db 不存在: {}", enc_db_path.display())),
        };
    }

    let temp_plain_path = PathBuf::from(format!("{}.plain.tmp", enc_db_path.display()));

    // 保存原始文件头 (前 16 字节，包含 userId/salt)
    let original_header = match fs::read(enc_db_path) {
        Ok(data) => {
            if data.len() < 16 {
                return SwapResult {
                    ok: false,
                    stats: None,
                    pages: None,
                    error: Some("文件太小，不足 16 字节".to_string()),
                };
            }
            data[..16].to_vec()
        }
        Err(e) => {
            return SwapResult {
                ok: false,
                stats: None,
                pages: None,
                error: Some(format!("读取数据库失败: {}", e)),
            };
        }
    };

    // Step 1: 解密
    let decrypted_pages = match decrypt_database(enc_db_path, &temp_plain_path) {
        Ok(pages) => pages,
        Err(e) => {
            let _ = fs::remove_file(&temp_plain_path);
            return SwapResult {
                ok: false,
                stats: None,
                pages: None,
                error: Some(format!("解密失败: {}", e)),
            };
        }
    };

    // Step 2: 替换用户数据
    let replace_stats = match replace_user_data(&temp_plain_path, new_user_id) {
        Ok(stats) => stats,
        Err(e) => {
            let _ = fs::remove_file(&temp_plain_path);
            return SwapResult {
                ok: false,
                stats: None,
                pages: None,
                error: Some(format!("替换用户数据失败: {}", e)),
            };
        }
    };

    // Step 3: 重新加密 (使用原始 header 作为 salt/userId)
    let encrypted_pages = match encrypt_database(&temp_plain_path, enc_db_path, &original_header) {
        Ok(pages) => pages,
        Err(e) => {
            let _ = fs::remove_file(&temp_plain_path);
            return SwapResult {
                ok: false,
                stats: None,
                pages: None,
                error: Some(format!("重新加密失败: {}", e)),
            };
        }
    };

    // 清理临时文件
    let _ = fs::remove_file(&temp_plain_path);

    // 校验: 解密和加密的页面数必须一致
    if decrypted_pages != encrypted_pages {
        return SwapResult {
            ok: false,
            stats: Some(replace_stats),
            pages: None,
            error: Some(format!(
                "pages 不一致 dec={} enc={}",
                decrypted_pages, encrypted_pages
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
