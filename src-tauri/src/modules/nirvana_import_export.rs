// ============================================================================
// nirvana_import_export.rs — 账号导入导出模块
// ============================================================================
// 从原版 Nirvana v2.8.4 (main_restored.js) 移植
// 功能: 账号文本解析、CSV/JSON 导入导出、批量操作、格式转换、验证
// ============================================================================

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use chrono::{Local, Utc};

// ============================================================================
// 数据结构
// ============================================================================

/// 解析后的账号条目
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ParsedAccount {
    pub email: String,
    pub api_key: Option<String>,
    pub access_token: Option<String>,
    pub refresh_token: Option<String>,
    pub name: Option<String>,
    pub plan: Option<String>,
    pub ide_type: String,
    pub source: ImportSource,
    pub line_number: Option<usize>,
    pub raw_text: Option<String>,
}

/// 导入来源
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub enum ImportSource {
    TextPaste,
    CsvFile,
    JsonFile,
    DatabaseExport,
    Clipboard,
    ApiSync,
}

/// 导出格式
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub enum ExportFormat {
    Json,
    Csv,
    Text,
    TextWithSeparator,
    Markdown,
}

/// 导入结果
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ImportResult {
    pub success: bool,
    pub total_parsed: usize,
    pub valid_count: usize,
    pub duplicate_count: usize,
    pub invalid_count: usize,
    pub accounts: Vec<ParsedAccount>,
    pub errors: Vec<ImportError>,
    pub warnings: Vec<String>,
    pub duration_ms: u64,
}

/// 导入错误
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ImportError {
    pub line_number: Option<usize>,
    pub raw_text: String,
    pub error_type: ImportErrorType,
    pub message: String,
}

/// 导入错误类型
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum ImportErrorType {
    MissingEmail,
    InvalidEmailFormat,
    MissingApiKey,
    InvalidApiKeyFormat,
    DuplicateEmail,
    ParseFailed,
    EncodingError,
}

/// 导出结果
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExportResult {
    pub success: bool,
    pub exported_count: usize,
    pub file_path: Option<String>,
    pub content: String,
    pub format: ExportFormat,
    pub file_size: usize,
    pub duration_ms: u64,
}

/// 导入配置
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ImportConfig {
    pub ide_type: String,
    pub separator: Option<String>,
    pub skip_duplicates: bool,
    pub validate_emails: bool,
    pub validate_api_keys: bool,
    pub auto_detect_format: bool,
    pub encoding: String,
    pub max_lines: usize,
}

impl Default for ImportConfig {
    fn default() -> Self {
        Self {
            ide_type: "windsurf".to_string(),
            separator: None,
            skip_duplicates: true,
            validate_emails: true,
            validate_api_keys: true,
            auto_detect_format: true,
            encoding: "utf-8".to_string(),
            max_lines: 100_000,
        }
    }
}

/// 导出配置
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExportConfig {
    pub format: ExportFormat,
    pub include_tokens: bool,
    pub include_plan: bool,
    pub include_name: bool,
    pub mask_api_keys: bool,
    pub separator: String,
    pub output_path: Option<String>,
    pub encoding: String,
}

impl Default for ExportConfig {
    fn default() -> Self {
        Self {
            format: ExportFormat::Json,
            include_tokens: true,
            include_plan: true,
            include_name: true,
            mask_api_keys: false,
            separator: "---".to_string(),
            output_path: None,
            encoding: "utf-8".to_string(),
        }
    }
}

/// 批量操作结果
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BatchOperationResult {
    pub success: bool,
    pub total: usize,
    pub processed: usize,
    pub succeeded: usize,
    pub failed: usize,
    pub skipped: usize,
    pub errors: Vec<BatchItemError>,
    pub duration_ms: u64,
}

/// 批量操作单项错误
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BatchItemError {
    pub index: usize,
    pub email: String,
    pub error: String,
}

/// 账号统计信息
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AccountStats {
    pub total: usize,
    pub with_api_key: usize,
    pub with_access_token: usize,
    pub with_refresh_token: usize,
    pub by_plan: HashMap<String, usize>,
    pub by_ide_type: HashMap<String, usize>,
    pub by_source: HashMap<String, usize>,
    pub valid_count: usize,
    pub invalid_count: usize,
    pub duplicate_count: usize,
}

// ============================================================================
// 文本解析器
// ============================================================================

/// 账号文本解析器 — 支持多种格式
pub struct AccountTextParser {
    config: ImportConfig,
}

impl AccountTextParser {
    pub fn new(config: ImportConfig) -> Self {
        Self { config }
    }

    /// 解析粘贴的文本
    pub fn parse_text(&self, text: &str) -> Vec<ParsedAccount> {
        let mut accounts = Vec::new();
        let lines: Vec<&str> = text.lines().collect();

        // 自动检测格式
        let format = if self.config.auto_detect_format {
            self.detect_format(&lines)
        } else {
            TextFormat::Unknown
        };

        match format {
            TextFormat::JsonArray => {
                if let Ok(parsed) = self.parse_json_array(text) {
                    accounts.extend(parsed);
                }
            }
            TextFormat::JsonLines => {
                accounts.extend(self.parse_json_lines(&lines));
            }
            TextFormat::Csv => {
                accounts.extend(self.parse_csv_lines(&lines));
            }
            TextFormat::SeparatorSeparated => {
                accounts.extend(self.parse_separator_separated(text));
            }
            TextFormat::EmailApiKeyPerLine => {
                accounts.extend(self.parse_email_apikey_per_line(&lines));
            }
            TextFormat::Unknown => {
                // 尝试多种格式
                accounts.extend(self.parse_email_apikey_per_line(&lines));
                if accounts.is_empty() {
                    accounts.extend(self.parse_separator_separated(text));
                }
            }
        }

        // 标记行号
        for (i, acc) in accounts.iter_mut().enumerate() {
            if acc.line_number.is_none() {
                acc.line_number = Some(i + 1);
            }
        }

        accounts
    }

    /// 检测文本格式
    fn detect_format(&self, lines: &[&str]) -> TextFormat {
        let non_empty: Vec<&&str> = lines.iter().filter(|l| !l.trim().is_empty()).collect();
        if non_empty.is_empty() {
            return TextFormat::Unknown;
        }

        let first = non_empty[0].trim();

        // JSON 数组
        if first.starts_with('[') {
            return TextFormat::JsonArray;
        }

        // JSON Lines (每行是 JSON 对象)
        if first.starts_with('{') && non_empty.len() > 1 {
            let json_count = non_empty.iter().filter(|l| l.trim().starts_with('{')).count();
            if json_count > non_empty.len() / 2 {
                return TextFormat::JsonLines;
            }
        }

        // CSV (有表头)
        if first.contains("email") && (first.contains(',') || first.contains('\t')) {
            return TextFormat::Csv;
        }

        // 分隔符格式 (---)
        if non_empty.iter().any(|l| l.trim() == "---") {
            return TextFormat::SeparatorSeparated;
        }

        // 默认: 每行 email + api_key
        TextFormat::EmailApiKeyPerLine
    }

    /// 解析 JSON 数组
    fn parse_json_array(&self, text: &str) -> Result<Vec<ParsedAccount>, String> {
        let value: serde_json::Value = serde_json::from_str(text)
            .map_err(|e| format!("JSON 解析失败: {}", e))?;

        let arr = value.as_array()
            .ok_or_else(|| "JSON 不是数组".to_string())?;

        let mut accounts = Vec::new();
        for (i, item) in arr.iter().enumerate() {
            if let Some(acc) = self.parse_json_object(item, Some(i + 1)) {
                accounts.push(acc);
            }
        }
        Ok(accounts)
    }

