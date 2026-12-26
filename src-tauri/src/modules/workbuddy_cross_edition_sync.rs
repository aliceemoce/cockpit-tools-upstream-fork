//! Cockpit 启动时双向增量同步国内版（~/.workbuddy）与国际版（~/.workbuddy-ai）的本地数据：
//! 对话 / 工作区（行级 INSERT + 正文文件）、定时任务（automations）、专家（experts + my-experts 插件包 +
//! installed_plugins.json 登记）、技能（skills/ 顶层项）、设置（settings.json 只补缺）、
//! 全局规则与人设（AGENTS.md 等 md + rules/）以及账号侧栏（<uid>/ 下文件）。
//!
//! 安全边界（本模块的硬性约束，任何改动都必须保持）：
//! - 只做行级 `INSERT`，绝不整文件复制 `workbuddy.db`；来源行不删不改。
//! - 只拒绝两版不可混用的登录态 / 设备身份 / 运行态标记文件（见 `FORBIDDEN_SYNC_PATH_NAMES` 项内逐条理由）；
//!   其余用户数据文件一律「只补缺不覆盖」，写前先备份到 `backup_root`。
//! - 目标行 `user_id` / `owner_user_id` 必须改写为目标版客户端 auth 文件里的真实登录 uid（account.uid），
//!   不是 Cockpit 内部账号 id；并把历史上误写成 Cockpit 内部 id 的目标库行自愈回真实 uid；解析不到就整方向跳过。
//! - 正文按会话 id 在 `projects/` 全盘递归定位，只补缺不覆盖。
//! - 每个方向写 `manifest.json` 记录本次新增项与备份文件位置，可按清单回退。
//! - 失败记入报告，不中断另一方向，也不阻塞 Cockpit 窗口。

use crate::modules::{
    backup_storage, logger, workbuddy_account, workbuddy_ai_account, workbuddy_instance,
    workbuddy_session_transfer as session_transfer,
};
use rusqlite::{types::Value, Connection, OpenFlags, Transaction};
use serde::Serialize;
use std::collections::HashSet;
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::time::Duration;

/// 绝不跨版复制的文件 / 目录名（大小写不敏感，命中路径任一组件即拒绝）。
/// 保留理由（逐条对照）：
/// - `workbuddy-desktop.info` / `workbuddy-desktop-ai.info` / `keyblob` / `login-device-nonce` /
///   `credentials.md`：两版登录态与加密套件不同，混写会让国际版报错误码 10000 打不开。
/// - `workbuddy.db` / `-wal` / `-shm`：库文件只允许走行级 INSERT，绝不整库覆盖。
/// - `mcp-approvals.json`：按会话 / 审批令牌记录，跨版 id 不互通。
/// - `user-state.json`：客户端运行态游标（窗口/引导），非用户配置。
/// - `system-ca-bundle.pem`：客户端自带证书包，由安装包维护。
/// - `remote` / `remote-state`：远端托管会话缓存，非本地数据。
/// - `auth` / `device-id*` / `edge-sync-mapping-v4.db*` / `logout*` / `*.json.bak` / `*.db.bak`：
///   登录目录、设备身份、云端映射、登出标记与旧备份，均由 `is_forbidden_sync_path` 兜底拒绝。
///
/// 通用文件复制仍拒绝 `settings.json` / `models.json` / `mcp.json` / `failover.json` /
/// `connectors` / `local_storage` / `plugins` / `mcp-approvals.json` 等整文件拷贝；
/// 其中 settings.json 改由 `merge_settings_file` 合并、专家插件包改由 `sync_experts` 补缺、
/// 全局规则与人设 md 由 `sync_global_rules` 补缺。`models.json` / `mcp.json` 属各版服务与密钥配置，
/// 本轮不整份合并（两版结构不同，误写会覆盖目标版账号的服务地址/密钥）。
pub const FORBIDDEN_SYNC_PATH_NAMES: &[&str] = &[
    "workbuddy-desktop.info",
    "workbuddy-desktop-ai.info",
    "workbuddy.db",
    "workbuddy.db-wal",
    "workbuddy.db-shm",
    "mcp-approvals.json",
    "system-ca-bundle.pem",
    "user-state.json",
    "remote",
    "remote-state",
    "keyblob",
    "login-device-nonce",
    "credentials.md",
    "settings.json",
    "models.json",
    "mcp.json",
    "failover.json",
    "connectors",
    "local_storage",
    "plugins",
];

