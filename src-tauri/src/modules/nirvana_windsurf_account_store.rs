//! 无忧小助手 — WindsurfAccountStore 账号存储模块。
//!
//! 移植自 main_restored.js 行 20680-20920（`Pg` / `WindsurfAccountStore` 类）。
//! 使用 JSON 文件存储 Windsurf 账号列表，支持增删改查和统计。

use std::fs;
use std::path::PathBuf;
use std::time::SystemTime;

use serde::{Deserialize, Serialize};
use serde_json::Value;

// ──────────────────────────── 类型定义 ────────────────────────────

/// Windsurf 账号数据。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WindsurfAccountData {
    pub password: String,
    #[serde(default)]
    pub api_key: String,
    #[serde(default)]
    pub login_count: u64,
    #[serde(default)]
    pub last_login: Option<String>,
    #[serde(default)]
    pub account_type: Option<String>,
    #[serde(default = "default_source")]
    pub source: String,
    #[serde(default)]
    pub is_invalid: bool,
    #[serde(default)]
    pub auth_one_token: String,
    #[serde(default)]
    pub devin_account_id: String,
    #[serde(default)]
    pub devin_org_id: String,
}

fn default_source() -> String {
    "local".to_string()
}

/// Windsurf 账号列表项（前端展示用）。
#[derive(Debug, Clone, Serialize)]
pub struct WindsurfAccountItem {
    pub email: String,
    pub password: String,
    pub api_key: String,
    pub login_count: u64,
    pub last_login: Option<String>,
    pub has_profile: bool,
    pub account_type: String,
    pub source: String,
    pub is_invalid: bool,
    pub auth_one_token: String,
    pub devin_account_id: String,
    pub devin_org_id: String,
}

// ──────────────────────────── WindsurfAccountStore ────────────────────────────

/// Windsurf 账号持久化存储。
/// 移植自原版 `Pg` 类（WindsurfAccountStore）。
pub struct WindsurfAccountStore {
    file_path: PathBuf,
    profiles_dir: PathBuf,
    accounts: std::collections::HashMap<String, WindsurfAccountData>,
}

impl WindsurfAccountStore {
    /// 创建新的 WindsurfAccountStore 实例。
    pub fn new() -> Self {
        let base_dir = Self::resolve_app_data_base();
        if !base_dir.exists() {
            let _ = fs::create_dir_all(&base_dir);
        }
        let file_path = base_dir.join("accounts_data.json");
        let profiles_dir = base_dir.join("windsurf_profiles");

        let mut store = Self {
            file_path,
            profiles_dir,
            accounts: std::collections::HashMap::new(),
        };
        store.load_sync();
        store
    }

    /// 解析应用数据目录。
    /// 移植自原版 `resolveAppDataBase()`。
    fn resolve_app_data_base() -> PathBuf {
        if cfg!(windows) {
            if let Ok(appdata) = std::env::var("APPDATA") {
                return PathBuf::from(appdata).join("WindsurfAssistant");
            }
            if let Some(home) = dirs::home_dir() {
                return home.join("AppData").join("Roaming").join("WindsurfAssistant");
            }
        }
        if let Some(home) = dirs::home_dir() {
            return home.join(".windsurf-assistant");
        }
        PathBuf::from(".").join(".windsurf-assistant")
    }

    /// 同步加载账号数据。
    /// 移植自原版 `loadSync()`。
    fn load_sync(&mut self) {
        if !self.file_path.exists() {
            self.accounts = std::collections::HashMap::new();
            return;
        }
        match fs::read_to_string(&self.file_path) {
            Ok(content) => {
                match serde_json::from_str::<Value>(&content) {
                    Ok(json) => {
                        let mut accounts = std::collections::HashMap::new();
                        if let Some(obj) = json.as_object() {
                            for (email, value) in obj {
                                if let Some(data) = Self::parse_account_entry(value) {
                                    accounts.insert(email.clone(), data);
                                }
                            }
                        }
                        self.accounts = accounts;
                    }
                    Err(e) => {
                        eprintln!("[WindsurfAccountStore] 加载账号数据失败: {}", e);
                        self.accounts = std::collections::HashMap::new();
                    }
                }
            }
            Err(e) => {
                eprintln!("[WindsurfAccountStore] 读取文件失败: {}", e);
                self.accounts = std::collections::HashMap::new();
            }
        }
    }