    /// 解析 JSON Lines (每行一个 JSON 对象)
    fn parse_json_lines(&self, lines: &[&str]) -> Vec<ParsedAccount> {
        let mut accounts = Vec::new();
        for (i, line) in lines.iter().enumerate() {
            let trimmed = line.trim();
            if trimmed.is_empty() || !trimmed.starts_with('{') {
                continue;
            }
            if let Ok(value) = serde_json::from_str::<serde_json::Value>(trimmed) {
                if let Some(acc) = self.parse_json_object(&value, Some(i + 1)) {
                    accounts.push(acc);
                }
            }
        }
        accounts
    }

    /// 从 JSON 对象解析账号
    fn parse_json_object(&self, value: &serde_json::Value, line_number: Option<usize>) -> Option<ParsedAccount> {
        let obj = value.as_object()?;

        let email = obj.get("email")
            .or_else(|| obj.get("mail"))
            .or_else(|| obj.get("user"))
            .or_else(|| obj.get("username"))
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_string();

        if email.is_empty() {
            return None;
        }

        let api_key = obj.get("api_key")
            .or_else(|| obj.get("apiKey"))
            .or_else(|| obj.get("apikey"))
            .or_else(|| obj.get("key"))
            .and_then(|v| v.as_str())
            .map(|s| s.trim().to_string());

        let access_token = obj.get("access_token")
            .or_else(|| obj.get("accessToken"))
            .or_else(|| obj.get("token"))
            .and_then(|v| v.as_str())
            .map(|s| s.trim().to_string());

        let refresh_token = obj.get("refresh_token")
            .or_else(|| obj.get("refreshToken"))
            .and_then(|v| v.as_str())
            .map(|s| s.trim().to_string());

        let name = obj.get("name")
            .or_else(|| obj.get("displayName"))
            .and_then(|v| v.as_str())
            .map(|s| s.trim().to_string());

        let plan = obj.get("plan")
            .or_else(|| obj.get("subscription"))
            .or_else(|| obj.get("type"))
            .and_then(|v| v.as_str())
            .map(|s| s.trim().to_string());

        Some(ParsedAccount {
            email,
            api_key,
            access_token,
            refresh_token,
            name,
            plan,
            ide_type: self.config.ide_type.clone(),
            source: ImportSource::TextPaste,
            line_number,
            raw_text: Some(serde_json::to_string(value).unwrap_or_default()),
        })
    }

    /// 解析 CSV 格式行
    fn parse_csv_lines(&self, lines: &[&str]) -> Vec<ParsedAccount> {
        let mut accounts = Vec::new();
        if lines.is_empty() {
            return accounts;
        }

        // 解析表头
        let header_line = lines[0].trim();
        let separator = if header_line.contains('\t') {
            '\t'
        } else if header_line.contains(';') {
            ';'
        } else {
            ','
        };

        let headers: Vec<String> = header_line
            .split(separator)
            .map(|s| s.trim().to_lowercase().replace('"', ""))
            .collect();

        let email_idx = headers.iter().position(|h| h == "email" || h == "mail" || h == "user");
        let apikey_idx = headers.iter().position(|h| {
            h == "api_key" || h == "apikey" || h == "key" || h == "api key"
        });
        let token_idx = headers.iter().position(|h| {
            h == "access_token" || h == "token" || h == "accesstoken"
        });
        let name_idx = headers.iter().position(|h| h == "name" || h == "displayname");
        let plan_idx = headers.iter().position(|h| h == "plan" || h == "type" || h == "subscription");

        for (i, line) in lines.iter().enumerate().skip(1) {
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }

            let fields: Vec<&str> = split_csv_line(trimmed, separator);

            let email = email_idx
                .and_then(|idx| fields.get(idx))
                .map(|s| s.trim().trim_matches('"').to_string())
                .unwrap_or_default();

            if email.is_empty() {
                continue;
            }

            accounts.push(ParsedAccount {
                email,
                api_key: apikey_idx.and_then(|idx| fields.get(idx)).map(|s| s.trim().trim_matches('"').to_string()),
                access_token: token_idx.and_then(|idx| fields.get(idx)).map(|s| s.trim().trim_matches('"').to_string()),
                refresh_token: None,
                name: name_idx.and_then(|idx| fields.get(idx)).map(|s| s.trim().trim_matches('"').to_string()),
                plan: plan_idx.and_then(|idx| fields.get(idx)).map(|s| s.trim().trim_matches('"').to_string()),
                ide_type: self.config.ide_type.clone(),
                source: ImportSource::CsvFile,
                line_number: Some(i + 1),
                raw_text: Some(trimmed.to_string()),
            });
        }

        accounts
    }

    /// 解析分隔符分隔的格式 (--- 分隔块)
    fn parse_separator_separated(&self, text: &str) -> Vec<ParsedAccount> {
        let mut accounts = Vec::new();
        let blocks: Vec<&str> = text.split("\n---\n").collect();

        for (block_idx, block) in blocks.iter().enumerate() {
            let trimmed = block.trim();
            if trimmed.is_empty() {
                continue;
            }

            // 每个块可能包含多行: email\napi_key 或 email: api_key
            let lines: Vec<&str> = trimmed.lines().collect();
            let mut email = String::new();
            let mut api_key = None;
            let mut access_token = None;
            let mut name = None;

            for line in &lines {
                let line = line.trim();
                if line.is_empty() {
                    continue;
                }

                // 键值对格式
                if line.contains(':') {
                    let parts: Vec<&str> = line.splitn(2, ':').collect();
                    let key = parts[0].trim().to_lowercase();
                    let value = parts.get(1).map(|s| s.trim().to_string()).unwrap_or_default();

                    match key.as_str() {
                        "email" | "mail" | "user" | "username" => email = value,
                        "api_key" | "apikey" | "key" | "api key" => api_key = Some(value),
                        "token" | "access_token" | "accesstoken" => access_token = Some(value),
                        "name" | "displayname" | "display_name" => name = Some(value),
                        _ => {}
                    }
                } else if email.is_empty() && line.contains('@') {
                    email = line.to_string();
                } else if api_key.is_none() && !line.contains('@') {
                    api_key = Some(line.to_string());
                }
            }

            if !email.is_empty() {
                accounts.push(ParsedAccount {
                    email,
                    api_key,
                    access_token,
                    refresh_token: None,
                    name,
                    plan: None,
                    ide_type: self.config.ide_type.clone(),
                    source: ImportSource::TextPaste,
                    line_number: Some(block_idx + 1),
                    raw_text: Some(trimmed.to_string()),
                });
            }
        }

        accounts
    }

    /// 解析每行 email + api_key 的格式
    fn parse_email_apikey_per_line(&self, lines: &[&str]) -> Vec<ParsedAccount> {
        let mut accounts = Vec::new();

        // 检测分隔符
        let sep = self.config.separator.clone().unwrap_or_else(|| {
            // 自动检测: 优先 Tab, 然后逗号, 然后空格
            for line in lines {
                let trimmed = line.trim();
                if trimmed.is_empty() {
                    continue;
                }
                if trimmed.contains('\t') {
                    return "\t".to_string();
                }
                if trimmed.contains(',') {
                    return ",".to_string();
                }
                if trimmed.contains(" | ") {
                    return " | ".to_string();
                }
            }
            " ".to_string()
        });

        for (i, line) in lines.iter().enumerate() {
            let trimmed = line.trim();
            if trimmed.is_empty() || trimmed.starts_with('#') || trimmed.starts_with("//") {
                continue;
            }

            // 跳过表头
            if i == 0 && (trimmed.contains("email") || trimmed.contains("mail")) {
                continue;
            }

            let parts: Vec<&str> = if sep == " " {
                // 空格分隔: 第一个含@的是 email，其余是 api_key
                let tokens: Vec<&str> = trimmed.split_whitespace().collect();
                if tokens.len() >= 2 {
                    vec![tokens[0], &trimmed[tokens[0].len()..].trim()]
                } else {
                    tokens
                }
            } else {
                trimmed.split(&sep).map(|s| s.trim()).collect()
            };

            if parts.is_empty() {
                continue;
            }

            let email = parts[0].to_string();
            if !email.contains('@') {
                continue;
            }

            let api_key = parts.get(1).map(|s| s.to_string()).filter(|s| !s.is_empty());

            accounts.push(ParsedAccount {
                email,
                api_key,
                access_token: None,
                refresh_token: None,
                name: None,
                plan: None,
                ide_type: self.config.ide_type.clone(),
                source: ImportSource::TextPaste,
                line_number: Some(i + 1),
                raw_text: Some(trimmed.to_string()),
            });
        }

        accounts
    }
}

