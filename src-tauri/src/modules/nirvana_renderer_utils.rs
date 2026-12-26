/**
 * 渲染进程工具函数模块
 *
 * 移植自: renderer_modules/utils.js (2622 行)
 *
 * 包含:
 *   - 平台检测与系统信息
 *   - PowerShell 持久化进程管理
 *   - 字符串解析与清理工具
 *   - 系统编码检测
 *   - smartctl 路径检测
 *   - 树莓派检测与硬件版本查询
 *   - macOS plist 解析
 *   - 版本比较
 *   - Mac 型号映射表
 *   - 反调试/反篡改检查
 *   - 递归文件列表
 *   - 辅助工具对象
 */

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use tracing::{debug, warn};

// ============================================================================
// 类型定义
// ============================================================================

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RaspberryPiInfo {
    pub model: String,
    pub serial: String,
    pub revision_code: String,
    pub memory: u64,
    pub manufacturer: String,
    pub processor: String,
    pub pi_type: String,
    pub revision: String,
}

#[derive(Debug)]
pub struct PowerShellSession {
    pub process: Option<std::process::Child>,
    pub pid: Option<u32>,
    pub output_buffer: String,
}

// ============================================================================
// 平台检测
// ============================================================================

/// 检测当前平台
pub fn detect_platform() -> &'static str {
    if cfg!(target_os = "windows") {
        "win32"
    } else if cfg!(target_os = "macos") {
        "darwin"
    } else if cfg!(target_os = "linux") {
        "linux"
    } else {
        "unknown"
    }
}

/// 是否为 Windows 平台
pub fn is_windows() -> bool {
    cfg!(target_os = "windows")
}

/// 是否为 macOS 平台
pub fn is_macos() -> bool {
    cfg!(target_os = "macos")
}

/// 是否为 Linux 平台
pub fn is_linux() -> bool {
    cfg!(target_os = "linux")
}

// ============================================================================
// PowerShell 持久化进程管理
// ============================================================================

/// PowerShell 会话管理器
///
/// 在 Windows 上维护一个持久化的 PowerShell 进程，
/// 避免每次执行命令都启动新进程的开销。
pub struct PowerShellManager {
    session: Option<PowerShellSession>,
    is_initialized: bool,
}

impl PowerShellManager {
    pub fn new() -> Self {
        PowerShellManager {
            session: None,
            is_initialized: false,
        }
    }

    /// 启动持久化 PowerShell 进程
    pub fn start(&mut self) -> bool {
        if self.is_initialized {
            return true;
        }

        if !is_windows() {
            return false;
        }

        match Command::new("powershell")
            .args([
                "-NoProfile",
                "-NoLogo",
                "-InputFormat",
                "Text",
                "-NoExit",
                "-ExecutionPolicy",
                "Unrestricted",
                "-Command",
                "-",
            ])
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()
        {
            Ok(child) => {
                self.session = Some(PowerShellSession {
                    process: Some(child),
                    pid: None,
                    output_buffer: String::new(),
                });
                self.is_initialized = true;
                debug!("[PowerShell] 持久化进程已启动");
                true
            }
            Err(e) => {
                warn!("[PowerShell] 启动失败: {}", e);
                false
            }
        }
    }

    /// 执行 PowerShell 命令
    pub fn exec(&mut self, cmd: &str) -> String {
        if !is_windows() {
            return String::new();
        }

        // 简化版本：每次执行新命令
        let output = Command::new("powershell")
            .args([
                "-NoProfile",
                "-NoLogo",
                "-InputFormat",
                "Text",
                "-ExecutionPolicy",
                "Unrestricted",
                "-Command",
                cmd,
            ])
            .output();

        match output {
            Ok(out) => String::from_utf8_lossy(&out.stdout).to_string(),
            Err(e) => {
                warn!("[PowerShell] 执行失败: {}", e);
                String::new()
            }
        }
    }

    /// 释放 PowerShell 进程
    pub fn release(&mut self) {
        if let Some(ref mut session) = self.session {
            if let Some(ref mut process) = session.process {
                let _ = process.kill();
                let _ = process.wait();
            }
        }
        self.session = None;
        self.is_initialized = false;
        debug!("[PowerShell] 进程已释放");
    }
}

impl Drop for PowerShellManager {
    fn drop(&mut self) {
        self.release();
    }
}

