// ============================================================================
// nirvana_clipboard_manager.rs — 剪贴板管理 + 账号数据序列化 + 批量操作
// 移植自 main_restored.js / renderer_restored.js 中的剪贴板和账号操作逻辑
// ============================================================================

use std::collections::HashMap;
use serde::{Deserialize, Serialize};

// ============================================================================
// 结构体定义
// ============================================================================

/// 剪贴板操作结果
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClipboardResult {
    pub success: bool,
    pub message: String,
    pub content_type: Option<String>,
    pub content_length: usize,
}

/// 账号序列化格式
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AccountSerializationFormat {
    Json,
    JsonPretty,
    Csv,
    Tsv,
    TextPerLine,
    TextWithSeparator,
    Markdown,
    Yaml,
}

/// 账号批量操作结果
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BatchOperationResult {
    pub success: bool,
    pub total: usize,
    pub processed: usize,
    pub failed: usize,
    pub errors: Vec<String>,
    pub duration_ms: u64,
}

/// 账号验证状态
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AccountValidationStatus {
    Valid,
    InvalidEmail,
    InvalidApiKey,
    MissingField,
    Duplicate,
    Expired,
    Unknown,
}

/// 账号验证结果
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AccountValidationResult {
    pub email: String,
    pub status: AccountValidationStatus,
    pub message: String,
    pub has_api_key: bool,
    pub has_token: bool,
}

/// 批量验证汇总
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BatchValidationSummary {
    pub total: usize,
    pub valid: usize,
    pub invalid: usize,
    pub duplicate: usize,
    pub results: Vec<AccountValidationResult>,
}

/// 数据清洗选项
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DataCleanOptions {
    pub trim_whitespace: bool,
    pub remove_empty: bool,
    pub normalize_emails: bool,
    pub deduplicate: bool,
    pub sort_by_email: bool,
    pub remove_invalid: bool,
}

impl Default for DataCleanOptions {
    fn default() -> Self {
        Self {
            trim_whitespace: true,
            remove_empty: true,
            normalize_emails: true,
            deduplicate: true,
            sort_by_email: true,
            remove_invalid: false,
        }
    }
}

/// 账号摘要统计
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AccountSummary {
    pub total_accounts: usize,
    pub with_api_key: usize,
    pub with_token: usize,
    pub unique_emails: usize,
    pub ide_types: HashMap<String, usize>,
    pub sources: HashMap<String, usize>,
}

// ============================================================================
// 剪贴板操作
// ============================================================================

/// 复制文本到剪贴板 (Windows)
pub fn copy_to_clipboard(text: &str) -> ClipboardResult {
    #[cfg(target_os = "windows")]
    {
        copy_to_clipboard_windows(text)
    }
    #[cfg(target_os = "macos")]
    {
        copy_to_clipboard_macos(text)
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        ClipboardResult {
            success: false,
            message: "当前系统不支持剪贴板操作".to_string(),
            content_type: None,
            content_length: 0,
        }
    }
}

/// Windows 剪贴板写入
#[cfg(target_os = "windows")]
fn copy_to_clipboard_windows(text: &str) -> ClipboardResult {
    use std::process::Command;
    use std::io::Write;

    let child = Command::new("clip")
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::piped())
        .spawn();

    match child {
        Ok(mut proc) => {
            if let Some(ref mut stdin) = proc.stdin {
                let _ = stdin.write_all(text.as_bytes());
            }
            // Drop stdin to signal EOF
            proc.stdin.take();
            match proc.wait_with_output() {
                Ok(o) if o.status.success() => ClipboardResult {
                    success: true,
                    message: "已复制到剪贴板".to_string(),
                    content_type: Some("text/plain".to_string()),
                    content_length: text.len(),
                },
                Ok(o) => {
                    let stderr = String::from_utf8_lossy(&o.stderr);
                    ClipboardResult {
                        success: false,
                        message: format!("剪贴板写入失败: {}", stderr),
                        content_type: None,
                        content_length: 0,
                    }
                }
                Err(e) => ClipboardResult {
                    success: false,
                    message: format!("剪贴板操作异常: {}", e),
                    content_type: None,
                    content_length: 0,
                },
            }
        }
        Err(e) => ClipboardResult {
            success: false,
            message: format!("启动 clip 命令失败: {}", e),
            content_type: None,
            content_length: 0,
        },
    }
}