/// 文本格式枚举
#[derive(Debug, Clone, PartialEq)]
enum TextFormat {
    JsonArray,
    JsonLines,
    Csv,
    SeparatorSeparated,
    EmailApiKeyPerLine,
    Unknown,
}

/// CSV 行分割 (处理引号内的分隔符)
fn split_csv_line(line: &str, separator: char) -> Vec<&str> {
    let mut fields = Vec::new();
    let mut in_quotes = false;
    let mut start = 0;

    for (i, c) in line.char_indices() {
        if c == '"' {
            in_quotes = !in_quotes;
        } else if c == separator && !in_quotes {
            fields.push(&line[start..i]);
            start = i + 1;
        }
    }
    fields.push(&line[start..]);
    fields
}

// ============================================================================
// 导入管理器
// ============================================================================

/// 账号导入管理器
pub struct AccountImporter {
    config: ImportConfig,
}

impl AccountImporter {
    pub fn new(config: ImportConfig) -> Self {
        Self { config }
    }

    /// 从文本导入
    pub fn import_from_text(&self, text: &str) -> ImportResult {
        let start = std::time::Instant::now();
        let parser = AccountTextParser::new(self.config.clone());
        let accounts = parser.parse_text(text);

        self.process_parsed_accounts(accounts, start)
    }

    /// 从 JSON 文件导入
    pub fn import_from_json_file(&self, path: &str) -> ImportResult {
        let start = std::time::Instant::now();

        let content = match std::fs::read_to_string(path) {
            Ok(c) => c,
            Err(e) => {
                return ImportResult {
                    success: false,
                    total_parsed: 0,
                    valid_count: 0,
                    duplicate_count: 0,
                    invalid_count: 0,
                    accounts: Vec::new(),
                    errors: vec![ImportError {
                        line_number: None,
                        raw_text: path.to_string(),
                        error_type: ImportErrorType::EncodingError,
                        message: format!("读取文件失败: {}", e),
                    }],
                    warnings: Vec::new(),
                    duration_ms: start.elapsed().as_millis() as u64,
                };
            }
        };

        let parser = AccountTextParser::new(self.config.clone());
        let accounts = parser.parse_text(&content);
        let mut result = self.process_parsed_accounts(accounts, start);

        // 更新来源
        for acc in &mut result.accounts {
            acc.source = ImportSource::JsonFile;
        }

        result
    }

    /// 从 CSV 文件导入
    pub fn import_from_csv_file(&self, path: &str) -> ImportResult {
        let start = std::time::Instant::now();

        let content = match std::fs::read_to_string(path) {
            Ok(c) => c,
            Err(e) => {
                return ImportResult {
                    success: false,
                    total_parsed: 0,
                    valid_count: 0,
                    duplicate_count: 0,
                    invalid_count: 0,
                    accounts: Vec::new(),
                    errors: vec![ImportError {
                        line_number: None,
                        raw_text: path.to_string(),
                        error_type: ImportErrorType::EncodingError,
                        message: format!("读取文件失败: {}", e),
                    }],
                    warnings: Vec::new(),
                    duration_ms: start.elapsed().as_millis() as u64,
                };
            }
        };

        let lines: Vec<&str> = content.lines().collect();
        let parser = AccountTextParser::new(self.config.clone());
        let accounts = parser.parse_csv_lines(&lines);
        let mut result = self.process_parsed_accounts(accounts, start);

        for acc in &mut result.accounts {
            acc.source = ImportSource::CsvFile;
        }

        result
    }

    /// 处理解析后的账号 (验证、去重、统计)
    fn process_parsed_accounts(&self, accounts: Vec<ParsedAccount>, start: std::time::Instant) -> ImportResult {
        let mut errors = Vec::new();
        let mut warnings = Vec::new();
        let mut valid_accounts = Vec::new();
        let mut seen_emails = HashMap::new();
        let mut duplicate_count = 0;
        let mut invalid_count = 0;

        for (i, acc) in accounts.into_iter().enumerate() {
            // 验证 email
            if self.config.validate_emails && !is_valid_email(&acc.email) {
                invalid_count += 1;
                errors.push(ImportError {
                    line_number: acc.line_number,
                    raw_text: acc.raw_text.clone().unwrap_or_default(),
                    error_type: ImportErrorType::InvalidEmailFormat,
                    message: format!("无效的邮箱格式: {}", acc.email),
                });
                continue;
            }

            // 验证 api_key
            if self.config.validate_api_keys {
                if let Some(ref key) = acc.api_key {
                    if !is_valid_api_key_format(key) {
                        warnings.push(format!("第 {} 行: API Key 格式可能无效: {}", i + 1, key));
                    }
                }
            }

            // 去重
            if self.config.skip_duplicates {
                let email_lower = acc.email.to_lowercase();
                if seen_emails.contains_key(&email_lower) {
                    duplicate_count += 1;
                    continue;
                }
                seen_emails.insert(email_lower, i);
            }

            valid_accounts.push(acc);
        }

        let total_parsed = valid_accounts.len() + duplicate_count + invalid_count;

        ImportResult {
            success: !valid_accounts.is_empty(),
            total_parsed,
            valid_count: valid_accounts.len(),
            duplicate_count,
            invalid_count,
            accounts: valid_accounts,
            errors,
            warnings,
            duration_ms: start.elapsed().as_millis() as u64,
        }
    }

    /// 合并多个导入结果
    pub fn merge_results(results: Vec<ImportResult>) -> ImportResult {
        let mut merged = ImportResult {
            success: false,
            total_parsed: 0,
            valid_count: 0,
            duplicate_count: 0,
            invalid_count: 0,
            accounts: Vec::new(),
            errors: Vec::new(),
            warnings: Vec::new(),
            duration_ms: 0,
        };

        for r in results {
            merged.total_parsed += r.total_parsed;
            merged.valid_count += r.valid_count;
            merged.duplicate_count += r.duplicate_count;
            merged.invalid_count += r.invalid_count;
            merged.accounts.extend(r.accounts);
            merged.errors.extend(r.errors);
            merged.warnings.extend(r.warnings);
            merged.duration_ms += r.duration_ms;
        }

        merged.success = !merged.accounts.is_empty();
        merged
    }
}