    /// 解析单个账号条目。
    fn parse_account_entry(value: &Value) -> Option<WindsurfAccountData> {
        let password = value.get("password")?.as_str()?.to_string();
        Some(WindsurfAccountData {
            password,
            api_key: value.get("api_key").and_then(|v| v.as_str()).unwrap_or("").to_string(),
            login_count: value.get("login_count").and_then(|v| v.as_u64()).unwrap_or(0),
            last_login: value.get("last_login").and_then(|v| v.as_str()).map(String::from),
            account_type: value.get("account_type").and_then(|v| v.as_str()).map(|s| {
                match s {
                    "FREE" | "PRO" | "TEAM" | "ENTERPRISE" => s.to_string(),
                    _ => "FREE".to_string(),
                }
            }),
            source: value.get("source").and_then(|v| v.as_str()).map(|s| {
                match s {
                    "local" | "cloud" => s.to_string(),
                    _ => "local".to_string(),
                }
            }).unwrap_or_else(|| "local".to_string()),
            is_invalid: value.get("is_invalid").and_then(|v| v.as_bool()).unwrap_or(false),
            auth_one_token: value.get("auth_one_token").and_then(|v| v.as_str()).unwrap_or("").to_string(),
            devin_account_id: value.get("devin_account_id").and_then(|v| v.as_str()).unwrap_or("").to_string(),
            devin_org_id: value.get("devin_org_id").and_then(|v| v.as_str()).unwrap_or("").to_string(),
        })
    }

    /// 保存账号数据到文件。
    /// 移植自原版 `save()`。
    pub fn save(&self) -> Result<(), String> {
        let mut map = serde_json::Map::new();
        for (email, data) in &self.accounts {
            map.insert(email.clone(), serde_json::json!({
                "password": data.password,
                "api_key": data.api_key,
                "login_count": data.login_count,
                "last_login": data.last_login,
                "account_type": data.account_type,
                "source": data.source,
                "is_invalid": data.is_invalid,
                "auth_one_token": data.auth_one_token,
                "devin_account_id": data.devin_account_id,
                "devin_org_id": data.devin_org_id,
            }));
        }
        let json = serde_json::Value::Object(map);
        fs::write(&self.file_path, serde_json::to_string_pretty(&json).unwrap_or_default())
            .map_err(|e| format!("保存账号数据失败: {e}"))
    }

    /// 获取原始账号数据。
    pub fn get_raw(&self, email: &str) -> Option<&WindsurfAccountData> {
        self.accounts.get(email)
    }

    /// 获取账号列表（前端展示用）。
    /// 移植自原版 `getList()`。
    pub fn get_list(&self, filter_type: Option<&str>) -> Vec<WindsurfAccountItem> {
        let profile_files = self.list_profile_file_set();
        let mut items: Vec<WindsurfAccountItem> = self.accounts.iter()
            .filter(|(_, data)| {
                if let Some(ft) = filter_type {
                    data.account_type.as_deref() != Some(ft)
                } else {
                    true
                }
            })
            .map(|(email, data)| {
                let profile_filename = Self::get_profile_file_name(email);
                WindsurfAccountItem {
                    email: email.clone(),
                    password: data.password.clone(),
                    api_key: data.api_key.clone(),
                    login_count: data.login_count,
                    last_login: data.last_login.clone(),
                    has_profile: profile_files.contains(&profile_filename),
                    account_type: data.account_type.clone().unwrap_or_else(|| "FREE".to_string()),
                    source: data.source.clone(),
                    is_invalid: data.is_invalid,
                    auth_one_token: data.auth_one_token.clone(),
                    devin_account_id: data.devin_account_id.clone(),
                    devin_org_id: data.devin_org_id.clone(),
                }
            })
            .collect();
        items.sort_by(|a, b| b.login_count.cmp(&a.login_count));
        items
    }

    /// 获取各类型账号的统计信息。
    /// 移植自原版 `getTypeStats()`。
    pub fn get_type_stats(&self) -> Value {
        let mut stats = serde_json::json!({
            "FREE": 0, "PRO": 0, "TEAM": 0, "ENTERPRISE": 0
        });
        for data in self.accounts.values() {
            let t = data.account_type.as_deref().unwrap_or("FREE");
            if let Some(count) = stats.get_mut(t) {
                *count = serde_json::json!(count.as_u64().unwrap_or(0) + 1);
            }
        }
        stats
    }