// ============================================================================
// 系统编码检测
// ============================================================================

/// 获取系统编码
///
/// Windows: 通过 chcp 命令获取当前代码页
/// Unix: 通过 $LANG 环境变量获取编码
pub fn get_codepage() -> String {
    if is_windows() {
        match Command::new("cmd")
            .args(["/C", "chcp"])
            .output()
        {
            Ok(out) => {
                let stdout = String::from_utf8_lossy(&out.stdout);
                let line = stdout.lines().next().unwrap_or("");
                let parts: Vec<&str> = line.split(':').collect();
                if parts.len() > 1 {
                    parts[1].replace('.', "").trim().to_string()
                } else {
                    "437".to_string()
                }
            }
            Err(_) => "437".to_string(),
        }
    } else {
        match Command::new("sh")
            .args(["-c", "echo $LANG"])
            .output()
        {
            Ok(out) => {
                let stdout = String::from_utf8_lossy(&out.stdout);
                let line = stdout.lines().next().unwrap_or("");
                let parts: Vec<&str> = line.split('.').collect();
                if parts.len() > 1 {
                    parts[1].trim().to_string()
                } else {
                    "UTF-8".to_string()
                }
            }
            Err(_) => "UTF-8".to_string(),
        }
    }
}

// ============================================================================
// smartctl 路径检测
// ============================================================================

/// 检测 smartctl 工具路径
pub fn get_smartctl_path() -> Option<String> {
    if is_windows() {
        match Command::new("cmd")
            .args(["/C", "WHERE smartctl 2>nul"])
            .output()
        {
            Ok(out) => {
                let stdout = String::from_utf8_lossy(&out.stdout);
                let first_line = stdout.lines().next().unwrap_or("");
                if first_line.contains(":\\") {
                    Some(first_line.trim().to_string())
                } else {
                    None
                }
            }
            Err(_) => None,
        }
    } else {
        match Command::new("sh")
            .args(["-c", "which smartctl 2>/dev/null"])
            .output()
        {
            Ok(out) => {
                let stdout = String::from_utf8_lossy(&out.stdout);
                if stdout.trim().is_empty() {
                    None
                } else {
                    Some(stdout.trim().to_string())
                }
            }
            Err(_) => None,
        }
    }
}

// ============================================================================
// 树莓派检测
// ============================================================================

/// 树莓派芯片型号列表
const RASPBERRY_PI_CHIPS: &[&str] = &[
    "BCM2708", "BCM2709", "BCM2710", "BCM2711", "BCM2712", "BCM2835", "BCM2836", "BCM2837",
    "BCM2837B0",
];

/// 检测是否为树莓派
pub fn is_raspberry_pi(cpuinfo_lines: Option<&[String]>) -> bool {
    let lines: Vec<String> = match cpuinfo_lines {
        Some(l) => l.to_vec(),
        None => match fs::read_to_string("/proc/cpuinfo") {
            Ok(content) => content.lines().map(|s| s.to_string()).collect(),
            Err(_) => return false,
        },
    };

    // 查找 Hardware 字段
    let hardware = find_value_in_lines(&lines, "hardware");
    if let Some(hw) = &hardware {
        if RASPBERRY_PI_CHIPS.iter().any(|c| c == hw) {
            return true;
        }
    }

    // 查找 Model 字段
    let model = find_value_in_lines(&lines, "model");
    if let Some(m) = &model {
        if m.contains("Raspberry Pi") {
            return true;
        }
    }

    false
}

/// 检测是否为 Raspbian 系统
pub fn is_raspbian() -> bool {
    match fs::read_to_string("/etc/os-release") {
        Ok(content) => {
            let lines: Vec<String> = content.lines().map(|s| s.to_string()).collect();
            if let Some(id) = find_value_in_lines(&lines, "id") {
                id.contains("raspbian")
            } else {
                false
            }
        }
        Err(_) => false,
    }
}

/// 从文本行中查找键值
pub fn find_value_in_lines(lines: &[String], key: &str) -> Option<String> {
    let key_lower = key.to_lowercase();
    for line in lines {
        let line_lower = line.to_lowercase();

        // 尝试 "key : value" 格式
        if let Some(pos) = line_lower.find(&key_lower) {
            let after_key = &line[pos + key.len()..];
            // 跳过冒号和空格
            let value = after_key
                .trim_start_matches(|c: char| c == ':' || c == ' ' || c == '\t');
            if !value.is_empty() {
                return Some(value.trim().to_string());
            }
        }

        // 尝试 "key=value" 格式
        if line_lower.starts_with(&format!("{}=", key_lower)) {
            let value = &line[key.len() + 1..];
            return Some(value.trim().to_string());
        }
    }
    None
}