const BODY_SUFFIXES: &[&str] = &[
    ".jsonl",
    ".acp-session.json",
    ".file-rollback.ndjson",
    ".meta.json",
];
/// 跨版补缺的全局规则 / 人设 md（按顺序）；`CREDENTIALS.md` 属凭据不在此列。
const GLOBAL_RULE_FILES: &[&str] = &[
    "AGENTS.md",
    "SOUL.md",
    "IDENTITY.md",
    "USER.md",
    "BOOTSTRAP.md",
    "MEMORY.md",
];
/// settings.json 中不跨版合并的顶层键及理由：
/// - `claw`：按账号 uid 存的 IM 渠道绑定、微信投递队列与 legacyOwnerUid，属账号绑定不是设置。
const SETTINGS_SKIP_TOP_KEYS: &[&str] = &["claw"];
const EXPERTS_PLUGIN_SUFFIX: &str = "@my-experts";

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct CrossEditionSyncReport {
    pub cn_to_ai: DirectionReport,
    pub ai_to_cn: DirectionReport,
    pub failures: Vec<SyncFailure>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct DirectionReport {
    pub added_sessions: usize,
    pub added_space_rows: usize,
    pub added_space_folders: usize,
    pub added_automations: usize,
    pub added_expert_ids: usize,
    pub copied_expert_packages: usize,
    pub registered_experts: usize,
    pub copied_skills: usize,
    pub merged_settings: usize,
    pub copied_rule_files: usize,
    pub copied_sidebar_files: usize,
    /// 把历史上挂到 Cockpit 内部账号 id（workbuddy_* / workbuddy_ai_*）上的目标库行改回客户端真实 uid 的行数。
    pub healed_misattributed_rows: usize,
    pub copied_bodies: usize,
    pub skipped_existing: usize,
    /// 本次新增项清单（无需持久化的运行期记录，用于写 `manifest.json` 回退清单）。
    #[serde(skip)]
    pub rollback_items: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SyncFailure {
    /// `"cn_to_ai"` 或 `"ai_to_cn"`。
    pub direction: &'static str,
    pub item: String,
    pub reason: String,
}

/// Cockpit 启动时调用：解析两版数据根与当前 uid，双向执行增量同步。
///
/// 任一方向失败只记入 `failures`，不影响另一方向；正常情况下始终返回 `Ok`。
pub fn sync_on_startup() -> Result<CrossEditionSyncReport, String> {
    let mut report = CrossEditionSyncReport::default();

    let cn_root = match workbuddy_instance::get_default_workbuddy_config_dir() {
        Ok(path) => Some(path),
        Err(error) => {
            push_failure(
                &mut report.failures,
                "cn_to_ai",
                "cn_data_root",
                format!("解析国内版数据根失败: {error}"),
            );
            push_failure(
                &mut report.failures,
                "ai_to_cn",
                "cn_data_root",
                format!("解析国内版数据根失败: {error}"),
            );
            None
        }
    };
    let ai_root = match session_transfer::get_default_workbuddy_ai_config_dir() {
        Ok(path) => Some(path),
        Err(error) => {
            push_failure(
                &mut report.failures,
                "cn_to_ai",
                "ai_data_root",
                format!("解析国际版数据根失败: {error}"),
            );
            push_failure(
                &mut report.failures,
                "ai_to_cn",
                "ai_data_root",
                format!("解析国际版数据根失败: {error}"),
            );
            None
        }
    };

    // 客户端会话表里的 user_id / owner_user_id 是客户端登录账号的真实 uid（auth 文件 account.uid），
    // 不是 Cockpit 内部账号 id（workbuddy_* / workbuddy_ai_*）。两者不能混用，否则客户端按当前
    // uid 过滤会话时看不到同步过来的对话。旧实现误用内部账号 id，这里同时把历史错挂行改回真实 uid。
    let cn_uid = resolve_cn_uid();
    let ai_uid = resolve_ai_uid();
    let cn_legacy = resolve_cn_cockpit_account_id();
    let ai_legacy = resolve_ai_cockpit_account_id();

    if let (Some(cn), Some(ai)) = (&cn_root, &ai_root) {
        sync_direction(
            cn,
            ai,
            cn_uid.as_deref(),
            ai_uid.as_deref(),
            ai_legacy.as_deref(),
            "cn_to_ai",
            &mut report.cn_to_ai,
            &mut report.failures,
        );
        sync_direction(
            ai,
            cn,
            ai_uid.as_deref(),
            cn_uid.as_deref(),
            cn_legacy.as_deref(),
            "ai_to_cn",
            &mut report.ai_to_cn,
            &mut report.failures,
        );
    }

    logger::log_info(&format!(
        "[WorkBuddy Cross-Edition Sync] 启动同步结束: \
         cn_to_ai(sessions={}, spaces={}, automations={}, experts={}/{}, skills={}, settings={}, rules={}, sidebar={}, healed={}), \
         ai_to_cn(sessions={}, spaces={}, automations={}, experts={}/{}, skills={}, settings={}, rules={}, sidebar={}, healed={}), \
         failures={}",
        report.cn_to_ai.added_sessions,
        report.cn_to_ai.added_space_rows,
        report.cn_to_ai.added_automations,
        report.cn_to_ai.added_expert_ids,
        report.cn_to_ai.copied_expert_packages,
        report.cn_to_ai.copied_skills,
        report.cn_to_ai.merged_settings,
        report.cn_to_ai.copied_rule_files,
        report.cn_to_ai.copied_sidebar_files,
        report.cn_to_ai.healed_misattributed_rows,
        report.ai_to_cn.added_sessions,
        report.ai_to_cn.added_space_rows,
        report.ai_to_cn.added_automations,
        report.ai_to_cn.added_expert_ids,
        report.ai_to_cn.copied_expert_packages,
        report.ai_to_cn.copied_skills,
        report.ai_to_cn.merged_settings,
        report.ai_to_cn.copied_rule_files,
        report.ai_to_cn.copied_sidebar_files,
        report.ai_to_cn.healed_misattributed_rows,
        report.failures.len()
    ));
    Ok(report)
}

/// 从客户端 auth 文件读取真实登录 uid（`account.uid` 字段明文可读，不依赖解密凭据）。
fn read_client_uid_from_auth_file(auth_file: &Path) -> Option<String> {
    let bytes = fs::read(auth_file).ok()?;
    let value: serde_json::Value = serde_json::from_slice(&bytes).ok()?;
    let uid = value
        .get("account")?
        .get("uid")?
        .as_str()?
        .trim()
        .to_string();
    (!uid.is_empty()).then_some(uid)
}

/// 国内版客户端真实 uid（会话表 user_id 用的值）。
fn resolve_cn_uid() -> Option<String> {
    match workbuddy_account::workbuddy_auth_file(None) {
        Ok(path) => {
            if workbuddy_account::workbuddy_logout_marker_path(&path).exists() {
                return None;
            }
            let uid = read_client_uid_from_auth_file(&path);
            if uid.is_none() {
                logger::log_warn(&format!(
                    "[WorkBuddy Cross-Edition Sync] 国内版登录文件未读到 account.uid: {}",
                    path.display()
                ));
            }
            uid
        }
        Err(error) => {
            logger::log_warn(&format!(
                "[WorkBuddy Cross-Edition Sync] 解析国内版登录文件路径失败: {error}"
            ));
            None
        }
    }
}

/// 国际版客户端真实 uid：优先实例目录 auth/workbuddy-desktop-ai.info，回退共享 auth 目录。
fn resolve_ai_uid() -> Option<String> {
    let shared = workbuddy_account::get_workbuddy_shared_auth_dir();
    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Ok(ai_root) = session_transfer::get_default_workbuddy_ai_config_dir() {
        candidates.push(ai_root.join("auth").join("workbuddy-desktop-ai.info"));
    }
    if let Some(shared) = shared {
        candidates.push(shared.join("workbuddy-desktop-ai.info"));
    }
    for path in candidates {
        if !path.is_file() {
            continue;
        }
        if workbuddy_account::workbuddy_logout_marker_path(&path).exists() {
            return None;
        }
        if let Some(uid) = read_client_uid_from_auth_file(&path) {
            return Some(uid);
        }
    }
    logger::log_warn(
        "[WorkBuddy Cross-Edition Sync] 国际版登录文件未读到 account.uid（可能未登录）",
    );
    None
}

/// Cockpit 内部国内版账号 id（旧实现误写进目标库的 user_id）。
fn resolve_cn_cockpit_account_id() -> Option<String> {
    let accounts = workbuddy_account::list_accounts();
    workbuddy_account::resolve_current_account_id(&accounts)
}

/// Cockpit 内部国际版账号 id（旧实现误写进目标库的 user_id）。
fn resolve_ai_cockpit_account_id() -> Option<String> {
    match workbuddy_ai_account::current_id() {
        Ok(uid) => uid,
        Err(error) => {
            logger::log_warn(&format!(
                "[WorkBuddy Cross-Edition Sync] 解析国际版 Cockpit 内部账号 id 失败: {error}"
            ));
            None
        }
    }
}

fn push_failure(
    failures: &mut Vec<SyncFailure>,
    direction: &'static str,
    item: &str,
    reason: String,
) {
    logger::log_warn(&format!(
        "[WorkBuddy Cross-Edition Sync] {}: {} · {}",
        direction, item, reason
    ));
    failures.push(SyncFailure {
        direction,
        item: item.to_string(),
        reason,
    });
}

/// 供测试与手动触发复用的单方向入口；使用 Cockpit 标准行为备份目录。
fn sync_direction(
    source_root: &Path,
    target_root: &Path,
    source_uid: Option<&str>,
    target_uid: Option<&str>,
    legacy_target_uid: Option<&str>,
    direction: &'static str,
    report: &mut DirectionReport,
    failures: &mut Vec<SyncFailure>,
) {
    let backup_root = match backup_storage::behavior_backup_dir(
        "workbuddy_cross_edition",
        &backup_storage::scope_for_path(target_root),
        &session_transfer::operation_id(),
    ) {
        Ok(path) => path,
        Err(error) => {
            push_failure(failures, direction, "backup_root", error);
            return;
        }
    };
    sync_direction_with_backup_root(
        source_root,
        target_root,
        source_uid,
        target_uid,
        legacy_target_uid,
        direction,
        &backup_root,
        report,
        failures,
    );
}

type StepResult = Result<(), (String, String)>;

fn step_error(item: impl std::fmt::Display, reason: impl std::fmt::Display) -> (String, String) {
    (item.to_string(), reason.to_string())
}

/// 单方向同步的可测试实现：`backup_root` 由调用方显式提供。
fn sync_direction_with_backup_root(
    source_root: &Path,
    target_root: &Path,
    source_uid: Option<&str>,
    target_uid: Option<&str>,
    legacy_target_uid: Option<&str>,
    direction: &'static str,
    backup_root: &Path,
    report: &mut DirectionReport,
    failures: &mut Vec<SyncFailure>,
) {
    let result = sync_direction_steps(
        source_root,
        target_root,
        target_uid,
        legacy_target_uid,
        backup_root,
        report,
    );
    match result {
        Ok(()) => {
            // 数据库步骤成功后再做文件类补齐；每项独立成败，互不阻断。
            if let Some(target_uid) = target_uid.map(str::trim).filter(|uid| !uid.is_empty()) {
                sync_extra_data(
                    source_root,
                    target_root,
                    source_uid,
                    target_uid,
                    backup_root,
                    report,
                    failures,
                    direction,
                );
            }
        }
        Err((item, reason)) => push_failure(failures, direction, &item, reason),
    }
    write_rollback_manifest(backup_root, direction, report);
}

fn write_rollback_manifest(backup_root: &Path, direction: &'static str, report: &DirectionReport) {
    let manifest = serde_json::json!({
        "direction": direction,
        "exported_at": chrono::Utc::now().to_rfc3339(),
        "created_items": report.rollback_items,
        "backup_files": "同目录下的 *.db 为同步前目标库快照；files/ 下为被改写前的 settings.json / experts.json / installed_plugins.json",
        "counts": {
            "sessions": report.added_sessions,
            "spaces": report.added_space_rows,
            "space_folders": report.added_space_folders,
            "automations": report.added_automations,
            "expert_ids": report.added_expert_ids,
            "expert_package_files": report.copied_expert_packages,
            "registered_experts": report.registered_experts,
            "skills": report.copied_skills,
            "settings_items": report.merged_settings,
            "rule_files": report.copied_rule_files,
            "sidebar_files": report.copied_sidebar_files,
            "healed_misattributed_rows": report.healed_misattributed_rows,
        }
    });
    if fs::create_dir_all(backup_root).is_ok() {
        if let Ok(bytes) = serde_json::to_vec_pretty(&manifest) {
            let _ = fs::write(backup_root.join("manifest.json"), bytes);
        }
    }
}

fn sync_direction_steps(
    source_root: &Path,
    target_root: &Path,
    target_uid: Option<&str>,
    legacy_target_uid: Option<&str>,
    backup_root: &Path,
    report: &mut DirectionReport,
) -> StepResult {
    let Some(target_uid) = target_uid.map(str::trim).filter(|uid| !uid.is_empty()) else {
        return Err(step_error(
            "target_uid",
            "目标版未解析到当前登录 uid，跳过该方向",
        ));
    };
    session_transfer::validate_uid(target_uid).map_err(|error| step_error("target_uid", error))?;

    let source_db = source_root.join("workbuddy.db");
    let target_db = target_root.join("workbuddy.db");
    if !source_db.is_file() {
        return Err(step_error(
            "source_db",
            format!("来源版数据库不存在: {}", source_db.display()),
        ));
    }
    if !target_db.is_file() {
        return Err(step_error(
            "target_db",
            format!("目标版数据库不存在: {}", target_db.display()),
        ));
    }
    session_transfer::reject_symlink_if_exists(&source_db)
        .map_err(|error| step_error("source_db", error))?;
    session_transfer::reject_symlink_if_exists(&target_db)
        .map_err(|error| step_error("target_db", error))?;

    fs::create_dir_all(backup_root)
        .map_err(|error| step_error("backup_root", format!("创建备份目录失败: {error}")))?;
    {
        let conn = Connection::open(&target_db)
            .map_err(|error| step_error("backup_db", error.to_string()))?;
        let snapshot = backup_root.join(format!("workbuddy-{}.db", session_transfer::operation_id()));
        session_transfer::backup_sqlite_database(&conn, &snapshot)
            .map_err(|error| step_error("backup_db", error))?;
    }

    let source = Connection::open_with_flags(
        &source_db,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_URI,
    )
    .map_err(|error| step_error("open_source_db", error))?;
    source
        .busy_timeout(Duration::from_secs(5))
        .map_err(|error| step_error("source_busy_timeout", error))?;
    let mut target = Connection::open(&target_db)
        .map_err(|error| step_error("open_target_db", error))?;
    target
        .busy_timeout(Duration::from_secs(5))
        .map_err(|error| step_error("target_busy_timeout", error))?;

    if !table_exists(&source, "sessions")? || !table_exists(&target, "sessions")? {
        return Err(step_error("sessions", "某一版缺少 sessions 表"));
    }

    let transaction = target
        .transaction()
        .map_err(|error| step_error("transaction", error))?;

    // 自愈历史错挂：旧实现把目标行 user_id / owner_user_id 写成了 Cockpit 内部账号 id，
    // 客户端按真实登录 uid 过滤时看不到这些行；这里统一改回客户端真实 uid。
    if let Some(legacy_uid) = legacy_target_uid
        .map(str::trim)
        .filter(|uid| !uid.is_empty() && *uid != target_uid)
    {
        heal_legacy_owner_ids(&transaction, target_uid, legacy_uid, report)?;
    }

    let where_clause = {
        let source_columns = table_columns(&source, "sessions")?;
        session_filter_where(&source_columns)
    };
    let added_session_keys = sync_table_by_key(
        &source,
        &transaction,
        "sessions",
        &["id"],
        target_uid,
        &["user_id"],
        &where_clause,
        &mut report.added_sessions,
        &mut report.skipped_existing,
    )?;
    let added_session_ids: Vec<String> = added_session_keys
        .iter()
        .filter_map(|key| key.first().cloned())
        .collect();
    for id in &added_session_ids {
        report.rollback_items.push(format!("sessions/{id}"));
    }

    if table_exists(&source, "spaces")? && table_exists(&transaction, "spaces")? {
        let added_spaces = sync_table_by_key(
            &source,
            &transaction,
            "spaces",
            &["id"],
            target_uid,
            &["user_id"],
            "",
            &mut report.added_space_rows,
            &mut report.skipped_existing,
        )?;
        for key in &added_spaces {
            if let Some(id) = key.first() {
                report.rollback_items.push(format!("spaces/{id}"));
            }
        }
    }

    if table_exists(&source, "automations")?
        && table_exists(&transaction, "automations")?
    {
        let source_columns = table_columns(&source, "automations")?;
        let where_clause = if source_columns.iter().any(|column| column == "deleted_at") {
            " WHERE deleted_at IS NULL"
        } else {
            ""
        };
        let added_automations = sync_table_by_key(
            &source,
            &transaction,
            "automations",
            &["id"],
            target_uid,
            &["owner_user_id"],
            where_clause,
            &mut report.added_automations,
            &mut report.skipped_existing,
        )?;
        for key in &added_automations {
            if let Some(id) = key.first() {
                report.rollback_items.push(format!("automations/{id}"));
            }
        }
    }

    if table_exists(&source, "space_folders")? && table_exists(&transaction, "space_folders")? {
        let source_columns = table_columns(&source, "space_folders")?;
        let target_columns = table_columns(&transaction, "space_folders")?;
        if source_columns.contains(&"space_id".to_string())
            && source_columns.contains(&"path".to_string())
            && target_columns.contains(&"space_id".to_string())
            && target_columns.contains(&"path".to_string())
        {
            sync_table_by_key(
                &source,
                &transaction,
                "space_folders",
                &["space_id", "path"],
                target_uid,
                &[],
                "",
                &mut report.added_space_folders,
                &mut report.skipped_existing,
            )?;
        }
    }

    transaction
        .commit()
        .map_err(|error| step_error("commit", error))?;

    if let Err(reason) = copy_session_bodies(
        source_root,
        target_root,
        &added_session_ids,
        &mut report.copied_bodies,
        &mut report.skipped_existing,
    ) {
        // 正文复制失败不回滚已插入的索引行，记失败即可。
        return Err(step_error("projects", reason));
    }
    Ok(())
}

/// 文件 / JSON 类补齐：专家、技能、设置、全局规则、侧栏。每项独立失败互不阻断。
#[allow(clippy::too_many_arguments)]
fn sync_extra_data(
    source_root: &Path,
    target_root: &Path,
    source_uid: Option<&str>,
    target_uid: &str,
    backup_root: &Path,
    report: &mut DirectionReport,
    failures: &mut Vec<SyncFailure>,
    direction: &'static str,
) {
    if session_transfer::validate_uid(target_uid).is_err() {
        return;
    }
    if let Some(source_uid) = source_uid.map(str::trim).filter(|uid| !uid.is_empty()) {
        if let Err(error) = session_transfer::validate_uid(source_uid) {
            push_failure(failures, direction, "experts/sidebar", format!("来源 uid 非法: {error}"));
        } else {
            if let Err(reason) =
                sync_experts(source_root, target_root, source_uid, target_uid, backup_root, report)
            {
                push_failure(failures, direction, "experts", reason);
            }
            if let Err(reason) = sync_sidebar(source_root, target_root, source_uid, target_uid, report)
            {
                push_failure(failures, direction, "sidebar", reason);
            }
        }
    } else {
        push_failure(
            failures,
            direction,
            "experts/sidebar",
            "来源版未解析到当前登录 uid，本轮跳过专家列表/插件包/侧栏；技能、设置、全局规则照常同步".to_string(),
        );
    }
    if let Err(reason) = sync_skills(source_root, target_root, report) {
        push_failure(failures, direction, "skills", reason);
    }
    if let Err(reason) = merge_settings_file(source_root, target_root, backup_root, report) {
        push_failure(failures, direction, "settings", reason);
    }
    if let Err(reason) = sync_global_rules(source_root, target_root, report) {
        push_failure(failures, direction, "global_rules", reason);
    }
}

fn read_expert_id_array(path: &Path) -> Result<Vec<String>, String> {
    let content = fs::read_to_string(path)
        .map_err(|error| format!("读取专家列表失败 {}: {error}", path.display()))?;
    let value: serde_json::Value = serde_json::from_str(&content)
        .map_err(|error| format!("解析专家列表失败 {}: {error}", path.display()))?;
    let array = value
        .as_array()
        .ok_or_else(|| format!("专家列表应为 JSON 数组: {}", path.display()))?;
    let mut ids = Vec::new();
    for item in array {
        if let Some(id) = item.as_str() {
            let id = id.trim();
            if !id.is_empty() && !ids.iter().any(|existing| existing == id) {
                ids.push(id.to_string());
            }
        }
    }
    Ok(ids)
}

fn write_json_atomic(path: &Path, value: &serde_json::Value) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    }
    let temp = path.with_extension(format!(
        "cross-edition-sync-{}.tmp",
        session_transfer::operation_id()
    ));
    let bytes = serde_json::to_vec_pretty(value).map_err(|error| error.to_string())?;
    fs::write(&temp, bytes).map_err(|error| format!("写临时文件失败 {}: {error}", temp.display()))?;
    if path.exists() {
        // Windows 上 rename 不能覆盖已存在文件，先移除旧文件再替换；失败则回滚临时文件。
        if let Err(error) = fs::remove_file(path) {
            let _ = fs::remove_file(&temp);
            return Err(format!("替换前删除旧文件失败 {}: {error}", path.display()));
        }
    }
    if let Err(error) = fs::rename(&temp, path) {
        let _ = fs::remove_file(&temp);
        return Err(format!("替换文件失败 {}: {error}", path.display()));
    }
    Ok(())
}