// ============================================================================
// 导出管理器
// ============================================================================

/// 账号导出管理器
pub struct AccountExporter {
    config: ExportConfig,
}

impl AccountExporter {
    pub fn new(config: ExportConfig) -> Self {
        Self { config }
    }

    /// 导出账号列表
    pub fn export_accounts(&self, accounts: &[ParsedAccount]) -> ExportResult {
        let start = std::time::Instant::now();

        let content = match self.config.format {
            ExportFormat::Json => self.export_json(accounts),
            ExportFormat::Csv => self.export_csv(accounts),
            ExportFormat::Text => self.export_text(accounts),
            ExportFormat::TextWithSeparator => self.export_text_with_separator(accounts),
            ExportFormat::Markdown => self.export_markdown(accounts),
        };

        let file_size = content.len();

        // 写入文件
        let file_path = if let Some(ref path) = self.config.output_path {
            match std::fs::write(path, &content) {
                Ok(_) => Some(path.clone()),
                Err(_) => None,
            }
        } else {
            None
        };

        ExportResult {
            success: true,
            exported_count: accounts.len(),
            file_path,
            content,
            format: self.config.format.clone(),
            file_size,
            duration_ms: start.elapsed().as_millis() as u64,
        }
    }

    /// 导出为 JSON
    fn export_json(&self, accounts: &[ParsedAccount]) -> String {
        let items: Vec<serde_json::Value> = accounts.iter().map(|acc| {
            let mut map = serde_json::Map::new();
            map.insert("email".to_string(), serde_json::Value::String(acc.email.clone()));

            if let Some(ref key) = acc.api_key {
                let key_value = if self.config.mask_api_keys {
                    mask_api_key(key)
                } else {
                    key.clone()
                };
                map.insert("api_key".to_string(), serde_json::Value::String(key_value));
            }

            if self.config.include_tokens {
                if let Some(ref token) = acc.access_token {
                    map.insert("access_token".to_string(), serde_json::Value::String(token.clone()));
                }
                if let Some(ref token) = acc.refresh_token {
                    map.insert("refresh_token".to_string(), serde_json::Value::String(token.clone()));
                }
            }

            if self.config.include_name {
                if let Some(ref name) = acc.name {
                    map.insert("name".to_string(), serde_json::Value::String(name.clone()));
                }
            }

            if self.config.include_plan {
                if let Some(ref plan) = acc.plan {
                    map.insert("plan".to_string(), serde_json::Value::String(plan.clone()));
                }
            }

            map.insert("ide_type".to_string(), serde_json::Value::String(acc.ide_type.clone()));

            serde_json::Value::Object(map)
        }).collect();

        serde_json::to_string_pretty(&items).unwrap_or_else(|_| "[]".to_string())
    }

    /// 导出为 CSV
    fn export_csv(&self, accounts: &[ParsedAccount]) -> String {
        let mut lines = Vec::new();

        // 表头
        let mut headers = vec!["email".to_string(), "api_key".to_string()];
        if self.config.include_tokens {
            headers.push("access_token".to_string());
            headers.push("refresh_token".to_string());
        }
        if self.config.include_name {
            headers.push("name".to_string());
        }
        if self.config.include_plan {
            headers.push("plan".to_string());
        }
        headers.push("ide_type".to_string());
        lines.push(headers.join(","));

        // 数据行
        for acc in accounts {
            let mut fields = vec![
                csv_escape(&acc.email),
                csv_escape(acc.api_key.as_deref().unwrap_or("")),
            ];
            if self.config.include_tokens {
                fields.push(csv_escape(acc.access_token.as_deref().unwrap_or("")));
                fields.push(csv_escape(acc.refresh_token.as_deref().unwrap_or("")));
            }
            if self.config.include_name {
                fields.push(csv_escape(acc.name.as_deref().unwrap_or("")));
            }
            if self.config.include_plan {
                fields.push(csv_escape(acc.plan.as_deref().unwrap_or("")));
            }
            fields.push(csv_escape(&acc.ide_type));
            lines.push(fields.join(","));
        }

        lines.join("\n")
    }

    /// 导出为纯文本 (每行 email api_key)
    fn export_text(&self, accounts: &[ParsedAccount]) -> String {
        let mut lines = Vec::new();
        for acc in accounts {
            let key = if let Some(ref k) = acc.api_key {
                if self.config.mask_api_keys {
                    mask_api_key(k)
                } else {
                    k.clone()
                }
            } else {
                String::new()
            };

            if key.is_empty() {
                lines.push(acc.email.clone());
            } else {
                lines.push(format!("{} {} {}", acc.email, self.config.separator, key));
            }
        }
        lines.join("\n")
    }

    /// 导出为带分隔符的文本
    fn export_text_with_separator(&self, accounts: &[ParsedAccount]) -> String {
        let mut blocks = Vec::new();
        for acc in accounts {
            let mut lines = Vec::new();
            lines.push(format!("email: {}", acc.email));

            if let Some(ref key) = acc.api_key {
                let key_value = if self.config.mask_api_keys {
                    mask_api_key(key)
                } else {
                    key.clone()
                };
                lines.push(format!("api_key: {}", key_value));
            }

            if self.config.include_tokens {
                if let Some(ref token) = acc.access_token {
                    lines.push(format!("access_token: {}", token));
                }
                if let Some(ref token) = acc.refresh_token {
                    lines.push(format!("refresh_token: {}", token));
                }
            }

            if self.config.include_name {
                if let Some(ref name) = acc.name {
                    lines.push(format!("name: {}", name));
                }
            }

            if self.config.include_plan {
                if let Some(ref plan) = acc.plan {
                    lines.push(format!("plan: {}", plan));
                }
            }

            lines.push(format!("ide_type: {}", acc.ide_type));
            blocks.push(lines.join("\n"));
        }
        blocks.join("\n---\n")
    }

    /// 导出为 Markdown 表格
    fn export_markdown(&self, accounts: &[ParsedAccount]) -> String {
        let mut lines = Vec::new();

        // 表头
        let mut headers = vec!["Email".to_string(), "API Key".to_string()];
        if self.config.include_name {
            headers.push("Name".to_string());
        }
        if self.config.include_plan {
            headers.push("Plan".to_string());
        }
        headers.push("IDE Type".to_string());
        lines.push(format!("| {} |", headers.join(" | ")));

        // 分隔线
        let sep: Vec<String> = headers.iter().map(|h| "-".repeat(h.len() + 2)).collect();
        lines.push(format!("|{}|", sep.join("|")));

        // 数据行
        for acc in accounts {
            let mut fields = vec![
                acc.email.clone(),
                acc.api_key.as_deref().map(|k| {
                    if self.config.mask_api_keys { mask_api_key(k) } else { k.to_string() }
                }).unwrap_or_else(|| "-".to_string()),
            ];
            if self.config.include_name {
                fields.push(acc.name.as_deref().unwrap_or("-").to_string());
            }
            if self.config.include_plan {
                fields.push(acc.plan.as_deref().unwrap_or("-").to_string());
            }
            fields.push(acc.ide_type.clone());
            lines.push(format!("| {} |", fields.join(" | ")));
        }

        // 统计信息
        lines.push(String::new());
        lines.push(format!("**总计**: {} 个账号", accounts.len()));

        lines.join("\n")
    }
}