// ============================================================================
// 树莓派硬件版本查询
// ============================================================================

/// 树莓派 Revision 编码表 (旧格式)
fn get_legacy_revision_table() -> HashMap<&'static str, RaspberryPiInfo> {
    let mut table = HashMap::new();

    let entries = vec![
        ("0002", "B", "1.0", 256, "Egoman", "BCM2835"),
        ("0003", "B", "1.0", 256, "Egoman", "BCM2835"),
        ("0004", "B", "2.0", 256, "Sony UK", "BCM2835"),
        ("0005", "B", "2.0", 256, "Qisda", "BCM2835"),
        ("0006", "B", "2.0", 256, "Egoman", "BCM2835"),
        ("0007", "A", "2.0", 256, "Egoman", "BCM2835"),
        ("0008", "A", "2.0", 256, "Sony UK", "BCM2835"),
        ("0009", "A", "2.0", 256, "Qisda", "BCM2835"),
        ("000d", "B", "2.0", 512, "Egoman", "BCM2835"),
        ("000e", "B", "2.0", 512, "Sony UK", "BCM2835"),
        ("000f", "B", "2.0", 512, "Egoman", "BCM2835"),
        ("0010", "B+", "1.2", 512, "Sony UK", "BCM2835"),
        ("0011", "CM1", "1.0", 512, "Sony UK", "BCM2835"),
        ("0012", "A+", "1.1", 256, "Sony UK", "BCM2835"),
        ("0013", "B+", "1.2", 512, "Embest", "BCM2835"),
        ("0014", "CM1", "1.0", 512, "Embest", "BCM2835"),
        ("0015", "A+", "1.1", 256, "512MB Embest", "BCM2835"),
    ];

    for (code, pi_type, rev, mem, mfr, proc) in entries {
        table.insert(
            code,
            RaspberryPiInfo {
                model: String::new(),
                serial: String::new(),
                revision_code: code.to_string(),
                memory: mem,
                manufacturer: mfr.to_string(),
                processor: proc.to_string(),
                pi_type: pi_type.to_string(),
                revision: rev.to_string(),
            },
        );
    }

    table
}

/// 树莓派型号映射表 (新格式)
fn get_model_type_map() -> HashMap<&'static str, &'static str> {
    let mut map = HashMap::new();
    let entries = vec![
        ("00", "A"),
        ("01", "B"),
        ("02", "A+"),
        ("03", "B+"),
        ("04", "2B"),
        ("05", "Alpha (early prototype)"),
        ("06", "CM1"),
        ("08", "3B"),
        ("09", "Zero"),
        ("0a", "CM3"),
        ("0c", "Zero W"),
        ("0d", "3B+"),
        ("0e", "3A+"),
        ("0f", "Internal use only"),
        ("10", "CM3+"),
        ("11", "4B"),
        ("12", "Zero 2 W"),
        ("13", "400"),
        ("14", "CM4"),
        ("15", "CM4S"),
        ("16", "Internal use only"),
        ("17", "5"),
        ("18", "CM5"),
        ("19", "500/500+"),
        ("1a", "CM5 Lite"),
    ];
    for (code, name) in entries {
        map.insert(code, name);
    }
    map
}

/// 处理器列表
const PI_PROCESSORS: &[&str] = &["BCM2835", "BCM2836", "BCM2837", "BCM2711", "BCM2712"];

/// 制造商列表
const PI_MANUFACTURERS: &[&str] = &["Sony UK", "Egoman", "Embest", "Sony Japan", "Embest", "Stadium"];