fn backup_target_file(path: &Path, backup_root: &Path, backup_name: &str) -> Result<(), String> {
    if !path.is_file() {
        return Ok(());
    }
    let dir = backup_root.join("files");
    fs::create_dir_all(&dir).map_err(|error| error.to_string())?;
    fs::copy(path, dir.join(backup_name))
        .map_err(|error| format!("备份失败 {}: {error}", path.display()))?;
    Ok(())
}

/// 递归复制：只补目标缺失的文件，已存在的不覆盖；跳过符号链接与 `.` 开头项。
fn copy_tree_missing(
    source: &Path,
    target: &Path,
    copied_files: &mut usize,
    skipped_files: &mut usize,
) -> Result<(), String> {
    if is_symlink(source) {
        return Ok(());
    }
    let metadata = match fs::symlink_metadata(source) {
        Ok(metadata) => metadata,
        Err(_) => return Ok(()),
    };
    if metadata.is_dir() {
        fs::create_dir_all(target)
            .map_err(|error| format!("创建目录失败 {}: {error}", target.display()))?;
        for entry in fs::read_dir(source).map_err(|error| error.to_string())? {
            let entry = entry.map_err(|error| error.to_string())?;
            let name = entry.file_name();
            if name.to_string_lossy().starts_with('.') {
                continue;
            }
            copy_tree_missing(&entry.path(), &target.join(name), copied_files, skipped_files)?;
        }
    } else if metadata.is_file() {
        if target.exists() {
            *skipped_files += 1;
            return Ok(());
        }
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent).map_err(|error| error.to_string())?;
        }
        fs::copy(source, target)
            .map_err(|error| format!("复制失败 {} -> {}: {error}", source.display(), target.display()))?;
        *copied_files += 1;
    }
    Ok(())
}

fn list_latest_version_dir(package_dir: &Path) -> Option<String> {
    let mut versions: Vec<String> = fs::read_dir(package_dir)
        .ok()?
        .flatten()
        .filter(|entry| entry.path().is_dir())
        .map(|entry| entry.file_name().to_string_lossy().to_string())
        .collect();
    versions.sort();
    versions.pop()
}

fn rewrite_root_prefix(value: &mut serde_json::Value, source_root: &Path, target_root: &Path) {
    let source_str = source_root.to_string_lossy().to_string();
    let target_str = target_root.to_string_lossy().to_string();
    match value {
        serde_json::Value::String(text) => {
            if text.contains(&source_str) {
                *text = text.replace(&source_str, &target_str);
            }
        }
        serde_json::Value::Array(items) => {
            for item in items {
                rewrite_root_prefix(item, source_root, target_root);
            }
        }
        serde_json::Value::Object(map) => {
            for item in map.values_mut() {
                rewrite_root_prefix(item, source_root, target_root);
            }
        }
        _ => {}
    }
}

/// 专家：合并 `experts/custom/<uid>/experts.json` 的 id 列表；对每个有包的 id 补齐
/// `plugins/cache/my-experts/<id>/`；在目标 `plugins/installed_plugins.json` 登记缺失的
/// `<id>@my-experts` 条目并把 installPath 改写为目标版根目录。
fn sync_experts(
    source_root: &Path,
    target_root: &Path,
    source_uid: &str,
    target_uid: &str,
    backup_root: &Path,
    report: &mut DirectionReport,
) -> Result<(), String> {
    let source_ids_file = source_root
        .join("experts")
        .join("custom")
        .join(source_uid)
        .join("experts.json");
    if !source_ids_file.is_file() || is_symlink(&source_ids_file) {
        return Ok(());
    }
    let source_ids = read_expert_id_array(&source_ids_file)?;
    if source_ids.is_empty() {
        return Ok(());
    }

    let target_ids_file = target_root
        .join("experts")
        .join("custom")
        .join(target_uid)
        .join("experts.json");
    let existing_target_ids = if target_ids_file.is_file() {
        read_expert_id_array(&target_ids_file)?
    } else {
        Vec::new()
    };
    let mut merged_ids = existing_target_ids.clone();
    let mut added_ids = Vec::new();
    for id in &source_ids {
        if !merged_ids.iter().any(|existing| existing == id) {
            merged_ids.push(id.clone());
            added_ids.push(id.clone());
        }
    }
    if !added_ids.is_empty() {
        backup_target_file(&target_ids_file, backup_root, "experts.json")?;
        write_json_atomic(&target_ids_file, &serde_json::json!(merged_ids))?;
        report.added_expert_ids += added_ids.len();
        for id in &added_ids {
            report.rollback_items.push(format!("experts/{id}"));
        }
    }

    let source_plugins = source_root.join("plugins");
    let target_plugins = target_root.join("plugins");
    let source_registry: Option<serde_json::Value> = fs::read(source_plugins.join("installed_plugins.json"))
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok());
    let target_registry_path = target_plugins.join("installed_plugins.json");
    let mut target_registry: serde_json::Value = if target_registry_path.is_file() {
        let bytes = fs::read(&target_registry_path)
            .map_err(|error| format!("读取目标 installed_plugins.json 失败: {error}"))?;
        serde_json::from_slice(&bytes)
            .map_err(|error| format!("解析目标 installed_plugins.json 失败: {error}"))?
    } else {
        serde_json::json!({ "version": 1, "plugins": {} })
    };
    if !target_registry.is_object() {
        target_registry = serde_json::json!({ "version": 1, "plugins": {} });
    }
    if !target_registry.get("plugins").map(|v| v.is_object()).unwrap_or(false) {
        target_registry["plugins"] = serde_json::json!({});
    }

    let mut registry_changed = false;
    for id in &source_ids {
        if id.contains('/') || id.contains('\\') || id.contains("..") || id.starts_with('.') {
            continue;
        }
        let source_package = source_plugins.join("cache").join("my-experts").join(id);
        if !source_package.is_dir() || is_symlink(&source_package) {
            continue;
        }
        let target_package = target_plugins.join("cache").join("my-experts").join(id);
        if !target_package.exists() {
            let mut copied_files = 0usize;
            let mut skipped_files = 0usize;
            copy_tree_missing(&source_package, &target_package, &mut copied_files, &mut skipped_files)?;
            report.copied_expert_packages += copied_files;
            report.rollback_items.push(format!("expert-package/{id}"));
        }
        let registry_key = format!("{id}{EXPERTS_PLUGIN_SUFFIX}");
        let needs_register = target_registry["plugins"]
            .as_object()
            .map(|plugins| !plugins.contains_key(&registry_key))
            .unwrap_or(false);
        if !needs_register {
            continue;
        }
        let registry_entry = source_registry
            .as_ref()
            .and_then(|registry| registry.get("plugins"))
            .and_then(|plugins| plugins.get(&registry_key))
            .cloned()
            .or_else(|| {
                let version = list_latest_version_dir(&source_package)?;
                let install_path = target_package.join(&version).to_string_lossy().to_string();
                let now = chrono::Utc::now().to_rfc3339();
                Some(serde_json::json!([{
                    "scope": "user",
                    "installPath": install_path,
                    "version": version,
                    "installedAt": now,
                    "lastUpdated": now,
                }]))
            });
        if let Some(mut entry) = registry_entry {
            rewrite_root_prefix(&mut entry, source_root, target_root);
            if let Some(plugins) = target_registry["plugins"].as_object_mut() {
                plugins.insert(registry_key.clone(), entry);
                report.registered_experts += 1;
                registry_changed = true;
                report.rollback_items.push(format!("registry/{registry_key}"));
            }
        }
    }
    if registry_changed {
        backup_target_file(&target_registry_path, backup_root, "installed_plugins.json")?;
        write_json_atomic(&target_registry_path, &target_registry)?;
    }
    Ok(())
}