// ============================================================================
// 批量操作管理器
// ============================================================================

/// 批量操作管理器
pub struct BatchAccountOperator;

impl BatchAccountOperator {
    /// 批量验证账号
    pub async fn batch_validate(
        accounts: &[ParsedAccount],
        validate_fn: impl Fn(&ParsedAccount) -> bool + Send + Sync,
    ) -> BatchOperationResult {
        let start = std::time::Instant::now();
        let mut succeeded = 0;
        let mut failed = 0;
        let mut errors = Vec::new();

        for (i, acc) in accounts.iter().enumerate() {
            if validate_fn(acc) {
                succeeded += 1;
            } else {
                failed += 1;
                errors.push(BatchItemError {
                    index: i,
                    email: acc.email.clone(),
                    error: "验证失败".to_string(),
                });
            }
        }

        BatchOperationResult {
            success: failed == 0,
            total: accounts.len(),
            processed: accounts.len(),
            succeeded,
            failed,
            skipped: 0,
            errors,
            duration_ms: start.elapsed().as_millis() as u64,
        }
    }

    /// 批量去重
    pub fn deduplicate(accounts: &mut Vec<ParsedAccount>) -> usize {
        let before = accounts.len();
        let mut seen = HashMap::new();
        accounts.retain(|acc| {
            let email_lower = acc.email.to_lowercase();
            if seen.contains_key(&email_lower) {
                false
            } else {
                seen.insert(email_lower, true);
                true
            }
        });
        before - accounts.len()
    }

    /// 批量过滤无效邮箱
    pub fn filter_invalid_emails(accounts: &mut Vec<ParsedAccount>) -> usize {
        let before = accounts.len();
        accounts.retain(|acc| is_valid_email(&acc.email));
        before - accounts.len()
    }

    /// 批量按 IDE 类型过滤
    pub fn filter_by_ide_type(accounts: &[ParsedAccount], ide_type: &str) -> Vec<ParsedAccount> {
        accounts.iter()
            .filter(|acc| acc.ide_type == ide_type)
            .cloned()
            .collect()
    }

    /// 批量按 plan 过滤
    pub fn filter_by_plan(accounts: &[ParsedAccount], plan: &str) -> Vec<ParsedAccount> {
        accounts.iter()
            .filter(|acc| acc.plan.as_deref() == Some(plan))
            .cloned()
            .collect()
    }

    /// 批量排序
    pub fn sort_by_email(accounts: &mut Vec<ParsedAccount>) {
        accounts.sort_by(|a, b| a.email.to_lowercase().cmp(&b.email.to_lowercase()));
    }

    /// 批量排序 by plan
    pub fn sort_by_plan(accounts: &mut Vec<ParsedAccount>) {
        accounts.sort_by(|a, b| {
            let pa = a.plan.as_deref().unwrap_or("");
            let pb = b.plan.as_deref().unwrap_or("");
            pa.cmp(pb)
        });
    }

    /// 合并两个账号列表 (去重)
    pub fn merge_accounts(existing: &mut Vec<ParsedAccount>, new_accounts: Vec<ParsedAccount>) -> usize {
        let mut seen: std::collections::HashSet<String> = existing.iter()
            .map(|acc| acc.email.to_lowercase())
            .collect();

        let mut added = 0;
        for acc in new_accounts {
            let email_lower = acc.email.to_lowercase();
            if !seen.contains(&email_lower) {
                seen.insert(email_lower);
                existing.push(acc);
                added += 1;
            }
        }
        added
    }
}

// ============================================================================
// 账号统计
// ============================================================================

/// 账号统计器
pub struct AccountStatistics;

impl AccountStatistics {
    /// 计算账号统计信息
    pub fn compute(accounts: &[ParsedAccount]) -> AccountStats {
        let mut stats = AccountStats {
            total: accounts.len(),
            with_api_key: 0,
            with_access_token: 0,
            with_refresh_token: 0,
            by_plan: HashMap::new(),
            by_ide_type: HashMap::new(),
            by_source: HashMap::new(),
            valid_count: 0,
            invalid_count: 0,
            duplicate_count: 0,
        };

        let mut emails = std::collections::HashSet::new();

        for acc in accounts {
            if acc.api_key.is_some() {
                stats.with_api_key += 1;
            }
            if acc.access_token.is_some() {
                stats.with_access_token += 1;
            }
            if acc.refresh_token.is_some() {
                stats.with_refresh_token += 1;
            }

            let plan = acc.plan.as_deref().unwrap_or("unknown").to_string();
            *stats.by_plan.entry(plan).or_insert(0) += 1;

            *stats.by_ide_type.entry(acc.ide_type.clone()).or_insert(0) += 1;

            let source = format!("{:?}", acc.source);
            *stats.by_source.entry(source).or_insert(0) += 1;

            if is_valid_email(&acc.email) {
                stats.valid_count += 1;
            } else {
                stats.invalid_count += 1;
            }

            let email_lower = acc.email.to_lowercase();
            if emails.contains(&email_lower) {
                stats.duplicate_count += 1;
            } else {
                emails.insert(email_lower);
            }
        }

        stats
    }

    /// 生成统计摘要文本
    pub fn format_summary(stats: &AccountStats) -> String {
        let mut lines = Vec::new();
        lines.push(format!("总计: {} 个账号", stats.total));
        lines.push(format!("有效邮箱: {} 个", stats.valid_count));
        lines.push(format!("无效邮箱: {} 个", stats.invalid_count));
        lines.push(format!("重复邮箱: {} 个", stats.duplicate_count));
        lines.push(format!("含 API Key: {} 个", stats.with_api_key));
        lines.push(format!("含 Access Token: {} 个", stats.with_access_token));
        lines.push(format!("含 Refresh Token: {} 个", stats.with_refresh_token));

        if !stats.by_plan.is_empty() {
            lines.push(String::new());
            lines.push("按计划类型:".to_string());
            let mut plans: Vec<_> = stats.by_plan.iter().collect();
            plans.sort_by_key(|(_, count)| std::cmp::Reverse(**count));
            for (plan, count) in plans {
                lines.push(format!("  {}: {} 个", plan, count));
            }
        }

        if !stats.by_ide_type.is_empty() {
            lines.push(String::new());
            lines.push("按 IDE 类型:".to_string());
            let mut types: Vec<_> = stats.by_ide_type.iter().collect();
            types.sort_by_key(|(_, count)| std::cmp::Reverse(**count));
            for (ide_type, count) in types {
                lines.push(format!("  {}: {} 个", ide_type, count));
            }
        }

        lines.join("\n")
    }
}

// ============================================================================
// 文件格式检测
// ============================================================================

/// 文件格式检测器
pub struct FileFormatDetector;

impl FileFormatDetector {
    /// 检测文件类型
    pub fn detect_file_format(path: &str) -> DetectedFormat {
        let path = Path::new(path);
        let ext = path.extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_lowercase())
            .unwrap_or_default();