/// 获取树莓派硬件版本信息
pub fn get_raspberry_pi_revision(cpuinfo_lines: Option<&[String]>) -> Option<RaspberryPiInfo> {
    let lines: Vec<String> = match cpuinfo_lines {
        Some(l) => l.to_vec(),
        None => match fs::read_to_string("/proc/cpuinfo") {
            Ok(content) => content.lines().map(|s| s.to_string()).collect(),
            Err(_) => return None,
        },
    };

    let revision = find_value_in_lines(&lines, "revision").unwrap_or_default();
    let model = find_value_in_lines(&lines, "model").unwrap_or_default();
    let serial = find_value_in_lines(&lines, "serial").unwrap_or_default();

    // 检查旧格式
    let legacy_table = get_legacy_revision_table();
    if let Some(info) = legacy_table.get(revision.as_str()) {
        let mut result = info.clone();
        result.model = model;
        result.serial = serial;
        return Some(result);
    }

    // 新格式: 解析 8 位 revision 编码
    let padded = format!("{:0>8}", revision.to_lowercase());
    if padded.len() < 8 {
        return None;
    }

    let chars: Vec<char> = padded.chars().collect();

    // 位 [2:4] = 内存大小指数
    let mem_bits = &padded[2..5];
    let mem_index = u8::from_str_radix(mem_bits, 2).unwrap_or(0);
    let memory = 256u64 * 2u64.pow(mem_index as u32);

    // 位 [3] = 制造商
    let mfr_index = chars[3].to_digit(10).unwrap_or(0) as usize;
    let manufacturer = PI_MANUFACTURERS
        .get(mfr_index)
        .unwrap_or(&"Unknown")
        .to_string();

    // 位 [4] = 处理器
    let proc_index = chars[4].to_digit(10).unwrap_or(0) as usize;
    let processor = PI_PROCESSORS
        .get(proc_index)
        .unwrap_or(&"Unknown")
        .to_string();

    // 位 [5:7] = 型号
    let model_code = &padded[5..7];
    let model_map = get_model_type_map();
    let pi_type = model_map
        .get(model_code)
        .unwrap_or(&"")
        .to_string();

    let revision_str = format!("1.{}", chars[7]);

    Some(RaspberryPiInfo {
        model,
        serial,
        revision_code: revision,
        memory,
        manufacturer,
        processor,
        pi_type,
        revision: revision_str,
    })
}

/// 获取树莓派 GPU 型号
pub fn get_raspberry_pi_gpu(cpuinfo_lines: Option<&[String]>) -> String {
    match get_raspberry_pi_revision(cpuinfo_lines) {
        Some(info) => match info.pi_type.as_str() {
            "4B" | "CM4" | "CM4S" | "400" => "VideoCore VI".to_string(),
            "5" | "500" => "VideoCore VII".to_string(),
            _ => "VideoCore IV".to_string(),
        },
        None => "VideoCore IV".to_string(),
    }
}

// ============================================================================
// 字符串清理/工具函数
// ============================================================================

/// 清理字符串中的特殊字符，限制最大长度 2000
///
/// 移除: > < * ? [ ] | ˚ $ ; & ] # \ \t \n \r ' ` " 等多余字符
pub fn sanitize_string(input: &str, keep_special: bool) -> String {
    let max_len = input.len().min(2000);
    let mut result = String::with_capacity(max_len);

    for (i, ch) in input.chars().enumerate() {
        if i > max_len {
            break;
        }

        let should_skip = matches!(
            ch,
            '>' | '<'
                | '*'
                | '?'
                | '['
                | ']'
                | '|'
                | '˚'
                | '$'
                | ';'
                | '&'
                | '#'
                | '\\'
                | '\t'
                | '\n'
                | '\r'
                | '\''
                | '`'
                | '"'
        ) || (ch.len_utf8() > 1)
            || (!keep_special && matches!(ch, '(' | ')' | '@' | ' ' | '{' | ';' | '}'));

        if !should_skip {
            result.push(ch);
        }
    }

    result
}

/// 安全整数解析
pub fn parse_int_safe(s: &str) -> i64 {
    s.trim().parse::<i64>().unwrap_or(0)
}

/// 从字符串中提取数字和字母
pub fn extract_numbers_and_letters(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .collect()
}

/// 十六进制转 8 位二进制字符串
pub fn hex_to_binary(hex_str: &str) -> String {
    match u8::from_str_radix(hex_str, 16) {
        Ok(val) => format!("{:08b}", val),
        Err(_) => "00000000".to_string(),
    }
}