    /// 从文本批量导入账号。
    /// 移植自原版 `importFromText()`。
    pub fn import_from_text(&mut self, text: &str, default_type: &str) -> Value {
        let mut success_count = 0u32;
        let mut fail_count = 0u32;
        let mut skip_count = 0u32;
        let mut errors = Vec::new();

        for (line_idx, line) in text.trim().lines().enumerate() {
            let line = line.trim();
            if line.is_empty() { continue; }

            if !line.contains("---") {
                errors.push(format!("第{}行格式错误：{}", line_idx + 1, line));
                fail_count += 1;
                continue;
            }

            let parts: Vec<&str> = line.split("---").collect();
            if parts.len() < 2 {
                errors.push(format!("第{}行格式错误：{}", line_idx + 1, line));
                fail_count += 1;
                continue;
            }

            let email = parts[0].trim();
            let password = parts[1].trim();
            let api_key = if parts.len() >= 3 {
                parts[2..].join("---").trim().to_string()
            } else {
                String::new()
            };

            if email.is_empty() || password.is_empty() {
                errors.push(format!("第{}行账号或密码为空", line_idx + 1));
                fail_count += 1;
                continue;
            }

            if self.accounts.contains_key(email) {
                skip_count += 1;
                continue;
            }

            self.accounts.insert(email.to_string(), WindsurfAccountData {
                password: password.to_string(),
                api_key,
                login_count: 0,
                last_login: None,
                account_type: Some(default_type.to_string()),
                source: "local".to_string(),
                is_invalid: false,
                auth_one_token: String::new(),
                devin_account_id: String::new(),
                devin_org_id: String::new(),
            });
            success_count += 1;
        }

        let _ = self.save();
        if skip_count > 0 {
            errors.push(format!("已跳过 {} 个重复账号", skip_count));
        }

        serde_json::json!({
            "successCount": success_count,
            "failCount": fail_count,
            "errors": errors
        })
    }

    /// 删除账号。
    /// 移植自原版 `deleteAccount()`。
    pub fn delete_account(&mut self, email: &str) -> bool {
        if self.accounts.remove(email).is_some() {
            let _ = self.save();
            true
        } else {
            false
        }
    }

    /// 添加或更新账号。
    /// 移植自原版 `addAccount()`。
    pub fn add_account(
        &mut self,
        email: &str,
        password: &str,
        account_type: &str,
        api_key: Option<&str>,
        source: &str,
        extra: Option<&Value>,
    ) -> bool {
        if let Some(existing) = self.accounts.get_mut(email) {
            existing.password = password.to_string();
            existing.account_type = Some(account_type.to_string());
            if let Some(k) = api_key {
                existing.api_key = k.to_string();
            }
            existing.source = source.to_string();
            if let Some(ext) = extra {
                if let Some(t) = ext.get("authOneToken").and_then(|v| v.as_str()) {
                    existing.auth_one_token = t.to_string();
                }
                if let Some(id) = ext.get("accountId").and_then(|v| v.as_str()) {
                    existing.devin_account_id = id.to_string();
                }
                if let Some(org) = ext.get("orgId").and_then(|v| v.as_str()) {
                    existing.devin_org_id = org.to_string();
                }
            }
        } else {
            self.accounts.insert(email.to_string(), WindsurfAccountData {
                password: password.to_string(),
                api_key: api_key.unwrap_or("").to_string(),
                login_count: 0,
                last_login: None,
                account_type: Some(account_type.to_string()),
                source: source.to_string(),
                is_invalid: false,
                auth_one_token: extra.and_then(|e| e.get("authOneToken")).and_then(|v| v.as_str()).unwrap_or("").to_string(),
                devin_account_id: extra.and_then(|e| e.get("accountId")).and_then(|v| v.as_str()).unwrap_or("").to_string(),
                devin_org_id: extra.and_then(|e| e.get("orgId")).and_then(|v| v.as_str()).unwrap_or("").to_string(),
            });
        }
        self.save().is_ok()
    }

    /// 重置指定账号的状态。
    /// 移植自原版 `resetStatus()`。
    pub fn reset_status(&mut self, emails: &[String]) -> u32 {
        let mut count = 0u32;
        for email in emails {
            if let Some(data) = self.accounts.get_mut(email) {
                data.login_count = 0;
                data.last_login = None;
                count += 1;
            }
        }
        if count > 0 { let _ = self.save(); }
        count
    }