        match ext.as_str() {
            "json" => DetectedFormat::Json,
            "csv" => DetectedFormat::Csv,
            "tsv" => DetectedFormat::Tsv,
            "txt" | "text" => DetectedFormat::Text,
            "md" | "markdown" => DetectedFormat::Markdown,
            "db" | "sqlite" | "sqlite3" => DetectedFormat::Sqlite,
            "vscdb" => DetectedFormat::VscodeDb,
            _ => {
                // 尝试通过内容检测
                if let Ok(content) = std::fs::read_to_string(path) {
                    let first_line = content.lines().next().unwrap_or("").trim();
                    if first_line.starts_with('[') || first_line.starts_with('{') {
                        DetectedFormat::Json
                    } else if first_line.contains(',') && first_line.contains("email") {
                        DetectedFormat::Csv
                    } else if first_line.contains('\t') {
                        DetectedFormat::Tsv
                    } else {
                        DetectedFormat::Text
                    }
                } else {
                    DetectedFormat::Unknown
                }
            }
        }
    }

    /// 获取文件编码
    pub fn detect_encoding(path: &str) -> String {
        // 简单检测: 尝试 UTF-8, 然后 GBK
        if let Ok(content) = std::fs::read_to_string(path) {
            if content.is_ascii() {
                return "ascii".to_string();
            }
            "utf-8".to_string()
        } else {
            // 尝试 GBK
            let bytes = match std::fs::read(path) {
                Ok(b) => b,
                Err(_) => return "unknown".to_string(),
            };

            // 简单 BOM 检测
            if bytes.starts_with(&[0xEF, 0xBB, 0xBF]) {
                return "utf-8-bom".to_string();
            }
            if bytes.starts_with(&[0xFF, 0xFE]) {
                return "utf-16le".to_string();
            }
            if bytes.starts_with(&[0xFE, 0xFF]) {
                return "utf-16be".to_string();
            }

            "unknown".to_string()
        }
    }

    /// 获取文件大小 (人类可读)
    pub fn format_file_size(path: &str) -> String {
        match std::fs::metadata(path) {
            Ok(meta) => format_size(meta.len()),
            Err(_) => "未知".to_string(),
        }
    }
}

/// 检测到的文件格式
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub enum DetectedFormat {
    Json,
    Csv,
    Tsv,
    Text,
    Markdown,
    Sqlite,
    VscodeDb,
    Unknown,
}

// ============================================================================
// 导入历史记录
// ============================================================================

/// 导入历史记录条目
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ImportHistoryEntry {
    pub id: String,
    pub timestamp: String,
    pub source: ImportSource,
    pub ide_type: String,
    pub total_parsed: usize,
    pub valid_count: usize,
    pub duplicate_count: usize,
    pub invalid_count: usize,
    pub duration_ms: u64,
    pub file_path: Option<String>,
}

/// 导入历史管理器
pub struct ImportHistory {
    entries: Vec<ImportHistoryEntry>,
    max_entries: usize,
    history_file: PathBuf,
}

impl ImportHistory {
    pub fn new(data_dir: &Path) -> Self {
        let history_file = data_dir.join("import_history.json");
        let entries = if history_file.exists() {
            std::fs::read_to_string(&history_file)
                .ok()
                .and_then(|content| serde_json::from_str(&content).ok())
                .unwrap_or_default()
        } else {
            Vec::new()
        };

        Self {
            entries,
            max_entries: 100,
            history_file,
        }
    }

    /// 添加导入记录
    pub fn add_entry(&mut self, result: &ImportResult, source: ImportSource, ide_type: &str, file_path: Option<String>) {
        let entry = ImportHistoryEntry {
            id: format!("import_{}", Utc::now().timestamp_millis()),
            timestamp: Local::now().format("%Y-%m-%d %H:%M:%S").to_string(),
            source,
            ide_type: ide_type.to_string(),
            total_parsed: result.total_parsed,
            valid_count: result.valid_count,
            duplicate_count: result.duplicate_count,
            invalid_count: result.invalid_count,
            duration_ms: result.duration_ms,
            file_path,
        };

        self.entries.insert(0, entry);

        // 限制历史记录数量
        if self.entries.len() > self.max_entries {
            self.entries.truncate(self.max_entries);
        }

        // 持久化
        self.save();
    }

    /// 获取历史记录
    pub fn get_entries(&self) -> &[ImportHistoryEntry] {
        &self.entries
    }

    /// 获取最近 N 条记录
    pub fn get_recent(&self, count: usize) -> Vec<&ImportHistoryEntry> {
        self.entries.iter().take(count).collect()
    }

    /// 清空历史记录
    pub fn clear(&mut self) {
        self.entries.clear();
        self.save();
    }

    /// 保存到文件
    fn save(&self) {
        if let Some(parent) = self.history_file.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if let Ok(json) = serde_json::to_string_pretty(&self.entries) {
            let _ = std::fs::write(&self.history_file, json);
        }
    }

    /// 获取统计摘要
    pub fn get_summary(&self) -> ImportHistorySummary {
        let total_imports = self.entries.len();
        let total_accounts: usize = self.entries.iter().map(|e| e.valid_count).sum();
        let total_duplicates: usize = self.entries.iter().map(|e| e.duplicate_count).sum();
        let total_invalid: usize = self.entries.iter().map(|e| e.invalid_count).sum();
        let total_duration: u64 = self.entries.iter().map(|e| e.duration_ms).sum();

        let last_import = self.entries.first().map(|e| e.timestamp.clone());

        ImportHistorySummary {
            total_imports,
            total_accounts,
            total_duplicates,
            total_invalid,
            total_duration_ms: total_duration,
            last_import,
        }
    }
}

/// 导入历史摘要
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ImportHistorySummary {
    pub total_imports: usize,
    pub total_accounts: usize,
    pub total_duplicates: usize,
    pub total_invalid: usize,
    pub total_duration_ms: u64,
    pub last_import: Option<String>,
}

// ============================================================================
// 导出历史记录
// ============================================================================

/// 导出历史记录条目
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExportHistoryEntry {
    pub id: String,
    pub timestamp: String,
    pub format: ExportFormat,
    pub exported_count: usize,
    pub file_path: Option<String>,
    pub file_size: usize,
    pub duration_ms: u64,
    pub include_tokens: bool,
    pub mask_api_keys: bool,
}

/// 导出历史管理器
pub struct ExportHistory {
    entries: Vec<ExportHistoryEntry>,
    max_entries: usize,
    history_file: PathBuf,
}

impl ExportHistory {
    pub fn new(data_dir: &Path) -> Self {
        let history_file = data_dir.join("export_history.json");
        let entries = if history_file.exists() {
            std::fs::read_to_string(&history_file)
                .ok()
                .and_then(|content| serde_json::from_str(&content).ok())
                .unwrap_or_default()
        } else {
            Vec::new()
        };

        Self {
            entries,
            max_entries: 100,
            history_file,
        }
    }

    /// 添加导出记录
    pub fn add_entry(&mut self, result: &ExportResult, config: &ExportConfig) {
        let entry = ExportHistoryEntry {
            id: format!("export_{}", Utc::now().timestamp_millis()),
            timestamp: Local::now().format("%Y-%m-%d %H:%M:%S").to_string(),
            format: result.format.clone(),
            exported_count: result.exported_count,
            file_path: result.file_path.clone(),
            file_size: result.file_size,
            duration_ms: result.duration_ms,
            include_tokens: config.include_tokens,
            mask_api_keys: config.mask_api_keys,
        };

        self.entries.insert(0, entry);

        if self.entries.len() > self.max_entries {
            self.entries.truncate(self.max_entries);
        }

        self.save();
    }