/// 技能：`skills/<顶层项>` 仅目标缺失时整项补缺，已有技能不覆盖。
fn sync_skills(
    source_root: &Path,
    target_root: &Path,
    report: &mut DirectionReport,
) -> Result<(), String> {
    let source_dir = source_root.join("skills");
    if !source_dir.is_dir() || is_symlink(&source_dir) {
        return Ok(());
    }
    let target_dir = target_root.join("skills");
    fs::create_dir_all(&target_dir)
        .map_err(|error| format!("创建目标 skills 目录失败: {error}"))?;
    let entries = fs::read_dir(&source_dir).map_err(|error| format!("读取来源 skills 失败: {error}"))?;
    for entry in entries {
        let entry = entry.map_err(|error| error.to_string())?;
        let name = entry.file_name();
        let name_str = name.to_string_lossy().to_string();
        if name_str.starts_with('.') {
            continue;
        }
        let source_path = entry.path();
        if is_symlink(&source_path) {
            continue;
        }
        let target_path = target_dir.join(&name);
        if target_path.exists() {
            report.skipped_existing += 1;
            continue;
        }
        let mut copied_files = 0usize;
        let mut skipped_files = 0usize;
        copy_tree_missing(&source_path, &target_path, &mut copied_files, &mut skipped_files)?;
        report.copied_skills += 1;
        report.rollback_items.push(format!("skills/{name_str}"));
    }
    Ok(())
}

/// 设置：`settings.json` 递归「只补缺不覆盖」。
/// - 目标缺的键：补入来源值；
/// - 两边都是对象：递归；
/// - 两边都是数组：把目标缺的元素追加上；
/// - 标量 / 类型不一致：保留目标值。
/// 顶层 `claw`（按 uid 的 IM 绑定与投递队列，见 `SETTINGS_SKIP_TOP_KEYS`）不参与合并。
fn merge_json_missing(target: &mut serde_json::Value, source: &serde_json::Value) -> usize {
    let (Some(target_map), Some(source_map)) =
        (target.as_object_mut(), source.as_object())
    else {
        return 0;
    };
    let mut changed = 0usize;
    for (key, source_value) in source_map {
        if SETTINGS_SKIP_TOP_KEYS.iter().any(|skipped| *skipped == key.as_str()) {
            continue;
        }
        match target_map.get_mut(key) {
            None => {
                target_map.insert(key.clone(), source_value.clone());
                changed += 1;
            }
            Some(target_value) => {
                if target_value.is_object() && source_value.is_object() {
                    changed += merge_json_missing(target_value, source_value);
                } else if target_value.is_array() && source_value.is_array() {
                    let target_items = target_value.as_array_mut().unwrap();
                    if let Some(source_items) = source_value.as_array() {
                        for item in source_items {
                            if !target_items.contains(item) {
                                target_items.push(item.clone());
                                changed += 1;
                            }
                        }
                    }
                }
            }
        }
    }
    changed
}

fn merge_settings_file(
    source_root: &Path,
    target_root: &Path,
    backup_root: &Path,
    report: &mut DirectionReport,
) -> Result<(), String> {
    let source_path = source_root.join("settings.json");
    let target_path = target_root.join("settings.json");
    if !source_path.is_file() || is_symlink(&source_path) {
        return Ok(());
    }
    if !target_path.is_file() || is_symlink(&target_path) {
        return Ok(());
    }
    let source_bytes = fs::read(&source_path)
        .map_err(|error| format!("读取来源 settings.json 失败: {error}"))?;
    let source: serde_json::Value = serde_json::from_slice(&source_bytes)
        .map_err(|error| format!("解析来源 settings.json 失败: {error}"))?;
    let target_bytes = fs::read(&target_path)
        .map_err(|error| format!("读取目标 settings.json 失败: {error}"))?;
    let mut target: serde_json::Value = serde_json::from_slice(&target_bytes)
        .map_err(|error| format!("解析目标 settings.json 失败: {error}"))?;
    let changed = merge_json_missing(&mut target, &source);
    if changed == 0 {
        return Ok(());
    }
    backup_target_file(&target_path, backup_root, "settings.json")?;
    write_json_atomic(&target_path, &target)?;
    report.merged_settings += changed;
    report.rollback_items.push(format!("settings.json(items={changed})"));
    Ok(())
}

/// 全局规则与人设：`AGENTS.md` / `SOUL.md` / `IDENTITY.md` / `USER.md` / `BOOTSTRAP.md` /
/// `MEMORY.md` 以及 `rules/**`，只补缺不覆盖；`CREDENTIALS.md` 凭据不同步。
fn sync_global_rules(
    source_root: &Path,
    target_root: &Path,
    report: &mut DirectionReport,
) -> Result<(), String> {
    for name in GLOBAL_RULE_FILES {
        let source_path = source_root.join(name);
        if !source_path.is_file() || is_symlink(&source_path) {
            continue;
        }
        let target_path = target_root.join(name);
        if target_path.exists() {
            report.skipped_existing += 1;
            continue;
        }
        fs::copy(&source_path, &target_path)
            .map_err(|error| format!("复制规则文件失败 {name}: {error}"))?;
        report.copied_rule_files += 1;
        report.rollback_items.push(format!("rules/{name}"));
    }

    let source_rules = source_root.join("rules");
    if !source_rules.is_dir() || is_symlink(&source_rules) {
        return Ok(());
    }
    let mut stack: Vec<PathBuf> = vec![PathBuf::new()];
    while let Some(relative_dir) = stack.pop() {
        let current = if relative_dir.as_os_str().is_empty() {
            source_rules.clone()
        } else {
            source_rules.join(&relative_dir)
        };
        let entries = match fs::read_dir(&current) {
            Ok(entries) => entries,
            Err(_) => continue,
        };
        for entry in entries.flatten() {
            let name = entry.file_name();
            if name.to_string_lossy().starts_with('.') {
                continue;
            }
            let path = entry.path();
            if is_symlink(&path) {
                continue;
            }
            let relative = relative_dir.join(&name);
            if path.is_dir() {
                stack.push(relative);
                continue;
            }
            if !path.is_file() {
                continue;
            }
            let target_path = target_root.join("rules").join(&relative);
            if target_path.exists() {
                report.skipped_existing += 1;
                continue;
            }
            if let Some(parent) = target_path.parent() {
                fs::create_dir_all(parent)
                    .map_err(|error| format!("创建 rules 目录失败: {error}"))?;
            }
            fs::copy(&path, &target_path).map_err(|error| {
                format!("复制规则文件失败 {}: {error}", relative.display())
            })?;
            report.copied_rule_files += 1;
            report.rollback_items.push(format!(
                "rules/{}",
                relative.to_string_lossy().replace('\\', "/")
            ));
        }
    }
    Ok(())
}

/// 侧栏 / 启动路由：来源 uid 目录下的文件复制到目标 uid 同名目录，只补缺。
fn sync_sidebar(
    source_root: &Path,
    target_root: &Path,
    source_uid: &str,
    target_uid: &str,
    report: &mut DirectionReport,
) -> Result<(), String> {
    let source_dir = source_root.join(source_uid);
    if !source_dir.is_dir() || is_symlink(&source_dir) {
        return Ok(());
    }
    let target_dir = target_root.join(target_uid);
    let entries = fs::read_dir(&source_dir).map_err(|error| format!("读取侧栏目录失败: {error}"))?;
    for entry in entries {
        let entry = entry.map_err(|error| error.to_string())?;
        let path = entry.path();
        if is_symlink(&path) || !path.is_file() {
            continue;
        }
        let name = entry.file_name();
        let name_str = name.to_string_lossy().to_string();
        if name_str.starts_with("settings.json.cross-edition-sync-") {
            continue;
        }
        let target_path = target_dir.join(&name);
        if target_path.exists() {
            report.skipped_existing += 1;
            continue;
        }
        fs::create_dir_all(&target_dir)
            .map_err(|error| format!("创建目标 uid 目录失败: {error}"))?;
        fs::copy(&path, &target_path)
            .map_err(|error| format!("复制侧栏文件失败 {name_str}: {error}"))?;
        report.copied_sidebar_files += 1;
        report.rollback_items.push(format!("sidebar/{name_str}"));
    }
    Ok(())
}

fn table_exists(connection: &Connection, table: &str) -> Result<bool, (String, String)> {
    connection
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = ?1)",
            [table],
            |row| row.get::<_, bool>(0),
        )
        .map_err(|error| step_error(format!("table_exists:{table}"), error))
}

fn table_columns(connection: &Connection, table: &str) -> Result<Vec<String>, (String, String)> {
    // table 只来自本模块常量，不接受外部输入。
    let sql = format!("PRAGMA table_info({table})");
    let mut statement = connection
        .prepare(&sql)
        .map_err(|error| step_error(format!("table_columns:{table}"), error))?;
    let rows = statement
        .query_map([], |row| row.get::<_, String>(1))
        .map_err(|error| step_error(format!("table_columns:{table}"), error))?;
    let mut columns = Vec::new();
    for row in rows {
        columns.push(
            row.map_err(|error| step_error(format!("table_columns:{table}"), error))?,
        );
    }
    Ok(columns)
}

/// 历史错挂自愈：把目标库中 user_id / owner_user_id 等于 Cockpit 内部账号 id 的行改成客户端真实 uid。
fn heal_legacy_owner_ids(
    target: &Connection,
    target_uid: &str,
    legacy_uid: &str,
    report: &mut DirectionReport,
) -> StepResult {
    const TARGETS: [(&str, &str); 3] = [
        ("sessions", "user_id"),
        ("spaces", "user_id"),
        ("automations", "owner_user_id"),
    ];
    for (table, column) in TARGETS {
        if !table_exists(target, table)? {
            continue;
        }
        let columns = table_columns(target, table)?;
        if !columns.iter().any(|name| name == column) {
            continue;
        }
        let sql = format!("UPDATE \"{table}\" SET \"{column}\" = ?1 WHERE \"{column}\" = ?2");
        let updated = target
            .execute(&sql, rusqlite::params![target_uid, legacy_uid])
            .map_err(|error| step_error(format!("heal:{table}"), error))?;
        if updated > 0 {
            report.healed_misattributed_rows += updated;
            report.rollback_items.push(format!(
                "healed/{table}.{column}:{legacy_uid}->{target_uid}({updated})"
            ));
            logger::log_info(&format!(
                "[WorkBuddy Cross-Edition Sync] 修正历史错挂 {table}.{column}: {updated} 行 {legacy_uid} -> {target_uid}"
            ));
        }
    }
    Ok(())
}