/// 解析时间字符串 "HH:MM:SS" → 总秒数
pub fn parse_time_string(s: &str) -> u64 {
    let parts: Vec<&str> = s.split(':').collect();
    match parts.len() {
        3 => {
            let hours = parts[0].parse::<u64>().unwrap_or(0);
            let minutes = parts[1].parse::<u64>().unwrap_or(0);
            let seconds = parts[2].parse::<u64>().unwrap_or(0);
            hours * 3600 + minutes * 60 + seconds
        }
        2 => {
            let minutes = parts[0].parse::<u64>().unwrap_or(0);
            let seconds = parts[1].parse::<u64>().unwrap_or(0);
            minutes * 60 + seconds
        }
        _ => 0,
    }
}

/// 解析日期时间字符串
pub fn parse_date_time_string(s: &str) -> Option<chrono::NaiveDateTime> {
    // 尝试多种格式
    let formats = [
        "%Y-%m-%d %H:%M:%S",
        "%Y/%m/%d %H:%M:%S",
        "%Y-%m-%dT%H:%M:%S",
        "%Y-%m-%d %H:%M",
        "%Y/%m/%d %H:%M",
        "%m/%d/%Y %H:%M:%S",
        "%m/%d/%Y %H:%M",
        "%d/%m/%Y %H:%M:%S",
    ];

    for fmt in &formats {
        if let Ok(dt) = chrono::NaiveDateTime::parse_from_str(s, fmt) {
            return Some(dt);
        }
    }
    None
}

/// 按列分割文本 (用于表格解析)
pub fn split_column_text(text: &str, separator: &str) -> Vec<String> {
    text.split(separator)
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect()
}

// ============================================================================
// 版本比较
// ============================================================================

/// 比较两个版本号字符串
///
/// 返回: 1 (v1 < v2), -1 (v1 > v2), 0 (相等)
pub fn compare_versions(v1: &str, v2: &str) -> i32 {
    let parts1: Vec<&str> = v1.split('.').collect();
    let parts2: Vec<&str> = v2.split('.').collect();

    for i in 0..parts1.len().max(parts2.len()) {
        let p1 = parts1.get(i).and_then(|s| s.parse::<i32>().ok()).unwrap_or(0);
        let p2 = parts2.get(i).and_then(|s| s.parse::<i32>().ok()).unwrap_or(0);

        if p1 < p2 {
            return 1;
        } else if p1 > p2 {
            return -1;
        }
    }

    0
}

// ============================================================================
// 递归列出目录文件
// ============================================================================

/// 递归列出目录中的所有文件
pub fn list_files_recursive(dir: &Path) -> Vec<PathBuf> {
    let mut result = Vec::new();

    if !dir.exists() {
        return result;
    }

    fn walk(dir: &Path, result: &mut Vec<PathBuf>) {
        if let Ok(entries) = fs::read_dir(dir) {
            for entry in entries.filter_map(|e| e.ok()) {
                let path = entry.path();
                if path.is_dir() {
                    walk(&path, result);
                } else if path.is_file() {
                    result.push(path);
                }
            }
        }
    }

    walk(dir, &mut result);
    result
}

// ============================================================================
// Xcode 工具链检测
// ============================================================================

/// 检测 macOS 上是否安装了 Xcode 或 Command Line Tools
pub fn has_xcode() -> bool {
    Path::new("/Library/Developer/CommandLineTools/usr/bin/").exists()
        || Path::new("/Applications/Xcode.app/Contents/Developer/Tools").exists()
        || Path::new("/Library/Developer/Xcode/").exists()
}

// ============================================================================
// 前缀匹配计数
// ============================================================================

/// 统计数组中以指定前缀开头的唯一元素数量
pub fn count_unique_prefix(items: &[String], prefix: &str) -> usize {
    let mut unique = Vec::new();
    for item in items {
        if item.starts_with(prefix) && !unique.contains(item) {
            unique.push(item.clone());
        }
    }
    unique.len()
}

/// 统计数组中以指定前缀开头的元素数量 (不去重)
pub fn count_with_prefix(items: &[String], prefix: &str) -> usize {
    items.iter().filter(|item| item.starts_with(prefix)).count()
}

// ============================================================================
// macOS plist 解析
// ============================================================================