    /// 获取历史记录
    pub fn get_entries(&self) -> &[ExportHistoryEntry] {
        &self.entries
    }

    /// 清空历史记录
    pub fn clear(&mut self) {
        self.entries.clear();
        self.save();
    }

    /// 保存到文件
    fn save(&self) {
        if let Some(parent) = self.history_file.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if let Ok(json) = serde_json::to_string_pretty(&self.entries) {
            let _ = std::fs::write(&self.history_file, json);
        }
    }
}

// ============================================================================
// 辅助函数
// ============================================================================

/// 验证邮箱格式
pub fn is_valid_email(email: &str) -> bool {
    let email = email.trim();
    if email.is_empty() {
        return false;
    }

    // 基本格式检查
    let parts: Vec<&str> = email.split('@').collect();
    if parts.len() != 2 {
        return false;
    }

    let local = parts[0];
    let domain = parts[1];

    if local.is_empty() || domain.is_empty() {
        return false;
    }

    // 域名必须包含点
    if !domain.contains('.') {
        return false;
    }

    // 域名各部分不能为空
    for part in domain.split('.') {
        if part.is_empty() {
            return false;
        }
    }

    // local 部分长度检查
    if local.len() > 64 {
        return false;
    }

    // domain 部分长度检查
    if domain.len() > 253 {
        return false;
    }

    // 基本字符合注 (允许字母、数字、点、下划线、连字符、加号)
    let valid_local_chars = |c: char| -> bool {
        c.is_ascii_alphanumeric() || c == '.' || c == '_' || c == '-' || c == '+'
    };

    if !local.chars().all(valid_local_chars) {
        return false;
    }

    let valid_domain_chars = |c: char| -> bool {
        c.is_ascii_alphanumeric() || c == '.' || c == '-'
    };

    if !domain.chars().all(valid_domain_chars) {
        return false;
    }

    true
}

/// 验证 API Key 格式
pub fn is_valid_api_key_format(key: &str) -> bool {
    let key = key.trim();
    if key.is_empty() {
        return false;
    }

    // 基本长度检查 (大多数 API Key 至少 16 字符)
    if key.len() < 8 {
        return false;
    }

    // 不能全是相同字符
    let first = key.chars().next().unwrap();
    if key.chars().all(|c| c == first) {
        return false;
    }

    // 不能是明显的占位符
    let lower = key.to_lowercase();
    if lower.contains("placeholder") || lower.contains("example") || lower.contains("your_api_key") {
        return false;
    }

    true
}

/// 脱敏 API Key
pub fn mask_api_key(key: &str) -> String {
    if key.len() <= 8 {
        return "****".to_string();
    }

    let prefix = &key[..4];
    let suffix = &key[key.len()-4..];
    let middle: String = key[4..key.len()-4].chars().map(|_| '*').collect();

    format!("{}{}{}", prefix, middle, suffix)
}

/// CSV 字段转义
fn csv_escape(field: &str) -> String {
    if field.contains(',') || field.contains('"') || field.contains('\n') {
        format!("\"{}\"", field.replace('"', "\"\""))
    } else {
        field.to_string()
    }
}

/// 格式化文件大小
pub fn format_size(bytes: u64) -> String {
    const KB: u64 = 1024;
    const MB: u64 = KB * 1024;
    const GB: u64 = MB * 1024;

    if bytes >= GB {
        format!("{:.2} GB", bytes as f64 / GB as f64)
    } else if bytes >= MB {
        format!("{:.2} MB", bytes as f64 / MB as f64)
    } else if bytes >= KB {
        format!("{:.2} KB", bytes as f64 / KB as f64)
    } else {
        format!("{} B", bytes)
    }
}

/// 生成导出文件名
pub fn generate_export_filename(ide_type: &str, format: &ExportFormat) -> String {
    let timestamp = Local::now().format("%Y%m%d_%H%M%S");
    let ext = match format {
        ExportFormat::Json => "json",
        ExportFormat::Csv => "csv",
        ExportFormat::Text | ExportFormat::TextWithSeparator => "txt",
        ExportFormat::Markdown => "md",
    };
    format!("{}_accounts_{}.{}", ide_type, timestamp, ext)
}

/// 生成默认导出路径
pub fn get_default_export_path(data_dir: &Path, ide_type: &str, format: &ExportFormat) -> PathBuf {
    let export_dir = data_dir.join("exports");
    let _ = std::fs::create_dir_all(&export_dir);
    let filename = generate_export_filename(ide_type, format);
    export_dir.join(filename)
}

// ============================================================================
// 快速导入函数 (便捷 API)
// ============================================================================

/// 快速导入: 从文本解析账号
pub fn quick_parse_accounts(text: &str, ide_type: &str) -> Vec<ParsedAccount> {
    let config = ImportConfig {
        ide_type: ide_type.to_string(),
        ..Default::default()
    };
    let parser = AccountTextParser::new(config);
    parser.parse_text(text)
}

/// 快速导入: 从文件导入账号
pub fn quick_import_from_file(path: &str, ide_type: &str) -> ImportResult {
    let config = ImportConfig {
        ide_type: ide_type.to_string(),
        ..Default::default()
    };
    let importer = AccountImporter::new(config);

    let format = FileFormatDetector::detect_file_format(path);
    match format {
        DetectedFormat::Json => importer.import_from_json_file(path),
        DetectedFormat::Csv | DetectedFormat::Tsv => importer.import_from_csv_file(path),
        _ => {
            // 尝试作为文本读取
            match std::fs::read_to_string(path) {
                Ok(content) => importer.import_from_text(&content),
                Err(e) => ImportResult {
                    success: false,
                    total_parsed: 0,
                    valid_count: 0,
                    duplicate_count: 0,
                    invalid_count: 0,
                    accounts: Vec::new(),
                    errors: vec![ImportError {
                        line_number: None,
                        raw_text: path.to_string(),
                        error_type: ImportErrorType::EncodingError,
                        message: format!("读取文件失败: {}", e),
                    }],
                    warnings: Vec::new(),
                    duration_ms: 0,
                },
            }
        }
    }
}

/// 快速导出: 导出账号到 JSON 字符串
pub fn quick_export_to_json(accounts: &[ParsedAccount]) -> String {
    let config = ExportConfig {
        format: ExportFormat::Json,
        ..Default::default()
    };
    let exporter = AccountExporter::new(config);
    let result = exporter.export_accounts(accounts);
    result.content
}

/// 快速导出: 导出账号到 CSV 字符串
pub fn quick_export_to_csv(accounts: &[ParsedAccount]) -> String {
    let config = ExportConfig {
        format: ExportFormat::Csv,
        ..Default::default()
    };
    let exporter = AccountExporter::new(config);
    let result = exporter.export_accounts(accounts);
    result.content
}

/// 快速导出: 导出账号到文本
pub fn quick_export_to_text(accounts: &[ParsedAccount], separator: &str) -> String {
    let config = ExportConfig {
        format: ExportFormat::TextWithSeparator,
        separator: separator.to_string(),
        ..Default::default()
    };
    let exporter = AccountExporter::new(config);
    let result = exporter.export_accounts(accounts);
    result.content
}

