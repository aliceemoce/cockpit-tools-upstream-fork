//! Cursor 账号存储管理器 — 移植自 cursor-account-store.js (366 行)。
//!
//! 管理 Cursor 账号的增删改查、使用统计、状态追踪。
//! 存储位置:
//! - Windows: %APPDATA%/WindsurfAssistant/cursor_accounts.json
//! - macOS: ~/.windsurf-assistant/cursor_accounts.json

use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

/// 单个账号的存储结构。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AccountData {
    pub password: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub refresh_token: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub access_token: Option<String>,
    #[serde(default)]
    pub login_count: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_login: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub account_type: Option<String>,
    #[serde(default = "default_source")]
    pub source: String,
    #[serde(default)]
    pub is_invalid: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub membership_type: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub api_key: Option<String>,
}

fn default_source() -> String {
    "local".into()
}

/// 账号列表项（对外暴露的格式）。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountListItem {
    pub email: String,
    pub password: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub refresh_token: Option<String>,
    pub login_count: u32,
    pub last_login: Option<String>,
    pub account_type: String,
    pub source: String,
    pub is_invalid: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub membership_type: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub plan: Option<String>,
}

/// 类型统计。
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct TypeStats {
    #[serde(rename = "FREE")]
    pub free: u32,
    #[serde(rename = "PRO")]
    pub pro: u32,
    #[serde(rename = "TEAM")]
    pub team: u32,
    #[serde(rename = "ENTERPRISE")]
    pub enterprise: u32,
}

/// Cursor 账号存储管理器（移植自 `CursorAccountStore` class）。
pub struct CursorAccountStore {
    file_path: PathBuf,
    accounts: HashMap<String, AccountData>,
}

impl CursorAccountStore {
    /// 创建新的存储实例，自动加载已有数据。
    pub fn new() -> Self {
        let db_dir = resolve_app_data_base();
        let _ = fs::create_dir_all(&db_dir);
        let file_path = db_dir.join("cursor_accounts.json");
        let mut store = Self {
            file_path,
            accounts: HashMap::new(),
        };
        store.load_sync();
        store
    }

    /// 同步加载账号数据（移植自 `loadSync()`）。
    fn load_sync(&mut self) {
        if !self.file_path.exists() {
            self.accounts = HashMap::new();
            return;
        }
        match fs::read_to_string(&self.file_path) {
            Ok(raw) => match serde_json::from_str::<HashMap<String, AccountData>>(&raw) {
                Ok(parsed) => {
                    self.accounts = parsed;
                }
                Err(e) => {
                    eprintln!("[CursorAccountStore] 加载账号数据失败: {e}");
                    self.accounts = HashMap::new();
                }
            },
            Err(e) => {
                eprintln!("[CursorAccountStore] 读取文件失败: {e}");
                self.accounts = HashMap::new();
            }
        }
    }

    /// 异步保存账号数据（移植自 `save()`）。
    fn save(&self) -> Result<(), String> {
        let json = serde_json::to_string_pretty(&self.accounts)
            .map_err(|e| format!("序列化失败: {e}"))?;
        fs::write(&self.file_path, json).map_err(|e| format!("写入失败: {e}"))
    }

    /// 获取原始账号数据（移植自 `getRaw()`）。
    pub fn get_raw(&self, email: &str) -> Option<&AccountData> {
        self.accounts.get(email)
    }

    /// 获取账号列表（移植自 `getList()`）。
    pub fn get_list(&self, type_filter: Option<&str>) -> Vec<AccountListItem> {
        let mut result: Vec<AccountListItem> = self
            .accounts
            .iter()
            .filter(|(_, account)| {
                if let Some(filter) = type_filter {
                    account.account_type.as_deref() == Some(filter)
                } else {
                    true
                }
            })
            .map(|(email, account)| AccountListItem {
                email: email.clone(),
                password: account.password.clone(),
                refresh_token: account.refresh_token.clone(),
                login_count: account.login_count,
                last_login: account.last_login.clone(),
                account_type: account.account_type.clone().unwrap_or_else(|| "FREE".into()),
                source: account.source.clone(),
                is_invalid: account.is_invalid,
                membership_type: account.membership_type.clone(),
                plan: account.membership_type.clone(),
            })
            .collect();
        result.sort_by(|a, b| b.login_count.cmp(&a.login_count));
        result
    }

    /// 获取各类型账号的统计信息（移植自 `getTypeStats()`）。
    pub fn get_type_stats(&self) -> TypeStats {
        let mut stats = TypeStats::default();
        for account in self.accounts.values() {
            match account.account_type.as_deref().unwrap_or("FREE") {
                "FREE" => stats.free += 1,
                "PRO" => stats.pro += 1,
                "TEAM" => stats.team += 1,
                "ENTERPRISE" => stats.enterprise += 1,
                _ => stats.free += 1,
            }
        }
        stats
    }