    /// 批量更新账号类型。
    /// 移植自原版 `updateAccountType()`。
    pub fn update_account_type(&mut self, emails: &[String], account_type: &str) -> u32 {
        let mut count = 0u32;
        for email in emails {
            if let Some(data) = self.accounts.get_mut(email) {
                data.account_type = Some(account_type.to_string());
                count += 1;
            }
        }
        if count > 0 { let _ = self.save(); }
        count
    }

    /// 更新所有账号的类型。
    pub fn update_all_accounts_type(&mut self, account_type: &str) -> u32 {
        let emails: Vec<String> = self.accounts.keys().cloned().collect();
        self.update_account_type(&emails, account_type)
    }

    /// 增加使用计数。
    /// 移植自原版 `bumpUsage()`。
    pub fn bump_usage(&mut self, email: &str) {
        if let Some(data) = self.accounts.get_mut(email) {
            data.login_count += 1;
            data.last_login = Some(current_timestamp());
            let _ = self.save();
        }
    }

    /// 更新 API Key。
    /// 移植自原版 `updateApiKey()`。
    pub fn update_api_key(&mut self, email: &str, api_key: &str) {
        if let Some(data) = self.accounts.get_mut(email) {
            data.api_key = api_key.to_string();
            let _ = self.save();
        }
    }

    /// 标记账号为失效/有效。
    /// 移植自原版 `markInvalid()`。
    pub fn mark_invalid(&mut self, email: &str, is_invalid: bool) {
        if let Some(data) = self.accounts.get_mut(email) {
            data.is_invalid = is_invalid;
            let _ = self.save();
        }
    }

    /// 静默登录后更新/插入账号。
    /// 移植自原版 `upsertAfterSilentLogin()`。
    pub fn upsert_after_silent_login(&mut self, email: &str, password: &str, api_key: Option<&str>) {
        let data = self.accounts.entry(email.to_string()).or_insert_with(|| WindsurfAccountData {
            password: password.to_string(),
            api_key: String::new(),
            login_count: 0,
            last_login: None,
            account_type: None,
            source: "local".to_string(),
            is_invalid: false,
            auth_one_token: String::new(),
            devin_account_id: String::new(),
            devin_org_id: String::new(),
        });
        data.password = password.to_string();
        if let Some(k) = api_key {
            data.api_key = k.to_string();
        }
        data.login_count += 1;
        data.last_login = Some(current_timestamp());
        let _ = self.save();
    }

    /// 获取 profile 文件名。
    fn get_profile_file_name(email: &str) -> String {
        format!("{}.json", email.replace('@', "_at_").replace('.', "_"))
    }

    /// 列出 profiles 目录中的文件名集合。
    fn list_profile_file_set(&self) -> std::collections::HashSet<String> {
        if !self.profiles_dir.exists() {
            return std::collections::HashSet::new();
        }
        match fs::read_dir(&self.profiles_dir) {
            Ok(entries) => entries
                .filter_map(|e| e.ok())
                .filter_map(|e| e.file_name().to_str().map(String::from))
                .collect(),
            Err(_) => std::collections::HashSet::new(),
        }
    }
}

/// 获取当前时间戳字符串。
fn current_timestamp() -> String {
    let now = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap_or_default();
    let secs = now.as_secs();
    // 简单格式化为 YYYY-MM-DD HH:MM:SS（UTC）
    let days = secs / 86400;
    let time_of_day = secs % 86400;
    let hours = time_of_day / 3600;
    let minutes = (time_of_day % 3600) / 60;
    let seconds = time_of_day % 60;

    // 简化日期计算（从 1970-01-01 起）
    let (year, month, day) = days_to_ymd(days as u32);
    format!("{:04}-{:02}-{:02} {:02}:{:02}:{:02}", year, month, day, hours, minutes, seconds)
}

/// 将 Unix 天数转换为年月日。
fn days_to_ymd(mut days: u32) -> (u32, u32, u32) {
    let mut year = 1970;
    loop {
        let days_in_year = if is_leap_year(year) { 366 } else { 365 };
        if days < days_in_year { break; }
        days -= days_in_year;
        year += 1;
    }
    let days_in_months = if is_leap_year(year) {
        [31, 29, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31]
    } else {
        [31, 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31]
    };
    let mut month = 1u32;
    for &dim in &days_in_months {
        if days < dim { break; }
        days -= dim;
        month += 1;
    }
    (year, month, days + 1)
}

fn is_leap_year(year: u32) -> bool {
    (year % 4 == 0 && year % 100 != 0) || (year % 400 == 0)
}