/// 简易 plist XML 转 JSON
///
/// 解析 macOS plist XML 格式文件，返回 serde_json::Value
pub fn parse_plist_xml(plist_content: &str) -> Option<serde_json::Value> {
    // 简化版 plist 解析器
    // 实际使用中建议使用 plist crate
    let mut result = serde_json::Map::new();
    let mut current_key = String::new();
    let mut in_key = false;
    let mut in_string = false;
    let mut in_integer = false;
    let mut in_real = false;
    let mut in_true = false;
    let mut in_false = false;
    let mut buffer = String::new();

    for line in plist_content.lines() {
        let trimmed = line.trim();

        if trimmed.starts_with("<key>") {
            in_key = true;
            buffer.clear();
            let content = trimmed
                .trim_start_matches("<key>")
                .trim_end_matches("</key>");
            buffer.push_str(content);
        } else if trimmed.starts_with("<string>") {
            in_string = true;
            buffer.clear();
            let content = trimmed
                .trim_start_matches("<string>")
                .trim_end_matches("</string>");
            buffer.push_str(content);
        } else if trimmed.starts_with("<integer>") {
            in_integer = true;
            buffer.clear();
            let content = trimmed
                .trim_start_matches("<integer>")
                .trim_end_matches("</integer>");
            buffer.push_str(content);
        } else if trimmed.starts_with("<real>") {
            in_real = true;
            buffer.clear();
            let content = trimmed
                .trim_start_matches("<real>")
                .trim_end_matches("</real>");
            buffer.push_str(content);
        } else if trimmed == "<true/>" {
            if !current_key.is_empty() {
                result.insert(current_key.clone(), serde_json::Value::Bool(true));
                current_key.clear();
            }
        } else if trimmed == "<false/>" {
            if !current_key.is_empty() {
                result.insert(current_key.clone(), serde_json::Value::Bool(false));
                current_key.clear();
            }
        }

        // 处理结束标签
        if trimmed.contains("</key>") && in_key {
            current_key = buffer.clone();
            in_key = false;
            buffer.clear();
        } else if trimmed.contains("</string>") && in_string {
            if !current_key.is_empty() {
                result.insert(
                    current_key.clone(),
                    serde_json::Value::String(buffer.clone()),
                );
                current_key.clear();
            }
            in_string = false;
            buffer.clear();
        } else if trimmed.contains("</integer>") && in_integer {
            if !current_key.is_empty() {
                if let Ok(val) = buffer.parse::<i64>() {
                    result.insert(current_key.clone(), serde_json::Value::Number(val.into()));
                }
                current_key.clear();
            }
            in_integer = false;
            buffer.clear();
        } else if trimmed.contains("</real>") && in_real {
            if !current_key.is_empty() {
                if let Ok(val) = buffer.parse::<f64>() {
                    if let Some(num) = serde_json::Number::from_f64(val) {
                        result.insert(current_key.clone(), serde_json::Value::Number(num));
                    }
                }
                current_key.clear();
            }
            in_real = false;
            buffer.clear();
        }
    }

    if result.is_empty() {
        None
    } else {
        Some(serde_json::Value::Object(result))
    }
}

// ============================================================================
// Windows CMD UTF-8 执行
// ============================================================================

/// 在 Windows CMD 中执行命令，自动切换 UTF-8 编码
pub fn exec_win_cmd_utf8(cmd: &str) -> Result<String, String> {
    if !is_windows() {
        return Err("仅支持 Windows 系统".to_string());
    }

    let codepage = get_codepage();
    let full_cmd = format!(
        "chcp 65001 > nul && cmd /C {} && chcp {} > nul",
        cmd, codepage
    );

    match Command::new("cmd").args(["/C", &full_cmd]).output() {
        Ok(out) => {
            if out.status.success() {
                Ok(String::from_utf8_lossy(&out.stdout).to_string())
            } else {
                Err(String::from_utf8_lossy(&out.stderr).to_string())
            }
        }
        Err(e) => Err(format!("执行失败: {}", e)),
    }
}

// ============================================================================
// Mac 型号映射表
// ============================================================================

/// Mac 电脑型号信息
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MacModelInfo {
    pub key: String,
    pub name: String,
    pub size: String,
    pub processor: String,
    pub year: String,
    pub additional: String,
}