/// 来源过滤：软删 / 云端 / 团队来源会话不参与跨版同步；本地试聊（is_playground）同样属于用户对话，必须同步。
fn session_filter_where(source_columns: &[String]) -> String {
    let has = |name: &str| source_columns.iter().any(|column| column == name);
    let mut parts = Vec::new();
    if has("deleted_at") {
        parts.push("deleted_at IS NULL".to_string());
    }
    if has("transport") {
        parts.push("transport = 'local'".to_string());
    }
    if has("conversation_origin") {
        parts.push(
            "(conversation_origin IS NULL OR conversation_origin NOT IN \
             ('teams', 'teams_scheduler', 'workbuddy-deploy'))"
                .to_string(),
        );
    }
    if parts.is_empty() {
        String::new()
    } else {
        format!(" WHERE {}", parts.join(" AND "))
    }
}

fn value_text(value: &Value) -> Option<String> {
    match value {
        Value::Text(text) => Some(text.clone()),
        Value::Integer(number) => Some(number.to_string()),
        Value::Real(number) => Some(number.to_string()),
        Value::Null | Value::Blob(_) => None,
    }
}

/// 按列交集动态拼 INSERT：兼容两版 sessions(45/42)、spaces(17/16)、space_folders(5/3) 的列差异。
///
/// 返回新增行的主键文本（按 `key_columns` 顺序）；已存在的键计入 `skipped_existing`。
#[allow(clippy::too_many_arguments)]
fn sync_table_by_key(
    source: &Connection,
    target: &Transaction<'_>,
    table: &str,
    key_columns: &[&str],
    target_uid: &str,
    uid_columns: &[&str],
    extra_where: &str,
    added_counter: &mut usize,
    skipped_counter: &mut usize,
) -> Result<Vec<Vec<String>>, (String, String)> {
    let source_columns = table_columns(source, table)?;
    let target_columns = table_columns(target, table)?;
    if key_columns
        .iter()
        .any(|key| !source_columns.iter().any(|column| column == key))
        || key_columns
            .iter()
            .any(|key| !target_columns.iter().any(|column| column == key))
    {
        return Ok(Vec::new());
    }

    // 目标列中只插入来源也有的列；归属 uid 列例外，由目标 uid 提供值。
    let insert_columns: Vec<String> = target_columns
        .iter()
        .filter(|column| {
            source_columns.contains(column) || uid_columns.contains(&column.as_str())
        })
        .cloned()
        .collect();
    let select_columns: Vec<&String> = insert_columns
        .iter()
        .filter(|column| source_columns.contains(column))
        .collect();
    if select_columns.is_empty() {
        return Ok(Vec::new());
    }

    let mut existing: HashSet<Vec<String>> = HashSet::new();
    {
        let key_sql = key_columns
            .iter()
            .map(|key| format!("\"{key}\""))
            .collect::<Vec<_>>()
            .join(", ");
        let mut statement = target
            .prepare(&format!("SELECT {key_sql} FROM \"{table}\""))
            .map_err(|error| step_error(format!("read_existing:{table}"), error))?;
        let rows = statement
            .query_map([], |row| {
                (0..key_columns.len())
                    .map(|index| row.get::<_, Option<Value>>(index))
                    .collect::<Result<Vec<_>, _>>()
            })
            .map_err(|error| step_error(format!("read_existing:{table}"), error))?;
        for row in rows {
            let row = row.map_err(|error| step_error(format!("read_existing:{table}"), error))?;
            let key: Option<Vec<String>> = row
                .iter()
                .map(|value| value.as_ref().and_then(value_text))
                .collect();
            if let Some(key) = key {
                existing.insert(key);
            }
        }
    }

    let select_sql = format!(
        "SELECT {} FROM \"{table}\"{extra_where}",
        select_columns
            .iter()
            .map(|column| format!("\"{column}\""))
            .collect::<Vec<_>>()
            .join(", ")
    );
    let insert_sql = format!(
        "INSERT INTO \"{table}\" ({}) VALUES ({})",
        insert_columns
            .iter()
            .map(|column| format!("\"{column}\""))
            .collect::<Vec<_>>()
            .join(", "),
        vec!["?"; insert_columns.len()].join(", ")
    );

    let key_indexes: Vec<usize> = key_columns
        .iter()
        .map(|key| select_columns.iter().position(|column| column.as_str() == *key))
        .collect::<Option<Vec<_>>>()
        .ok_or_else(|| step_error(format!("key_index:{table}"), "键列未进入交集"))?;
    let select_positions: std::collections::HashMap<&str, usize> = select_columns
        .iter()
        .enumerate()
        .map(|(index, column)| (column.as_str(), index))
        .collect();

    let mut statement = source
        .prepare(&select_sql)
        .map_err(|error| step_error(format!("select_source:{table}"), error))?;
    let rows = statement
        .query_map([], |row| {
            (0..select_columns.len())
                .map(|index| row.get::<_, Value>(index))
                .collect::<Result<Vec<_>, _>>()
        })
        .map_err(|error| step_error(format!("select_source:{table}"), error))?;

    let mut added = Vec::new();
    for row in rows {
        let values = row.map_err(|error| step_error(format!("select_source:{table}"), error))?;
        let key: Option<Vec<String>> = key_indexes
            .iter()
            .map(|index| values.get(*index).and_then(value_text))
            .collect();
        let Some(key) = key else {
            *skipped_counter += 1;
            continue;
        };
        if existing.contains(&key) {
            *skipped_counter += 1;
            continue;
        }
        let mut params: Vec<Value> = Vec::with_capacity(insert_columns.len());
        for column in &insert_columns {
            let value = if uid_columns.iter().any(|uid_column| *uid_column == column.as_str()) {
                // 绝不复制来源 uid，一律改写为目标版当前 uid。
                Value::Text(target_uid.to_string())
            } else {
                select_positions
                    .get(column.as_str())
                    .and_then(|index| values.get(*index))
                    .cloned()
                    .unwrap_or(Value::Null)
            };
            params.push(value);
        }
        target
            .execute(&insert_sql, rusqlite::params_from_iter(params))
            .map_err(|error| step_error(format!("insert:{table}"), error))?;
        existing.insert(key.clone());
        *added_counter += 1;
        added.push(key);
    }
    Ok(added)
}

/// 判断路径任一组件是否命中禁复制清单；正常 `<id>.jsonl` 必须返回 false。
pub fn is_forbidden_sync_path(path: &Path) -> bool {
    for component in path.components() {
        let Component::Normal(raw) = component else {
            continue;
        };
        let name = raw.to_string_lossy().to_ascii_lowercase();
        if name == "auth" || name.starts_with("device-id") || name.contains("logout") {
            return true;
        }
        if name.starts_with("edge-sync-mapping-v4.db") {
            return true;
        }
        if name.ends_with(".json.bak") || name.ends_with(".db.bak") {
            return true;
        }
        if FORBIDDEN_SYNC_PATH_NAMES
            .iter()
            .any(|forbidden| name == *forbidden)
        {
            return true;
        }
    }
    false
}

fn is_symlink(path: &Path) -> bool {
    fs::symlink_metadata(path)
        .map(|metadata| metadata.file_type().is_symlink())
        .unwrap_or(false)
}

/// 只匹配 `<id>.jsonl` / `<id>.meta.json` 等本会话伴随文件，不把
/// `subagents/agent-<uuid>.jsonl` 之类的 uuid 误当会话正文。
fn is_body_file_name(name: &str, id: &str) -> bool {
    BODY_SUFFIXES
        .iter()
        .any(|suffix| name == format!("{id}{suffix}"))
}

/// 在 `projects/` 下递归找 `<id>` 所在 slug；按 id 匹配，绝不用 cwd 推导。
fn find_session_slug(projects_root: &Path, id: &str) -> Option<PathBuf> {
    let jsonl_name = format!("{id}.jsonl");
    let mut stack = vec![projects_root.to_path_buf()];
    let mut fallback: Option<PathBuf> = None;
    while let Some(dir) = stack.pop() {
        let entries = match fs::read_dir(&dir) {
            Ok(entries) => entries,
            Err(_) => continue,
        };
        let mut children = Vec::new();
        for entry in entries.flatten() {
            let path = entry.path();
            if is_symlink(&path) {
                continue;
            }
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            let relative = path
                .strip_prefix(projects_root)
                .unwrap_or(path.as_path())
                .to_path_buf();
            if is_forbidden_sync_path(&relative) {
                continue;
            }
            if path.is_dir() {
                if name == id {
                    fallback = Some(dir.clone());
                }
                children.push(path);
            } else if name == jsonl_name {
                return Some(dir);
            } else if is_body_file_name(&name, id) && fallback.is_none() {
                fallback = Some(dir.clone());
            }
        }
        stack.extend(children);
    }
    fallback
}

fn copy_dir_missing_files(
    source: &Path,
    target: &Path,
    projects_root: &Path,
    copied: &mut usize,
    skipped: &mut usize,
) -> Result<(), String> {
    fs::create_dir_all(target).map_err(|error| error.to_string())?;
    for entry in fs::read_dir(source).map_err(|error| error.to_string())? {
        let entry = entry.map_err(|error| error.to_string())?;
        let path = entry.path();
        if is_symlink(&path) {
            continue;
        }
        let relative = path
            .strip_prefix(projects_root)
            .unwrap_or(path.as_path())
            .to_path_buf();
        if is_forbidden_sync_path(&relative) {
            continue;
        }
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        let destination = target.join(name.as_ref());
        if path.is_dir() {
            copy_dir_missing_files(&path, &destination, projects_root, copied, skipped)?;
        } else if path.is_file() {
            if destination.exists() {
                *skipped += 1;
                continue;
            }
            if let Some(parent) = destination.parent() {
                fs::create_dir_all(parent).map_err(|error| error.to_string())?;
            }
            fs::copy(&path, &destination).map_err(|error| error.to_string())?;
            *copied += 1;
        }
    }
    Ok(())
}