/// 智能格式检测 + 解析
pub fn smart_detect_and_parse(content: &str, ide_type: &str) -> (DetectedFormat, Vec<ParsedAccount>) {
    let config = ImportConfig {
        ide_type: ide_type.to_string(),
        auto_detect_format: true,
        ..Default::default()
    };
    let parser = AccountTextParser::new(config);

    // 检测格式
    let lines: Vec<&str> = content.lines().collect();
    let first_non_empty = lines.iter().find(|l| !l.trim().is_empty()).map(|l| l.trim()).unwrap_or("");

    let format = if first_non_empty.starts_with('[') {
        DetectedFormat::Json
    } else if first_non_empty.starts_with('{') {
        DetectedFormat::Json
    } else if first_non_empty.contains(',') && (first_non_empty.contains("email") || first_non_empty.contains("mail")) {
        DetectedFormat::Csv
    } else if first_non_empty.contains('\t') && (first_non_empty.contains("email") || first_non_empty.contains("mail")) {
        DetectedFormat::Tsv
    } else if content.contains("\n---\n") {
        DetectedFormat::Text
    } else {
        DetectedFormat::Text
    };

    let accounts = parser.parse_text(content);
    (format, accounts)
}

// ============================================================================
// 数据转换
// ============================================================================

/// 将 ParsedAccount 转换为 serde_json::Value
pub fn account_to_json_value(acc: &ParsedAccount) -> serde_json::Value {
    let mut map = serde_json::Map::new();
    map.insert("email".to_string(), serde_json::Value::String(acc.email.clone()));

    if let Some(ref key) = acc.api_key {
        map.insert("api_key".to_string(), serde_json::Value::String(key.clone()));
    }
    if let Some(ref token) = acc.access_token {
        map.insert("access_token".to_string(), serde_json::Value::String(token.clone()));
    }
    if let Some(ref token) = acc.refresh_token {
        map.insert("refresh_token".to_string(), serde_json::Value::String(token.clone()));
    }
    if let Some(ref name) = acc.name {
        map.insert("name".to_string(), serde_json::Value::String(name.clone()));
    }
    if let Some(ref plan) = acc.plan {
        map.insert("plan".to_string(), serde_json::Value::String(plan.clone()));
    }

    map.insert("ide_type".to_string(), serde_json::Value::String(acc.ide_type.clone()));
    map.insert("source".to_string(), serde_json::Value::String(format!("{:?}", acc.source)));

    if let Some(line) = acc.line_number {
        map.insert("line_number".to_string(), serde_json::Value::Number(serde_json::Number::from(line)));
    }

    serde_json::Value::Object(map)
}

/// 从 serde_json::Value 转换为 ParsedAccount
pub fn account_from_json_value(value: &serde_json::Value) -> Option<ParsedAccount> {
    let obj = value.as_object()?;

    let email = obj.get("email")?.as_str()?.to_string();
    if email.is_empty() {
        return None;
    }

    let api_key = obj.get("api_key").and_then(|v| v.as_str()).map(|s| s.to_string());
    let access_token = obj.get("access_token").and_then(|v| v.as_str()).map(|s| s.to_string());
    let refresh_token = obj.get("refresh_token").and_then(|v| v.as_str()).map(|s| s.to_string());
    let name = obj.get("name").and_then(|v| v.as_str()).map(|s| s.to_string());
    let plan = obj.get("plan").and_then(|v| v.as_str()).map(|s| s.to_string());
    let ide_type = obj.get("ide_type").and_then(|v| v.as_str()).unwrap_or("unknown").to_string();

    Some(ParsedAccount {
        email,
        api_key,
        access_token,
        refresh_token,
        name,
        plan,
        ide_type,
        source: ImportSource::JsonFile,
        line_number: None,
        raw_text: Some(serde_json::to_string(value).unwrap_or_default()),
    })
}

/// 批量将 JSON 数组转换为 ParsedAccount 列表
pub fn accounts_from_json_array(json_str: &str) -> Result<Vec<ParsedAccount>, String> {
    let value: serde_json::Value = serde_json::from_str(json_str)
        .map_err(|e| format!("JSON 解析失败: {}", e))?;

    let arr = value.as_array()
        .ok_or_else(|| "JSON 不是数组".to_string())?;

    let mut accounts = Vec::new();
    for item in arr {
        if let Some(acc) = account_from_json_value(item) {
            accounts.push(acc);
        }
    }

    Ok(accounts)
}

// ============================================================================
// 测试
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_is_valid_email() {
        assert!(is_valid_email("user@example.com"));
        assert!(is_valid_email("user.name@domain.co.uk"));
        assert!(is_valid_email("user+tag@gmail.com"));
        assert!(!is_valid_email(""));
        assert!(!is_valid_email("notanemail"));
        assert!(!is_valid_email("@domain.com"));
        assert!(!is_valid_email("user@"));
        assert!(!is_valid_email("user@domain"));
    }

    #[test]
    fn test_mask_api_key() {
        assert_eq!(mask_api_key("sk-1234567890abcdef"), "sk-1****cdef");
        assert_eq!(mask_api_key("short"), "****");
        assert_eq!(mask_api_key("12345678"), "****");
        assert_eq!(mask_api_key("123456789"), "1234*6789");
    }

    #[test]
    fn test_parse_email_per_line() {
        let text = "user1@example.com sk-key1\nuser2@example.com sk-key2\n";
        let config = ImportConfig::default();
        let parser = AccountTextParser::new(config);
        let accounts = parser.parse_text(text);
        assert_eq!(accounts.len(), 2);
        assert_eq!(accounts[0].email, "user1@example.com");
        assert_eq!(accounts[1].email, "user2@example.com");
    }

    #[test]
    fn test_parse_json_array() {
        let text = r#"[{"email":"a@b.com","api_key":"key1"},{"email":"c@d.com","api_key":"key2"}]"#;
        let config = ImportConfig::default();
        let parser = AccountTextParser::new(config);
        let accounts = parser.parse_text(text);
        assert_eq!(accounts.len(), 2);
    }

    #[test]
    fn test_csv_escape() {
        assert_eq!(csv_escape("simple"), "simple");
        assert_eq!(csv_escape("has,comma"), "\"has,comma\"");
        assert_eq!(csv_escape("has\"quote"), "\"has\"\"quote\"");
    }

    #[test]
    fn test_format_size() {
        assert_eq!(format_size(100), "100 B");
        assert_eq!(format_size(1024), "1.00 KB");
        assert_eq!(format_size(1048576), "1.00 MB");
        assert_eq!(format_size(1073741824), "1.00 GB");
    }

    #[test]
    fn test_deduplicate() {
        let mut accounts = vec![
            ParsedAccount { email: "a@b.com".to_string(), api_key: Some("k1".to_string()), access_token: None, refresh_token: None, name: None, plan: None, ide_type: "windsurf".to_string(), source: ImportSource::TextPaste, line_number: None, raw_text: None },
            ParsedAccount { email: "A@B.COM".to_string(), api_key: Some("k2".to_string()), access_token: None, refresh_token: None, name: None, plan: None, ide_type: "windsurf".to_string(), source: ImportSource::TextPaste, line_number: None, raw_text: None },
            ParsedAccount { email: "c@d.com".to_string(), api_key: Some("k3".to_string()), access_token: None, refresh_token: None, name: None, plan: None, ide_type: "windsurf".to_string(), source: ImportSource::TextPaste, line_number: None, raw_text: None },
        ];
        let removed = BatchAccountOperator::deduplicate(&mut accounts);
        assert_eq!(removed, 1);
        assert_eq!(accounts.len(), 2);
    }
}