/// 获取 Mac 型号映射表
pub fn get_mac_model_map() -> Vec<MacModelInfo> {
    vec![
        MacModelInfo { key: "Mac15,12".into(), name: "MacBook Air".into(), size: "13-inch".into(), processor: "M3".into(), year: "2024".into(), additional: String::new() },
        MacModelInfo { key: "Mac14,15".into(), name: "MacBook Air".into(), size: "15-inch".into(), processor: "M2".into(), year: "2024".into(), additional: String::new() },
        MacModelInfo { key: "Mac14,2".into(), name: "MacBook Air".into(), size: "13-inch".into(), processor: "M2".into(), year: "2022".into(), additional: String::new() },
        MacModelInfo { key: "MacBookAir10,1".into(), name: "MacBook Air".into(), size: "13-inch".into(), processor: "M1".into(), year: "2020".into(), additional: String::new() },
        MacModelInfo { key: "MacBookAir9,1".into(), name: "MacBook Air".into(), size: "13-inch".into(), processor: String::new(), year: "2020".into(), additional: String::new() },
        MacModelInfo { key: "MacBookAir8,2".into(), name: "MacBook Air".into(), size: "13-inch".into(), processor: String::new(), year: "2019".into(), additional: String::new() },
        MacModelInfo { key: "MacBookAir8,1".into(), name: "MacBook Air".into(), size: "13-inch".into(), processor: String::new(), year: "2018".into(), additional: String::new() },
        MacModelInfo { key: "MacBookAir7,2".into(), name: "MacBook Air".into(), size: "13-inch".into(), processor: String::new(), year: "2017".into(), additional: String::new() },
        MacModelInfo { key: "MacBookAir7,1".into(), name: "MacBook Air".into(), size: "11-inch".into(), processor: String::new(), year: "Early 2015".into(), additional: String::new() },
        MacModelInfo { key: "MacBookAir6,2".into(), name: "MacBook Air".into(), size: "13-inch".into(), processor: String::new(), year: "Early 2014".into(), additional: String::new() },
        MacModelInfo { key: "MacBookAir6,1".into(), name: "MacBook Air".into(), size: "11-inch".into(), processor: String::new(), year: "Early 2014".into(), additional: String::new() },
        MacModelInfo { key: "MacBookAir5,2".into(), name: "MacBook Air".into(), size: "13-inch".into(), processor: String::new(), year: "Mid 2012".into(), additional: String::new() },
        MacModelInfo { key: "MacBookAir5,1".into(), name: "MacBook Air".into(), size: "11-inch".into(), processor: String::new(), year: "Mid 2012".into(), additional: String::new() },
        MacModelInfo { key: "MacBookAir4,2".into(), name: "MacBook Air".into(), size: "13-inch".into(), processor: String::new(), year: "Mid 2011".into(), additional: String::new() },
        MacModelInfo { key: "MacBookAir4,1".into(), name: "MacBook Air".into(), size: "11-inch".into(), processor: String::new(), year: "Mid 2011".into(), additional: String::new() },
        MacModelInfo { key: "MacBookAir3,2".into(), name: "MacBook Air".into(), size: "13-inch".into(), processor: String::new(), year: "Late 2010".into(), additional: String::new() },
        MacModelInfo { key: "MacBookAir3,1".into(), name: "MacBook Air".into(), size: "11-inch".into(), processor: String::new(), year: "Late 2010".into(), additional: String::new() },
        MacModelInfo { key: "MacBookAir2,1".into(), name: "MacBook Air".into(), size: "13-inch".into(), processor: String::new(), year: "Mid 2009".into(), additional: String::new() },
        // MacBook Pro
        MacModelInfo { key: "Mac16,1".into(), name: "MacBook Pro".into(), size: "14-inch".into(), processor: "M4".into(), year: "2024".into(), additional: String::new() },
        MacModelInfo { key: "Mac16,6".into(), name: "MacBook Pro".into(), size: "14-inch".into(), processor: "M4 Pro".into(), year: "2024".into(), additional: String::new() },
        MacModelInfo { key: "Mac16,8".into(), name: "MacBook Pro".into(), size: "14-inch".into(), processor: "M4 Max".into(), year: "2024".into(), additional: String::new() },
        MacModelInfo { key: "Mac16,5".into(), name: "MacBook Pro".into(), size: "16-inch".into(), processor: "M4 Pro".into(), year: "2024".into(), additional: String::new() },
        MacModelInfo { key: "Mac15,3".into(), name: "MacBook Pro".into(), size: "14-inch".into(), processor: "M3".into(), year: "Nov 2023".into(), additional: String::new() },
        MacModelInfo { key: "Mac15,6".into(), name: "MacBook Pro".into(), size: "14-inch".into(), processor: "M3 Pro".into(), year: "Nov 2023".into(), additional: String::new() },
        MacModelInfo { key: "Mac15,8".into(), name: "MacBook Pro".into(), size: "14-inch".into(), processor: "M3 Pro".into(), year: "Nov 2023".into(), additional: String::new() },
        MacModelInfo { key: "Mac15,10".into(), name: "MacBook Pro".into(), size: "14-inch".into(), processor: "M3 Max".into(), year: "Nov 2023".into(), additional: String::new() },
        MacModelInfo { key: "Mac15,7".into(), name: "MacBook Pro".into(), size: "16-inch".into(), processor: "M3 Pro".into(), year: "Nov 2023".into(), additional: String::new() },
        MacModelInfo { key: "Mac14,5".into(), name: "MacBook Pro".into(), size: "14-inch".into(), processor: "M2 Pro".into(), year: "2023".into(), additional: String::new() },
        MacModelInfo { key: "Mac14,9".into(), name: "MacBook Pro".into(), size: "14-inch".into(), processor: "M2 Max".into(), year: "2023".into(), additional: String::new() },
        MacModelInfo { key: "Mac14,6".into(), name: "MacBook Pro".into(), size: "16-inch".into(), processor: "M2 Pro".into(), year: "2023".into(), additional: String::new() },
        MacModelInfo { key: "Mac14,10".into(), name: "MacBook Pro".into(), size: "16-inch".into(), processor: "M2 Max".into(), year: "2023".into(), additional: String::new() },
        // iMac
        MacModelInfo { key: "Mac15,4".into(), name: "iMac".into(), size: "24-inch".into(), processor: "M3".into(), year: "2024".into(), additional: String::new() },
        MacModelInfo { key: "Mac15,5".into(), name: "iMac".into(), size: "24-inch".into(), processor: "M3".into(), year: "2024".into(), additional: String::new() },
        MacModelInfo { key: "Mac14,3".into(), name: "Mac mini".into(), size: String::new(), processor: "M2".into(), year: "2023".into(), additional: String::new() },
        MacModelInfo { key: "Mac14,12".into(), name: "Mac mini".into(), size: String::new(), processor: "M2 Pro".into(), year: "2023".into(), additional: String::new() },
        // Mac Pro / Mac Studio
        MacModelInfo { key: "Mac14,14".into(), name: "Mac Studio".into(), size: String::new(), processor: "M2 Max".into(), year: "2023".into(), additional: String::new() },
        MacModelInfo { key: "Mac14,13".into(), name: "Mac Studio".into(), size: String::new(), processor: "M2 Ultra".into(), year: "2023".into(), additional: String::new() },
        MacModelInfo { key: "Mac14,8".into(), name: "Mac Pro".into(), size: String::new(), processor: "M2 Ultra".into(), year: "2023".into(), additional: String::new() },
    ]
}