/// macOS 剪贴板写入
#[cfg(target_os = "macos")]
fn copy_to_clipboard_macos(text: &str) -> ClipboardResult {
    use std::process::Command;
    use std::io::Write;

    let mut child = Command::new("pbcopy")
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::piped())
        .spawn();

    match child {
        Ok(ref mut proc) => {
            if let Some(ref mut stdin) = proc.stdin {
                let _ = stdin.write_all(text.as_bytes());
            }
            match proc.wait_with_output() {
                Ok(o) if o.status.success() => ClipboardResult {
                    success: true,
                    message: "已复制到剪贴板".to_string(),
                    content_type: Some("text/plain".to_string()),
                    content_length: text.len(),
                },
                _ => ClipboardResult {
                    success: false,
                    message: "pbcopy 执行失败".to_string(),
                    content_type: None,
                    content_length: 0,
                },
            }
        }
        Err(e) => ClipboardResult {
            success: false,
            message: format!("启动 pbcopy 失败: {}", e),
            content_type: None,
            content_length: 0,
        },
    }
}

/// 从剪贴板读取文本
pub fn paste_from_clipboard() -> Option<String> {
    #[cfg(target_os = "windows")]
    {
        paste_from_clipboard_windows()
    }
    #[cfg(target_os = "macos")]
    {
        paste_from_clipboard_macos()
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        None
    }
}

/// Windows 剪贴板读取
#[cfg(target_os = "windows")]
fn paste_from_clipboard_windows() -> Option<String> {
    use std::process::Command;
    
    // 使用 PowerShell 读取剪贴板
    let output = Command::new("powershell")
        .args(["-command", "Get-Clipboard"])
        .output()
        .ok()?;

    if output.status.success() {
        let text = String::from_utf8_lossy(&output.stdout).trim().to_string();
        if text.is_empty() {
            None
        } else {
            Some(text)
        }
    } else {
        None
    }
}

/// macOS 剪贴板读取
#[cfg(target_os = "macos")]
fn paste_from_clipboard_macos() -> Option<String> {
    use std::process::Command;
    
    let output = Command::new("pbpaste")
        .output()
        .ok()?;

    if output.status.success() {
        let text = String::from_utf8_lossy(&output.stdout).trim().to_string();
        if text.is_empty() {
            None
        } else {
            Some(text)
        }
    } else {
        None
    }
}

// ============================================================================
// 账号序列化
// ============================================================================

/// 将账号列表序列化为指定格式
pub fn serialize_accounts(
    accounts: &[serde_json::Value],
    format: AccountSerializationFormat,
) -> String {
    match format {
        AccountSerializationFormat::Json => {
            serde_json::to_string(accounts).unwrap_or_else(|_| "[]".to_string())
        }
        AccountSerializationFormat::JsonPretty => {
            serde_json::to_string_pretty(accounts).unwrap_or_else(|_| "[]".to_string())
        }
        AccountSerializationFormat::Csv => {
            serialize_to_csv(accounts)
        }
        AccountSerializationFormat::Tsv => {
            serialize_to_tsv(accounts)
        }
        AccountSerializationFormat::TextPerLine => {
            serialize_to_text_per_line(accounts)
        }
        AccountSerializationFormat::TextWithSeparator => {
            serialize_to_text_with_separator(accounts)
        }
        AccountSerializationFormat::Markdown => {
            serialize_to_markdown(accounts)
        }
        AccountSerializationFormat::Yaml => {
            serialize_to_yaml_like(accounts)
        }
    }
}

/// CSV 格式序列化
fn serialize_to_csv(accounts: &[serde_json::Value]) -> String {
    let mut result = String::from("email,api_key,access_token,name,ide_type\n");
    for account in accounts {
        let email = account["email"].as_str().unwrap_or("");
        let api_key = account["api_key"].as_str().unwrap_or("");
        let token = account["access_token"].as_str().unwrap_or("");
        let name = account["name"].as_str().unwrap_or("");
        let ide = account["ide_type"].as_str().unwrap_or("");
        result.push_str(&format!(
            "{},{},{},{},{}\n",
            csv_escape(email),
            csv_escape(api_key),
            csv_escape(token),
            csv_escape(name),
            csv_escape(ide)
        ));
    }
    result
}