fn copy_session_bodies(
    source_root: &Path,
    target_root: &Path,
    session_ids: &[String],
    copied: &mut usize,
    skipped: &mut usize,
) -> Result<(), String> {
    if session_ids.is_empty() {
        return Ok(());
    }
    let source_projects = source_root.join("projects");
    let target_projects = target_root.join("projects");
    if !source_projects.is_dir() {
        return Ok(());
    }
    fs::create_dir_all(&target_projects).map_err(|error| error.to_string())?;

    for id in session_ids {
        if id.is_empty() || id.contains('/') || id.contains('\\') || is_forbidden_sync_path(Path::new(id)) {
            continue;
        }
        let Some(source_slug) = find_session_slug(&source_projects, id) else {
            continue;
        };
        let target_slug = find_session_slug(&target_projects, id).unwrap_or_else(|| {
            let relative = source_slug
                .strip_prefix(&source_projects)
                .unwrap_or(source_slug.as_path());
            target_projects.join(relative)
        });
        if is_forbidden_sync_path(
            target_slug
                .strip_prefix(&target_projects)
                .unwrap_or(target_slug.as_path()),
        ) {
            continue;
        }
        session_transfer::reject_symlink_if_exists(&source_slug)
            .map_err(|error| error.to_string())?;

        let mut files = Vec::new();
        let mut dirs = Vec::new();
        for entry in fs::read_dir(&source_slug).map_err(|error| error.to_string())? {
            let entry = entry.map_err(|error| error.to_string())?;
            let path = entry.path();
            if is_symlink(&path) {
                continue;
            }
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            if path.is_dir() && name == id.as_str() {
                dirs.push(path);
            } else if path.is_file()
                && is_body_file_name(&name, id)
                && !is_forbidden_sync_path(Path::new(name.as_ref()))
            {
                files.push(path);
            }
        }
        for file in files {
            let name = file.file_name().unwrap_or_default().to_os_string();
            let destination = target_slug.join(name);
            session_transfer::reject_symlink_if_exists(&destination)
                .map_err(|error| error.to_string())?;
            if destination.exists() {
                *skipped += 1;
                continue;
            }
            if let Some(parent) = destination.parent() {
                fs::create_dir_all(parent).map_err(|error| error.to_string())?;
            }
            fs::copy(&file, &destination).map_err(|error| error.to_string())?;
            *copied += 1;
        }
        for dir in dirs {
            let name = dir.file_name().unwrap_or_default().to_os_string();
            let destination = target_slug.join(name);
            copy_dir_missing_files(&dir, &destination, &source_projects, copied, skipped)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    static COUNTER: AtomicU64 = AtomicU64::new(0);

    struct TempDir(PathBuf);
    impl TempDir {
        fn new() -> Self {
            let id = COUNTER.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!(
                "cockpit-cross-edition-sync-{}-{}-{id}",
                std::process::id(),
                session_transfer::operation_id()
            ));
            fs::create_dir_all(&path).unwrap();
            Self(path)
        }
        fn path(&self) -> &Path {
            &self.0
        }
    }
    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn create_db(root: &Path, edition_columns: &[&str]) -> Connection {
        fs::create_dir_all(root).unwrap();
        let db = Connection::open(root.join("workbuddy.db")).unwrap();
        db.execute_batch(
            "CREATE TABLE sessions (
                id TEXT PRIMARY KEY,
                user_id TEXT NOT NULL,
                deleted_at INTEGER,
                transport TEXT,
                is_playground INTEGER,
                conversation_origin TEXT,
                space_id TEXT,
                cwd TEXT,
                title TEXT
             );
             CREATE TABLE spaces (
                id TEXT PRIMARY KEY,
                user_id TEXT NOT NULL,
                name TEXT,
                deleted_at INTEGER
             );
             CREATE TABLE space_folders (
                id TEXT,
                space_id TEXT,
                path TEXT,
                sort_order INTEGER
             );
             CREATE TABLE automations (
                id TEXT PRIMARY KEY,
                name TEXT,
                prompt TEXT,
                owner_user_id TEXT,
                owner_status TEXT,
                deleted_at INTEGER,
                schedule_type TEXT
             );",
        )
        .unwrap();
        for column in edition_columns {
            db.execute(
                &format!("ALTER TABLE sessions ADD COLUMN {column} TEXT"),
                [],
            )
            .unwrap();
        }
        db
    }

    fn insert_session(db: &Connection, id: &str, uid: &str, extra_columns: &[&str]) {
        let mut columns = vec![
            "id",
            "user_id",
            "deleted_at",
            "transport",
            "is_playground",
            "conversation_origin",
        ];
        columns.extend_from_slice(extra_columns);
        let placeholders = vec!["?"; columns.len()].join(", ");
        let sql = format!(
            "INSERT INTO sessions ({}) VALUES ({placeholders})",
            columns.join(", ")
        );
        let mut params: Vec<rusqlite::types::Value> = vec![
            Value::Text(id.to_string()),
            Value::Text(uid.to_string()),
            Value::Null,
            Value::Text("local".to_string()),
            Value::Integer(0),
            Value::Null,
        ];
        params.extend(extra_columns.iter().map(|_| Value::Text("{}".to_string())));
        db.execute(&sql, rusqlite::params_from_iter(params)).unwrap();
    }

    /// 真正不可触碰的登录态 / 设备身份 / 运行态文件（见 FORBIDDEN_SYNC_PATH_NAMES 各项理由）。
    fn snapshot_protected_files(root: &Path) -> Vec<(PathBuf, Vec<u8>)> {
        let files = [
            "workbuddy-desktop.info",
            "workbuddy-desktop-ai.info",
            "mcp.json.bak",
            "mcp-approvals.json",
            "system-ca-bundle.pem",
            "user-state.json",
            "device-id",
            "device-id.machine",
            "logout-marker",
            "edge-sync-mapping-v4.db",
            "CREDENTIALS.md",
        ];
        let mut result = Vec::new();
        for name in files {
            let path = root.join(name);
            fs::write(&path, format!("sentinel-{name}")).unwrap();
            result.push((path.clone(), fs::read(&path).unwrap()));
        }
        let auth_dir = root.join("auth");
        fs::create_dir_all(&auth_dir).unwrap();
        let auth_file = auth_dir.join("token.json");
        fs::write(&auth_file, "auth-sentinel").unwrap();
        result.push((auth_file, b"auth-sentinel".to_vec()));
        for dir in ["remote", "remote-state"] {
            let path = root.join(dir);
            fs::create_dir_all(&path).unwrap();
            let file = path.join("payload.bin");
            fs::write(&file, dir.as_bytes()).unwrap();
            result.push((file, dir.as_bytes().to_vec()));
        }
        result
    }

    #[test]
    fn blacklist_rejects_auth_domain_device_plugin_paths() {
        for name in FORBIDDEN_SYNC_PATH_NAMES {
            assert!(
                is_forbidden_sync_path(Path::new(name)),
                "禁复制清单项未被拒绝: {name}"
            );
        }
        for name in [
            "settings.json.bak",
            "models.json.bak",
            "device-id.json",
            "device-id.machine",
            "logout-marker",
            "auth/token.json",
            "edge-sync-mapping-v4.db-wal",
            "edge-sync-mapping-v4.db-shm",
            "connectors/config.json",
        ] {
            assert!(
                is_forbidden_sync_path(Path::new(name)),
                "危险路径未被拒绝: {name}"
            );
        }
        assert!(!is_forbidden_sync_path(Path::new("c-Users-alice/abc-123.jsonl")));
        assert!(!is_forbidden_sync_path(Path::new("abc-123.acp-session.json")));
        assert!(!is_forbidden_sync_path(Path::new("abc-123.meta.json")));
        assert!(!is_forbidden_sync_path(Path::new("abc-123/subagents/agent-456.jsonl")));
        // 已从禁复制清单移出、改由专用步骤只补缺合并的项。
        for name in [
            "AGENTS.md",
            "SOUL.md",
            "rules/team.md",
            "skills/demo/SKILL.md",
            "experts/custom/u/experts.json",
        ] {
            assert!(
                !is_forbidden_sync_path(Path::new(name)),
                "应允许专用步骤处理: {name}"
            );
        }
    }

    #[test]
    fn auth_and_device_files_are_never_touched() {
        let source = TempDir::new();
        let target = TempDir::new();
        let backup = TempDir::new();
        let source_db = create_db(source.path(), &[]);
        let target_db = create_db(target.path(), &[]);
        insert_session(&source_db, "s-auth", "source-uid", &[]);
        drop(source_db);
        drop(target_db);
        let before_source = snapshot_protected_files(source.path());
        let before_target = snapshot_protected_files(target.path());

        let mut report = DirectionReport::default();
        let mut failures = Vec::new();
        sync_direction_with_backup_root(
            source.path(),
            target.path(),
            Some("source-uid"),
            Some("target-uid"),
            None,
            "cn_to_ai",
            backup.path(),
            &mut report,
            &mut failures,
        );
        assert_eq!(report.added_sessions, 1);
        for (path, bytes) in before_source.iter().chain(before_target.iter()) {
            assert_eq!(&fs::read(path).unwrap(), bytes, "文件被改动: {}", path.display());
        }
    }

    #[test]
    fn sync_is_incremental_and_idempotent_in_both_directions() {
        let cn = TempDir::new();
        let ai = TempDir::new();
        let backup = TempDir::new();
        let cn_db = create_db(cn.path(), &["goal_json", "pin_order", "artifact_storage"]);
        let ai_db = create_db(ai.path(), &[]);
        insert_session(
            &cn_db,
            "s-1",
            "cn-uid",
            &["goal_json", "pin_order", "artifact_storage"],
        );
        drop(cn_db);
        drop(ai_db);

        let mut first = DirectionReport::default();
        let mut failures = Vec::new();
        sync_direction_with_backup_root(
            cn.path(),
            ai.path(),
            Some("cn-uid"),
            Some("ai-uid"),
            None,
            "cn_to_ai",
            backup.path(),
            &mut first,
            &mut failures,
        );
        assert_eq!(first.added_sessions, 1);

        let mut second = DirectionReport::default();
        sync_direction_with_backup_root(
            cn.path(),
            ai.path(),
            Some("cn-uid"),
            Some("ai-uid"),
            None,
            "cn_to_ai",
            backup.path(),
            &mut second,
            &mut failures,
        );
        assert_eq!(second.added_sessions, 0);
        assert_eq!(second.skipped_existing, 1);

        let ai_db = Connection::open(ai.path().join("workbuddy.db")).unwrap();
        let uid: String = ai_db
            .query_row(
                "SELECT user_id FROM sessions WHERE id = 's-1'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(uid, "ai-uid");
        drop(ai_db);

        let mut reverse = DirectionReport::default();
        sync_direction_with_backup_root(
            ai.path(),
            cn.path(),
            Some("ai-uid"),
            Some("cn-uid"),
            None,
            "ai_to_cn",
            backup.path(),
            &mut reverse,
            &mut failures,
        );
        assert_eq!(reverse.added_sessions, 0, "同一会话反向同步也不应重复插入");
    }

    #[test]
    fn column_difference_uses_runtime_intersection() {
        let source = TempDir::new();
        let target = TempDir::new();
        let backup = TempDir::new();
        let source_db = create_db(
            source.path(),
            &["goal_json", "pin_order", "artifact_storage"],
        );
        let target_db = create_db(target.path(), &[]);
        source_db
            .execute(
                "INSERT INTO spaces (id, user_id, name, deleted_at) VALUES ('sp-1','src', 'n', NULL)",
                [],
            )
            .unwrap();
        source_db
            .execute(
                "INSERT INTO space_folders (id, space_id, path, sort_order) VALUES ('f-1','sp-1','/p',0)",
                [],
            )
            .unwrap();
        insert_session(
            &source_db,
            "s-diff",
            "src",
            &["goal_json", "pin_order", "artifact_storage"],
        );
        drop(source_db);
        drop(target_db);

        let mut report = DirectionReport::default();
        let mut failures = Vec::new();
        sync_direction_with_backup_root(
            source.path(),
            target.path(),
            Some("src"),
            Some("dst-uid"),
            None,
            "cn_to_ai",
            backup.path(),
            &mut report,
            &mut failures,
        );
        assert!(failures.is_empty(), "列差异不应导致失败: {failures:?}");
        assert_eq!(report.added_sessions, 1);
        assert_eq!(report.added_space_rows, 1);
        assert_eq!(report.added_space_folders, 1);
    }

    #[test]
    fn body_files_are_located_by_id_across_slug_case_difference() {
        let source = TempDir::new();
        let target = TempDir::new();
        let backup = TempDir::new();
        let source_db = create_db(source.path(), &[]);
        let target_db = create_db(target.path(), &[]);
        insert_session(&source_db, "s-body", "src", &[]);
        drop(source_db);
        drop(target_db);

        let source_slug = source.path().join("projects").join("c-Users-alice-lower");
        fs::create_dir_all(&source_slug).unwrap();
        fs::write(source_slug.join("s-body.jsonl"), "body-content").unwrap();
        fs::write(source_slug.join("s-body.meta.json"), "meta").unwrap();
        let target_slug = target.path().join("projects").join("C-Users-alice-UPPER");
        fs::create_dir_all(&target_slug).unwrap();
        fs::write(target_slug.join("s-body.meta.json"), "existing-meta").unwrap();

        let mut report = DirectionReport::default();
        let mut failures = Vec::new();
        sync_direction_with_backup_root(
            source.path(),
            target.path(),
            Some("src"),
            Some("dst-uid"),
            None,
            "cn_to_ai",
            backup.path(),
            &mut report,
            &mut failures,
        );
        assert!(failures.is_empty(), "正文按 id 匹配不应失败: {failures:?}");
        assert_eq!(fs::read_to_string(target_slug.join("s-body.jsonl")).unwrap(), "body-content");
        assert_eq!(fs::read_to_string(target_slug.join("s-body.meta.json")).unwrap(), "existing-meta");
    }

    #[test]
    fn soft_deleted_cloud_and_teams_sessions_are_excluded_but_playground_included() {
        let source = TempDir::new();
        let target = TempDir::new();
        let backup = TempDir::new();
        let db = create_db(source.path(), &[]);
        create_db(target.path(), &[]);
        for (id, deleted, transport, playground, origin) in [
            ("s-ok", "NULL", "'local'", "0", "NULL"),
            ("s-deleted", "123", "'local'", "0", "NULL"),
            ("s-cloud", "NULL", "'cloud'", "0", "NULL"),
            ("s-play", "NULL", "'local'", "1", "NULL"),
            ("s-teams", "NULL", "'local'", "0", "'teams'"),
            ("s-scheduler", "NULL", "'local'", "0", "'teams_scheduler'"),
            ("s-deploy", "NULL", "'local'", "0", "'workbuddy-deploy'"),
        ] {
            db.execute(
                &format!(
                    "INSERT INTO sessions (id, user_id, deleted_at, transport, is_playground, conversation_origin)
                     VALUES ('{id}', 'src', {deleted}, {transport}, {playground}, {origin})"
                ),
                [],
            )
            .unwrap();
        }
        drop(db);

        let mut report = DirectionReport::default();
        let mut failures = Vec::new();
        sync_direction_with_backup_root(
            source.path(),
            target.path(),
            Some("src"),
            Some("dst-uid"),
            None,
            "cn_to_ai",
            backup.path(),
            &mut report,
            &mut failures,
        );
        assert_eq!(report.added_sessions, 2);
        let target_db = Connection::open(target.path().join("workbuddy.db")).unwrap();
        let ids: Vec<String> = target_db
            .prepare("SELECT id FROM sessions ORDER BY id")
            .unwrap()
            .query_map([], |row| row.get(0))
            .unwrap()
            .map(|row| row.unwrap())
            .collect();
        assert_eq!(ids, vec!["s-ok".to_string(), "s-play".to_string()]);
    }

    #[test]
    fn missing_target_uid_skips_direction_and_records_failure() {
        let source = TempDir::new();
        let target = TempDir::new();
        let backup = TempDir::new();
        let db = create_db(source.path(), &[]);
        insert_session(&db, "s-1", "src", &[]);
        drop(db);
        create_db(target.path(), &[]);

        let mut report = DirectionReport::default();
        let mut failures = Vec::new();
        sync_direction_with_backup_root(
            source.path(),
            target.path(),
            Some("src"),
            None,
            None,
            "cn_to_ai",
            backup.path(),
            &mut report,
            &mut failures,
        );
        assert_eq!(report.added_sessions, 0);
        assert_eq!(failures.len(), 1);
        assert_eq!(failures[0].item, "target_uid");
        assert!(failures[0].reason.contains("跳过"));
    }

    #[test]
    fn source_root_missing_records_failure_without_abort() {
        let source = TempDir::new();
        let target = TempDir::new();
        let backup = TempDir::new();
        create_db(target.path(), &[]);
        let mut report = DirectionReport::default();
        let mut failures = Vec::new();
        sync_direction_with_backup_root(
            &source.path().join("missing"),
            target.path(),
            Some("src"),
            Some("dst-uid"),
            None,
            "cn_to_ai",
            backup.path(),
            &mut report,
            &mut failures,
        );
        assert_eq!(failures.len(), 1);
        assert_eq!(failures[0].item, "source_db");
    }

    #[test]
    fn automations_experts_skills_settings_rules_and_sidebar_sync_both_directions() {
        let cn = TempDir::new();
        let ai = TempDir::new();
        let backup = TempDir::new();
        let cn_db = create_db(cn.path(), &[]);
        let ai_db = create_db(ai.path(), &[]);
        cn_db
            .execute(
                "INSERT INTO automations (id, name, prompt, owner_user_id, owner_status, deleted_at, schedule_type)
                 VALUES ('auto-1', '晨报', '汇总', 'cn-uid', 'active', NULL, 'daily'),
                        ('auto-del', '已删', '', 'cn-uid', 'active', 123, 'daily')",
                [],
            )
            .unwrap();
        drop(cn_db);
        drop(ai_db);

        // 专家列表 + 插件包 + installed_plugins.json
        let cn_experts = cn.path().join("experts").join("custom").join("cn-uid");
        fs::create_dir_all(&cn_experts).unwrap();
        fs::write(cn_experts.join("experts.json"), r#"["expert-a","expert-b"]"#).unwrap();
        let cn_pkg = cn
            .path()
            .join("plugins")
            .join("cache")
            .join("my-experts")
            .join("expert-a")
            .join("1.0.0");
        fs::create_dir_all(&cn_pkg).unwrap();
        fs::write(cn_pkg.join("plugin.json"), r#"{"id":"expert-a"}"#).unwrap();
        let cn_install_path = cn_pkg.to_string_lossy().to_string();
        fs::write(
            cn.path().join("plugins").join("installed_plugins.json"),
            format!(
                r#"{{"version":1,"plugins":{{"expert-a@my-experts":[{{"scope":"user","installPath":"{}","version":"1.0.0"}}]}}}}"#,
                cn_install_path.replace('\\', "\\\\")
            ),
        )
        .unwrap();

        // 技能
        fs::create_dir_all(cn.path().join("skills").join("skill-a")).unwrap();
        fs::write(cn.path().join("skills").join("skill-a").join("SKILL.md"), "a").unwrap();
        fs::create_dir_all(ai.path().join("skills").join("skill-keep")).unwrap();
        fs::write(ai.path().join("skills").join("skill-keep").join("SKILL.md"), "keep").unwrap();

        // 设置
        fs::write(
            cn.path().join("settings.json"),
            r#"{"skillOverrides":{"a":"user-invocable-only"},"permissions":{"allow":["*"],"ask":[]},"claw":{"users":{"cn-uid":{"x":1}}},"cnOnly":true,"sandbox":{"networkDenyAllMigrated":true}}"#,
        )
        .unwrap();
        fs::write(
            ai.path().join("settings.json"),
            r#"{"skillOverrides":{"a":"keep"},"permissions":{"allow":["read"]},"aiOnly":1}"#,
        )
        .unwrap();

        // 全局规则 + 人设
        fs::write(cn.path().join("AGENTS.md"), "cn-agents").unwrap();
        fs::write(cn.path().join("SOUL.md"), "cn-soul").unwrap();
        fs::create_dir_all(cn.path().join("rules").join("nested")).unwrap();
        fs::write(cn.path().join("rules").join("nested").join("r1.md"), "r1").unwrap();
        fs::write(cn.path().join("rules").join("r2.md"), "r2").unwrap();
        fs::write(cn.path().join("CREDENTIALS.md"), "secret").unwrap();
        fs::write(ai.path().join("AGENTS.md"), "ai-agents").unwrap();

        // 侧栏
        fs::create_dir_all(cn.path().join("cn-uid")).unwrap();
        fs::write(cn.path().join("cn-uid").join("sidebar-list-snapshot.json"), "[]").unwrap();
        fs::write(cn.path().join("cn-uid").join("startup-route.json"), "{}").unwrap();

        let mut report = DirectionReport::default();
        let mut failures = Vec::new();
        sync_direction_with_backup_root(
            cn.path(),
            ai.path(),
            Some("cn-uid"),
            Some("ai-uid"),
            None,
            "cn_to_ai",
            backup.path(),
            &mut report,
            &mut failures,
        );
        assert!(failures.is_empty(), "补齐同步不应有失败: {failures:?}");
        assert_eq!(report.added_automations, 1);
        assert_eq!(report.added_expert_ids, 2);
        assert!(report.copied_expert_packages >= 1);
        assert_eq!(report.registered_experts, 1);
        assert_eq!(report.copied_skills, 1);
        assert!(report.merged_settings > 0);
        // AGENTS.md 目标已存在不覆盖；SOUL.md + rules/nested/r1.md + rules/r2.md 共 3 个补齐。
        assert_eq!(report.copied_rule_files, 3);
        assert_eq!(report.copied_sidebar_files, 2);

        // 定时任务：owner 改写 + 软删跳过
        let ai_conn = Connection::open(ai.path().join("workbuddy.db")).unwrap();
        let auto_rows: Vec<(String, String)> = ai_conn
            .prepare("SELECT id, owner_user_id FROM automations ORDER BY id")
            .unwrap()
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
            .unwrap()
            .map(|row| row.unwrap())
            .collect();
        assert_eq!(auto_rows, vec![("auto-1".to_string(), "ai-uid".to_string())]);
        drop(ai_conn);

        // 专家列表 / 包 / 登记
        let ai_experts_file = ai.path().join("experts").join("custom").join("ai-uid").join("experts.json");
        assert_eq!(
            read_expert_id_array(&ai_experts_file).unwrap(),
            vec!["expert-a".to_string(), "expert-b".to_string()]
        );
        assert!(ai.path()
            .join("plugins").join("cache").join("my-experts").join("expert-a").join("1.0.0").join("plugin.json")
            .is_file());
        let registry: serde_json::Value = serde_json::from_slice(
            &fs::read(ai.path().join("plugins").join("installed_plugins.json")).unwrap(),
        )
        .unwrap();
        let install_path = registry["plugins"]["expert-a@my-experts"][0]["installPath"]
            .as_str()
            .unwrap();
        assert!(install_path.starts_with(&ai.path().to_string_lossy().to_string()));
        assert!(!install_path.contains("cn-uid"));
        assert!(registry["plugins"].get("expert-b@my-experts").is_none(), "无包 id 不登记插件");

        // 技能：新增 skill-a，保留已有 skill-keep
        assert!(ai.path().join("skills").join("skill-a").join("SKILL.md").is_file());
        assert_eq!(
            fs::read_to_string(ai.path().join("skills").join("skill-keep").join("SKILL.md")).unwrap(),
            "keep"
        );

        // 设置：目标已有值保留，缺失键/数组元素补入，claw 不复制
        let settings: serde_json::Value =
            serde_json::from_slice(&fs::read(ai.path().join("settings.json")).unwrap()).unwrap();
        assert_eq!(settings["skillOverrides"]["a"], "keep");
        assert_eq!(settings["permissions"]["allow"], serde_json::json!(["read", "*"]));
        assert_eq!(settings["cnOnly"], true);
        assert_eq!(settings["sandbox"]["networkDenyAllMigrated"], true);
        assert_eq!(settings["aiOnly"], 1);
        assert!(settings.get("claw").is_none(), "claw 账号绑定不应跨版复制");
        assert!(backup.path().join("files").join("settings.json").is_file(), "改写前必须备份 settings.json");

        // 全局规则：缺失补齐，已有 AGENTS.md 不覆盖，CREDENTIALS.md 不复制
        assert_eq!(fs::read_to_string(ai.path().join("AGENTS.md")).unwrap(), "ai-agents");
        assert_eq!(fs::read_to_string(ai.path().join("SOUL.md")).unwrap(), "cn-soul");
        assert_eq!(fs::read_to_string(ai.path().join("rules").join("nested").join("r1.md")).unwrap(), "r1");
        assert!(ai.path().join("rules").join("r2.md").is_file());
        assert!(!ai.path().join("CREDENTIALS.md").exists());

        // 侧栏
        assert!(ai.path().join("ai-uid").join("sidebar-list-snapshot.json").is_file());
        assert!(ai.path().join("ai-uid").join("startup-route.json").is_file());

        // 回退清单落盘
        let manifest: serde_json::Value =
            serde_json::from_slice(&fs::read(backup.path().join("manifest.json")).unwrap()).unwrap();
        let items = manifest["created_items"].as_array().unwrap();
        assert!(items.iter().any(|item| item == "automations/auto-1"));
        assert!(items.iter().any(|item| item == "skills/skill-a"));
        assert!(items.iter().any(|item| item == "rules/SOUL.md"));
        assert!(items.iter().any(|item| item == "sidebar/sidebar-list-snapshot.json"));

        // 第二次执行幂等：所有新增计数为 0，目标文件不变
        let mut again = DirectionReport::default();
        sync_direction_with_backup_root(
            cn.path(),
            ai.path(),
            Some("cn-uid"),
            Some("ai-uid"),
            None,
            "cn_to_ai",
            backup.path(),
            &mut again,
            &mut failures,
        );
        assert!(failures.is_empty(), "第二次执行不应有失败: {failures:?}");
        assert_eq!(again.added_automations, 0);
        assert_eq!(again.added_expert_ids, 0);
        assert_eq!(again.copied_expert_packages, 0);
        assert_eq!(again.registered_experts, 0);
        assert_eq!(again.copied_skills, 0);
        assert_eq!(again.merged_settings, 0);
        assert_eq!(again.copied_rule_files, 0);
        assert_eq!(again.copied_sidebar_files, 0);
        assert_eq!(again.added_sessions, 0);
    }

    #[test]
    fn reverse_direction_copies_ai_rules_and_settings_into_cn_without_overwriting() {
        let cn = TempDir::new();
        let ai = TempDir::new();
        let backup = TempDir::new();
        create_db(cn.path(), &[]);
        create_db(ai.path(), &[]);

        fs::write(cn.path().join("AGENTS.md"), "cn-agents").unwrap();
        fs::write(cn.path().join("settings.json"), r#"{"permissions":{"allow":["read"]},"keep":"cn"}"#).unwrap();
        fs::write(ai.path().join("AGENTS.md"), "ai-agents").unwrap();
        fs::write(ai.path().join("settings.json"), r#"{"permissions":{"allow":["*"]},"fromAi":{"k":1}}"#).unwrap();
        fs::create_dir_all(ai.path().join("rules")).unwrap();
        fs::write(ai.path().join("rules").join("ai-rule.md"), "ai-rule").unwrap();
        fs::create_dir_all(ai.path().join("skills").join("cloudflare-workers-expert")).unwrap();
        fs::write(ai.path().join("skills").join("cloudflare-workers-expert").join("SKILL.md"), "cf").unwrap();

        let mut report = DirectionReport::default();
        let mut failures = Vec::new();
        sync_direction_with_backup_root(
            ai.path(),
            cn.path(),
            Some("ai-uid"),
            Some("cn-uid"),
            None,
            "ai_to_cn",
            backup.path(),
            &mut report,
            &mut failures,
        );
        assert!(failures.is_empty(), "反向同步不应有失败: {failures:?}");
        assert_eq!(report.copied_rule_files, 1);
        assert_eq!(report.copied_skills, 1);
        assert!(report.merged_settings > 0);
        assert_eq!(fs::read_to_string(cn.path().join("AGENTS.md")).unwrap(), "cn-agents");
        assert!(cn.path().join("rules").join("ai-rule.md").is_file());
        assert!(cn.path().join("skills").join("cloudflare-workers-expert").join("SKILL.md").is_file());
        let settings: serde_json::Value =
            serde_json::from_slice(&fs::read(cn.path().join("settings.json")).unwrap()).unwrap();
        assert_eq!(settings["permissions"]["allow"], serde_json::json!(["read", "*"]));
        assert_eq!(settings["keep"], "cn");
        assert_eq!(settings["fromAi"]["k"], 1);
    }

    #[test]
    fn heals_rows_misattributed_to_cockpit_internal_account_id() {
        let source = TempDir::new();
        let target = TempDir::new();
        let backup = TempDir::new();
        let source_db = create_db(source.path(), &[]);
        insert_session(&source_db, "s-legacy", "source-uid", &[]);
        insert_session(&source_db, "s-new", "source-uid", &[]);
        drop(source_db);
        let target_db = create_db(target.path(), &[]);
        // 旧实现把目标行 user_id / owner_user_id 写成 Cockpit 内部账号 id。
        target_db
            .execute(
                "INSERT INTO sessions (id, user_id, title) VALUES ('s-legacy','workbuddy_ai_legacy','old')",
                [],
            )
            .unwrap();
        target_db
            .execute(
                "INSERT INTO spaces (id, user_id, name, deleted_at) VALUES ('sp-legacy','workbuddy_ai_legacy','n',NULL)",
                [],
            )
            .unwrap();
        target_db
            .execute(
                "INSERT INTO automations (id, name, prompt, owner_user_id, owner_status, deleted_at, schedule_type) \
                 VALUES ('a-legacy','a','p','workbuddy_ai_legacy','active',NULL,'daily')",
                [],
            )
            .unwrap();
        // 真实登录 uid 已有的行不受影响。
        target_db
            .execute(
                "INSERT INTO sessions (id, user_id, title) VALUES ('s-own','real-uid','own')",
                [],
            )
            .unwrap();
        drop(target_db);

        let mut report = DirectionReport::default();
        let mut failures = Vec::new();
        sync_direction_with_backup_root(
            source.path(),
            target.path(),
            Some("source-uid"),
            Some("real-uid"),
            Some("workbuddy_ai_legacy"),
            "cn_to_ai",
            backup.path(),
            &mut report,
            &mut failures,
        );
        assert!(failures.is_empty(), "自愈不应报错: {failures:?}");
        assert_eq!(report.healed_misattributed_rows, 3);
        assert_eq!(report.added_sessions, 1, "只应新增 s-new，s-legacy 自愈后视为已存在");
        assert_eq!(report.added_space_rows, 0, "自愈后的 spaces 行不应重复插入");

        let target_db = Connection::open(target.path().join("workbuddy.db")).unwrap();
        let legacy_left: i64 = target_db
            .query_row(
                "SELECT (SELECT COUNT(*) FROM sessions WHERE user_id='workbuddy_ai_legacy') \
                 + (SELECT COUNT(*) FROM spaces WHERE user_id='workbuddy_ai_legacy') \
                 + (SELECT COUNT(*) FROM automations WHERE owner_user_id='workbuddy_ai_legacy')",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(legacy_left, 0);
        let legacy_session_uid: String = target_db
            .query_row("SELECT user_id FROM sessions WHERE id='s-legacy'", [], |r| r.get(0))
            .unwrap();
        assert_eq!(legacy_session_uid, "real-uid");
        let own_uid: String = target_db
            .query_row("SELECT user_id FROM sessions WHERE id='s-own'", [], |r| r.get(0))
            .unwrap();
        assert_eq!(own_uid, "real-uid");
        let new_uid: String = target_db
            .query_row("SELECT user_id FROM sessions WHERE id='s-new'", [], |r| r.get(0))
            .unwrap();
        assert_eq!(new_uid, "real-uid");
        drop(target_db);
    }

    #[test]
    fn reads_real_client_uid_from_account_uid_in_auth_file() {
        let dir = TempDir::new();
        let auth = dir.path().join("workbuddy-desktop-ai.info");
        fs::write(
            &auth,
            br#"{"account":{"uid":"00000000-0000-4000-8000-000000000000"},"token":"x"}"#,
        )
        .unwrap();
        assert_eq!(
            read_client_uid_from_auth_file(&auth).as_deref(),
            Some("00000000-0000-4000-8000-000000000000")
        );
        fs::write(&auth, br#"{"account":{"uid":"  "}}"#).unwrap();
        assert_eq!(read_client_uid_from_auth_file(&auth), None);
        fs::write(&auth, b"not-json").unwrap();
        assert_eq!(read_client_uid_from_auth_file(&auth), None);
        assert_eq!(read_client_uid_from_auth_file(&dir.path().join("missing.info")), None);
    }
}