/// 根据 Mac 型号标识符查找 Mac 信息
pub fn find_mac_model(identifier: &str) -> Option<MacModelInfo> {
    get_mac_model_map()
        .into_iter()
        .find(|m| m.key == identifier)
}

// ============================================================================
// 通用 spawn 命令执行
// ============================================================================

/// 执行命令并返回输出 (类似原版的 spawnPromise)
pub fn spawn_promise(program: &str, args: &[&str]) -> Result<String, String> {
    match Command::new(program).args(args).output() {
        Ok(out) => {
            if out.status.success() {
                Ok(String::from_utf8_lossy(&out.stdout).to_string())
            } else {
                Err(String::from_utf8_lossy(&out.stderr).to_string())
            }
        }
        Err(e) => Err(format!("执行失败: {}", e)),
    }
}

/// 获取内核版本 (Unix)
pub fn get_kernel_version() -> String {
    if cfg!(target_os = "macos") || cfg!(target_os = "linux") {
        match Command::new("uname").args(["-v"]).output() {
            Ok(out) => String::from_utf8_lossy(&out.stdout).to_string(),
            Err(_) => String::new(),
        }
    } else {
        String::new()
    }
}

/// 检查字符串是否为有效数字
pub fn is_numeric_string(s: &str) -> bool {
    !s.is_empty() && s.parse::<f64>().is_ok()
}