/// TSV 格式序列化
fn serialize_to_tsv(accounts: &[serde_json::Value]) -> String {
    let mut result = String::from("email\tapi_key\taccess_token\tname\tide_type\n");
    for account in accounts {
        let email = account["email"].as_str().unwrap_or("");
        let api_key = account["api_key"].as_str().unwrap_or("");
        let token = account["access_token"].as_str().unwrap_or("");
        let name = account["name"].as_str().unwrap_or("");
        let ide = account["ide_type"].as_str().unwrap_or("");
        result.push_str(&format!("{}\t{}\t{}\t{}\t{}\n", email, api_key, token, name, ide));
    }
    result
}

/// 每行一个账号 (email:api_key)
fn serialize_to_text_per_line(accounts: &[serde_json::Value]) -> String {
    accounts.iter()
        .map(|a| {
            let email = a["email"].as_str().unwrap_or("");
            let api_key = a["api_key"].as_str().unwrap_or("");
            if api_key.is_empty() {
                email.to_string()
            } else {
                format!("{}:{}", email, api_key)
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// 带分隔符的文本格式
fn serialize_to_text_with_separator(accounts: &[serde_json::Value]) -> String {
    accounts.iter()
        .map(|a| {
            let email = a["email"].as_str().unwrap_or("");
            let api_key = a["api_key"].as_str().unwrap_or("");
            let token = a["access_token"].as_str().unwrap_or("");
            let parts: Vec<&str> = [email, api_key, token]
                .iter()
                .filter(|s| !s.is_empty())
                .copied()
                .collect();
            parts.join("----")
        })
        .collect::<Vec<_>>()
        .join("\n---\n")
}

/// Markdown 表格格式
fn serialize_to_markdown(accounts: &[serde_json::Value]) -> String {
    let mut result = String::from("| 邮箱 | API Key | IDE | 名称 |\n");
    result.push_str("|------|---------|-----|------|\n");
    for account in accounts {
        let email = account["email"].as_str().unwrap_or("");
        let api_key = account["api_key"].as_str().unwrap_or("");
        let masked_key = if api_key.len() > 8 {
            format!("{}...{}", &api_key[..4], &api_key[api_key.len()-4..])
        } else if !api_key.is_empty() {
            "****".to_string()
        } else {
            "-".to_string()
        };
        let name = account["name"].as_str().unwrap_or("-");
        let ide = account["ide_type"].as_str().unwrap_or("-");
        result.push_str(&format!("| {} | {} | {} | {} |\n", email, masked_key, ide, name));
    }
    result
}

/// YAML-like 格式
fn serialize_to_yaml_like(accounts: &[serde_json::Value]) -> String {
    let mut result = String::from("accounts:\n");
    for (i, account) in accounts.iter().enumerate() {
        result.push_str(&format!("  - # {}\n", i + 1));
        if let Some(email) = account["email"].as_str() {
            result.push_str(&format!("    email: \"{}\"\n", email));
        }
        if let Some(key) = account["api_key"].as_str() {
            result.push_str(&format!("    api_key: \"{}\"\n", key));
        }
        if let Some(token) = account["access_token"].as_str() {
            result.push_str(&format!("    access_token: \"{}\"\n", token));
        }
        if let Some(ide) = account["ide_type"].as_str() {
            result.push_str(&format!("    ide_type: \"{}\"\n", ide));
        }
    }
    result
}

/// CSV 字段转义
fn csv_escape(value: &str) -> String {
    if value.contains(',') || value.contains('"') || value.contains('\n') {
        format!("\"{}\"", value.replace('"', "\"\""))
    } else {
        value.to_string()
    }
}

// ============================================================================
// 账号验证
// ============================================================================

/// 验证单个账号
pub fn validate_account(account: &serde_json::Value) -> AccountValidationResult {
    let email = account["email"].as_str().unwrap_or("").trim().to_string();

    if email.is_empty() {
        return AccountValidationResult {
            email: String::new(),
            status: AccountValidationStatus::MissingField,
            message: "邮箱为空".to_string(),
            has_api_key: false,
            has_token: false,
        };
    }

    if !is_valid_email(&email) {
        return AccountValidationResult {
            email,
            status: AccountValidationStatus::InvalidEmail,
            message: "邮箱格式无效".to_string(),
            has_api_key: account["api_key"].as_str().is_some(),
            has_token: account["access_token"].as_str().is_some(),
        };
    }

    let api_key = account["api_key"].as_str().unwrap_or("");
    let token = account["access_token"].as_str().unwrap_or("");

    if api_key.is_empty() && token.is_empty() {
        return AccountValidationResult {
            email,
            status: AccountValidationStatus::InvalidApiKey,
            message: "缺少 API Key 和 Access Token".to_string(),
            has_api_key: false,
            has_token: false,
        };
    }

    AccountValidationResult {
        email,
        status: AccountValidationStatus::Valid,
        message: "账号有效".to_string(),
        has_api_key: !api_key.is_empty(),
        has_token: !token.is_empty(),
    }
}

/// 批量验证账号
pub fn batch_validate_accounts(accounts: &[serde_json::Value]) -> BatchValidationSummary {
    let mut results = Vec::new();
    let mut valid = 0;
    let mut invalid = 0;
    let mut duplicate = 0;
    let mut seen_emails = std::collections::HashSet::new();

    for account in accounts {
        let mut result = validate_account(account);
        let email_lower = result.email.to_lowercase();

        if result.status == AccountValidationStatus::Valid {
            if seen_emails.contains(&email_lower) {
                result.status = AccountValidationStatus::Duplicate;
                result.message = "重复邮箱".to_string();
                duplicate += 1;
            } else {
                seen_emails.insert(email_lower);
                valid += 1;
            }
        } else {
            invalid += 1;
        }

        results.push(result);
    }

    BatchValidationSummary {
        total: accounts.len(),
        valid,
        invalid,
        duplicate,
        results,
    }
}

/// 验证邮箱格式
fn is_valid_email(email: &str) -> bool {
    let re = regex::Regex::new(r"^[a-zA-Z0-9._%+\-]+@[a-zA-Z0-9.\-]+\.[a-zA-Z]{2,}$").unwrap();
    re.is_match(email)
}

// ============================================================================
// 数据清洗
// ============================================================================

/// 清洗账号数据
pub fn clean_accounts(
    accounts: &mut Vec<serde_json::Value>,
    options: &DataCleanOptions,
) -> BatchOperationResult {
    let start = std::time::Instant::now();
    let total = accounts.len();
    let mut errors = Vec::new();
    let initial_count = accounts.len();

    // 1. 修剪空白
    if options.trim_whitespace {
        for account in accounts.iter_mut() {
            if let Some(obj) = account.as_object_mut() {
                for (_, value) in obj.iter_mut() {
                    if let Some(s) = value.as_str() {
                        *value = serde_json::json!(s.trim());
                    }
                }
            }
        }
    }

    // 2. 规范化邮箱
    if options.normalize_emails {
        for account in accounts.iter_mut() {
            if let Some(email) = account["email"].as_str() {
                let normalized = email.trim().to_lowercase();
                if let Some(obj) = account.as_object_mut() {
                    obj.insert("email".to_string(), serde_json::json!(normalized));
                }
            }
        }
    }

    // 3. 移除空条目
    if options.remove_empty {
        accounts.retain(|a| {
            let email = a["email"].as_str().unwrap_or("").trim();
            !email.is_empty()
        });
    }

    // 4. 移除无效账号
    if options.remove_invalid {
        let before = accounts.len();
        accounts.retain(|a| {
            let email = a["email"].as_str().unwrap_or("");
            is_valid_email(email)
        });
        let removed = before - accounts.len();
        if removed > 0 {
            errors.push(format!("移除 {} 个无效邮箱", removed));
        }
    }

    // 5. 去重
    if options.deduplicate {
        let mut seen = std::collections::HashSet::new();
        let before = accounts.len();
        accounts.retain(|a| {
            let email = a["email"].as_str().unwrap_or("").to_lowercase();
            if email.is_empty() || seen.contains(&email) {
                false
            } else {
                seen.insert(email);
                true
            }
        });
        let removed = before - accounts.len();
        if removed > 0 {
            errors.push(format!("移除 {} 个重复项", removed));
        }
    }

    // 6. 排序
    if options.sort_by_email {
        accounts.sort_by(|a, b| {
            let ea = a["email"].as_str().unwrap_or("");
            let eb = b["email"].as_str().unwrap_or("");
            ea.to_lowercase().cmp(&eb.to_lowercase())
        });
    }

    let processed = initial_count - accounts.len();

    BatchOperationResult {
        success: true,
        total,
        processed,
        failed: 0,
        errors,
        duration_ms: start.elapsed().as_millis() as u64,
    }
}

// ============================================================================
// 账号统计
// ============================================================================

/// 计算账号摘要统计
pub fn compute_summary(accounts: &[serde_json::Value]) -> AccountSummary {
    let mut with_api_key = 0;
    let mut with_token = 0;
    let mut unique_emails = std::collections::HashSet::new();
    let mut ide_types: HashMap<String, usize> = HashMap::new();
    let mut sources: HashMap<String, usize> = HashMap::new();

    for account in accounts {
        if account["api_key"].as_str().is_some_and(|s| !s.is_empty()) {
            with_api_key += 1;
        }
        if account["access_token"].as_str().is_some_and(|s| !s.is_empty()) {
            with_token += 1;
        }
        if let Some(email) = account["email"].as_str() {
            unique_emails.insert(email.to_lowercase());
        }
        if let Some(ide) = account["ide_type"].as_str() {
            *ide_types.entry(ide.to_string()).or_insert(0) += 1;
        }
        if let Some(source) = account["source"].as_str() {
            *sources.entry(source.to_string()).or_insert(0) += 1;
        }
    }

    AccountSummary {
        total_accounts: accounts.len(),
        with_api_key,
        with_token,
        unique_emails: unique_emails.len(),
        ide_types,
        sources,
    }
}

/// 格式化摘要为可读文本
pub fn format_summary(summary: &AccountSummary) -> String {
    let mut lines = Vec::new();
    lines.push(format!("账号总数: {}", summary.total_accounts));
    lines.push(format!("有 API Key: {}", summary.with_api_key));
    lines.push(format!("有 Access Token: {}", summary.with_token));
    lines.push(format!("唯一邮箱: {}", summary.unique_emails));

    if !summary.ide_types.is_empty() {
        lines.push("IDE 类型:".to_string());
        let mut sorted: Vec<_> = summary.ide_types.iter().collect();
        sorted.sort_by(|a, b| b.1.cmp(a.1));
        for (ide, count) in sorted {
            lines.push(format!("  {}: {}", ide, count));
        }
    }

    if !summary.sources.is_empty() {
        lines.push("来源:".to_string());
        let mut sorted: Vec<_> = summary.sources.iter().collect();
        sorted.sort_by(|a, b| b.1.cmp(a.1));
        for (source, count) in sorted {
            lines.push(format!("  {}: {}", source, count));
        }
    }

    lines.join("\n")
}

// ============================================================================
// 便捷函数
// ============================================================================

/// 快速复制账号到剪贴板 (JSON 格式)
pub fn copy_accounts_to_clipboard(accounts: &[serde_json::Value]) -> ClipboardResult {
    let json = serde_json::to_string_pretty(accounts)
        .unwrap_or_else(|_| "[]".to_string());
    copy_to_clipboard(&json)
}

/// 快速从剪贴板解析账号
pub fn parse_accounts_from_clipboard() -> Result<Vec<serde_json::Value>, String> {
    let text = paste_from_clipboard()
        .ok_or_else(|| "剪贴板为空".to_string())?;
    
    // 尝试 JSON 解析
    if let Ok(value) = serde_json::from_str::<serde_json::Value>(&text) {
        if let Some(arr) = value.as_array() {
            return Ok(arr.clone());
        }
        if value.is_object() {
            return Ok(vec![value]);
        }
    }

    // 尝试按行解析 email:api_key
    let accounts: Vec<serde_json::Value> = text.lines()
        .filter(|l| !l.trim().is_empty())
        .filter_map(|line| {
            let parts: Vec<&str> = line.splitn(2, ':').collect();
            if parts.len() >= 1 && is_valid_email(parts[0].trim()) {
                Some(serde_json::json!({
                    "email": parts[0].trim(),
                    "api_key": parts.get(1).map(|s| s.trim()).unwrap_or(""),
                }))
            } else {
                None
            }
        })
        .collect();

    if accounts.is_empty() {
        Err("无法从剪贴板解析账号数据".to_string())
    } else {
        Ok(accounts)
    }
}

// ============================================================================
// 单元测试
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_is_valid_email() {
        assert!(is_valid_email("test@example.com"));
        assert!(is_valid_email("user.name+tag@domain.co.uk"));
        assert!(!is_valid_email(""));
        assert!(!is_valid_email("not-an-email"));
        assert!(!is_valid_email("@domain.com"));
        assert!(!is_valid_email("user@"));
    }

    #[test]
    fn test_csv_escape() {
        assert_eq!(csv_escape("hello"), "hello");
        assert_eq!(csv_escape("hello,world"), "\"hello,world\"");
        assert_eq!(csv_escape("say \"hi\""), "\"say \"\"hi\"\"\"");
    }

    #[test]
    fn test_validate_account_valid() {
        let account = serde_json::json!({
            "email": "test@example.com",
            "api_key": "sk-test-123"
        });
        let result = validate_account(&account);
        assert_eq!(result.status, AccountValidationStatus::Valid);
        assert!(result.has_api_key);
    }

    #[test]
    fn test_validate_account_missing_email() {
        let account = serde_json::json!({
            "api_key": "sk-test-123"
        });
        let result = validate_account(&account);
        assert_eq!(result.status, AccountValidationStatus::MissingField);
    }

    #[test]
    fn test_validate_account_invalid_email() {
        let account = serde_json::json!({
            "email": "not-valid",
            "api_key": "sk-test-123"
        });
        let result = validate_account(&account);
        assert_eq!(result.status, AccountValidationStatus::InvalidEmail);
    }

    #[test]
    fn test_batch_validate() {
        let accounts = vec![
            serde_json::json!({"email": "a@test.com", "api_key": "k1"}),
            serde_json::json!({"email": "b@test.com", "api_key": "k2"}),
            serde_json::json!({"email": "a@test.com", "api_key": "k3"}), // 重复
            serde_json::json!({"email": "invalid", "api_key": "k4"}),    // 无效
        ];
        let summary = batch_validate_accounts(&accounts);
        assert_eq!(summary.total, 4);
        assert_eq!(summary.valid, 2);
        assert_eq!(summary.duplicate, 1);
        assert_eq!(summary.invalid, 1);
    }

    #[test]
    fn test_clean_accounts() {
        let mut accounts = vec![
            serde_json::json!({"email": " B@Test.com ", "api_key": "k1"}),
            serde_json::json!({"email": "a@test.com", "api_key": "k2"}),
            serde_json::json!({"email": "b@test.com", "api_key": "k3"}), // 规范化后重复
            serde_json::json!({"email": "", "api_key": "k4"}),            // 空邮箱
        ];
        let options = DataCleanOptions::default();
        let result = clean_accounts(&mut accounts, &options);
        assert!(result.success);
        assert_eq!(accounts.len(), 2); // 去重后 2 个
    }

    #[test]
    fn test_compute_summary() {
        let accounts = vec![
            serde_json::json!({"email": "a@test.com", "api_key": "k1", "ide_type": "cursor"}),
            serde_json::json!({"email": "b@test.com", "api_key": "", "ide_type": "windsurf", "access_token": "t1"}),
        ];
        let summary = compute_summary(&accounts);
        assert_eq!(summary.total_accounts, 2);
        assert_eq!(summary.with_api_key, 1);
        assert_eq!(summary.with_token, 1);
        assert_eq!(summary.unique_emails, 2);
        assert_eq!(summary.ide_types.get("cursor"), Some(&1));
        assert_eq!(summary.ide_types.get("windsurf"), Some(&1));
    }

    #[test]
    fn test_serialize_csv() {
        let accounts = vec![
            serde_json::json!({"email": "a@test.com", "api_key": "k1", "name": "Test", "ide_type": "cursor"}),
        ];
        let csv = serialize_accounts(&accounts, AccountSerializationFormat::Csv);
        assert!(csv.contains("email,api_key"));
        assert!(csv.contains("a@test.com"));
    }

    #[test]
    fn test_serialize_markdown() {
        let accounts = vec![
            serde_json::json!({"email": "a@test.com", "api_key": "sk-ws-12345678", "name": "Test", "ide_type": "cursor"}),
        ];
        let md = serialize_accounts(&accounts, AccountSerializationFormat::Markdown);
        assert!(md.contains("| 邮箱 |"));
        assert!(md.contains("a@test.com"));
        assert!(md.contains("sk-w...5678"));
    }

    #[test]
    fn test_format_summary() {
        let summary = AccountSummary {
            total_accounts: 10,
            with_api_key: 8,
            with_token: 5,
            unique_emails: 10,
            ide_types: [("cursor".to_string(), 6), ("windsurf".to_string(), 4)].into_iter().collect(),
            sources: HashMap::new(),
        };
        let text = format_summary(&summary);
        assert!(text.contains("账号总数: 10"));
        assert!(text.contains("cursor: 6"));
    }
}