    /// 添加或更新账号（移植自 `addAccount()`）。
    pub fn add_account(
        &mut self,
        email: &str,
        password: &str,
        refresh_token: Option<&str>,
        access_token: Option<&str>,
        account_type: Option<&str>,
        source: Option<&str>,
        membership_type: Option<&str>,
    ) -> Result<bool, String> {
        if let Some(existing) = self.accounts.get_mut(email) {
            existing.password = password.to_string();
            if let Some(rt) = refresh_token {
                existing.refresh_token = Some(rt.to_string());
            }
            if let Some(at) = access_token {
                existing.access_token = Some(at.to_string());
            }
            if let Some(at) = account_type {
                existing.account_type = Some(at.to_string());
            }
            if let Some(s) = source {
                existing.source = s.to_string();
            }
            if let Some(mt) = membership_type {
                existing.membership_type = Some(mt.to_string());
            }
            existing.is_invalid = false;
        } else {
            self.accounts.insert(
                email.to_string(),
                AccountData {
                    password: password.to_string(),
                    refresh_token: refresh_token.map(|s| s.to_string()),
                    access_token: access_token.map(|s| s.to_string()),
                    account_type: account_type.map(|s| s.to_string()),
                    login_count: 0,
                    last_login: None,
                    source: source.unwrap_or("local").to_string(),
                    is_invalid: false,
                    membership_type: membership_type.map(|s| s.to_string()),
                    api_key: None,
                },
            );
        }
        self.save()?;
        Ok(true)
    }

    /// 删除账号（移植自 `deleteAccount()`）。
    pub fn delete_account(&mut self, email: &str) -> Result<bool, String> {
        if self.accounts.remove(email).is_some() {
            self.save()?;
            Ok(true)
        } else {
            Ok(false)
        }
    }

    /// 更新账号的 Token（移植自 `updateToken()`）。
    pub fn update_token(
        &mut self,
        email: &str,
        refresh_token: &str,
        access_token: Option<&str>,
    ) -> Result<bool, String> {
        if let Some(account) = self.accounts.get_mut(email) {
            account.refresh_token = Some(refresh_token.to_string());
            if let Some(at) = access_token {
                account.access_token = Some(at.to_string());
            }
            self.save()?;
            Ok(true)
        } else {
            Ok(false)
        }
    }

    /// 标记账号为失效/有效（移植自 `markInvalid()`）。
    pub fn mark_invalid(&mut self, email: &str, is_invalid: bool) -> Result<(), String> {
        if let Some(account) = self.accounts.get_mut(email) {
            account.is_invalid = is_invalid;
            self.save()?;
        }
        Ok(())
    }

    /// 更新账号使用统计（移植自 `bumpUsage()`）。
    pub fn bump_usage(&mut self, email: &str) -> Result<(), String> {
        if let Some(account) = self.accounts.get_mut(email) {
            account.login_count += 1;
            account.last_login = Some(get_timestamp());
            self.save()?;
        }
        Ok(())
    }

    /// 批量更新账号类型（移植自 `updateAccountType()`）。
    pub fn update_account_type(
        &mut self,
        emails: &[String],
        account_type: &str,
    ) -> Result<u32, String> {
        let mut count = 0u32;
        for email in emails {
            if let Some(account) = self.accounts.get_mut(email) {
                account.account_type = Some(account_type.to_string());
                count += 1;
            }
        }
        if count > 0 {
            self.save()?;
        }
        Ok(count)
    }

    /// 更新账号的 API Key（移植自 `updateApiKey()`）。
    pub fn update_api_key(&mut self, email: &str, api_key: &str) -> Result<(), String> {
        if let Some(account) = self.accounts.get_mut(email) {
            account.api_key = Some(api_key.to_string());
            self.save()?;
        }
        Ok(())
    }

    /// 重置账号状态（移植自 `resetStatus()`）。
    pub fn reset_status(&mut self, emails: &[String]) -> Result<u32, String> {
        let mut count = 0u32;
        for email in emails {
            if let Some(account) = self.accounts.get_mut(email) {
                account.login_count = 0;
                account.last_login = None;
                account.is_invalid = false;
                count += 1;
            }
        }
        if count > 0 {
            self.save()?;
        }
        Ok(count)
    }

    /// 静默登录后更新账号信息（移植自 `upsertAfterSilentLogin()`）。
    pub fn upsert_after_silent_login(
        &mut self,
        email: &str,
        password: &str,
        api_key: Option<&str>,
    ) -> Result<(), String> {
        let account = self.accounts.entry(email.to_string()).or_insert(AccountData {
            password: password.to_string(),
            refresh_token: None,
            access_token: None,
            account_type: None,
            login_count: 0,
            last_login: None,
            source: "local".into(),
            is_invalid: false,
            membership_type: None,
            api_key: None,
        });
        account.password = password.to_string();
        if let Some(ak) = api_key {
            account.api_key = Some(ak.to_string());
        }
        account.login_count += 1;
        account.last_login = Some(get_timestamp());
        self.save()
    }

    /// 获取 Profile 文件名（移植自 `getProfileFileName()`）。
    pub fn get_profile_file_name(email: &str) -> String {
        format!(
            "{}.json",
            email.replace('@', "_at_").replace('.', "_")
        )
    }

    /// 获取账号总数。
    pub fn count(&self) -> usize {
        self.accounts.len()
    }
}

// ──────────────────────────── 辅助函数 ────────────────────────────

fn resolve_app_data_base() -> PathBuf {
    if cfg!(target_os = "windows") {
        let appdata = std::env::var("APPDATA")
            .unwrap_or_else(|_| dirs::home_dir().unwrap_or_default().join("AppData/Roaming").to_string_lossy().to_string());
        PathBuf::from(appdata).join("WindsurfAssistant")
    } else {
        dirs::home_dir()
            .unwrap_or_default()
            .join(".windsurf-assistant")
    }
}

fn get_timestamp() -> String {
    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    // 简单格式化为 ISO 风格
    let secs = ts as i64;
    let days = secs / 86400;
    let time_secs = secs % 86400;
    let hours = time_secs / 3600;
    let minutes = (time_secs % 3600) / 60;
    let seconds = time_secs % 60;
    // 简化：使用 Unix 时间戳
    format!("{days}-{hours:02}-{minutes:02} {seconds:02}")
}
