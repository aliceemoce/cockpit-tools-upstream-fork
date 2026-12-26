// ============================================================================
// nirvana_utils.rs — 移植自 renderer_modules/utils.js (2622行)
// ============================================================================
//
// 渲染进程工具模块的 Rust 移植版
// 包含: 平台检测、工具函数、PowerShell 管理、系统信息基础设施
//
// 原始文件: index-DbbIBbpG_beautified.js (renderer_restored.js 拆分)
// ============================================================================

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;

// ---------------------------------------------------------------------------
// 平台检测常量
// ---------------------------------------------------------------------------

/// 当前操作系统平台
pub fn platform() -> &'static str {
    if cfg!(target_os = "linux") {
        "linux"
    } else if cfg!(target_os = "macos") {
        "darwin"
    } else if cfg!(target_os = "windows") {
        "win32"
    } else if cfg!(target_os = "freebsd") {
        "freebsd"
    } else if cfg!(target_os = "openbsd") {
        "openbsd"
    } else if cfg!(target_os = "netbsd") {
        "netbsd"
    } else {
        "unknown"
    }
}

pub fn is_linux() -> bool {
    cfg!(target_os = "linux")
}

pub fn is_mac() -> bool {
    cfg!(target_os = "macos")
}

pub fn is_windows() -> bool {
    cfg!(target_os = "windows")
}

pub fn is_freebsd() -> bool {
    cfg!(target_os = "freebsd")
}

pub fn is_openbsd() -> bool {
    cfg!(target_os = "openbsd")
}

pub fn is_netbsd() -> bool {
    cfg!(target_os = "netbsd")
}

// ---------------------------------------------------------------------------
// 缓存变量 (对应原版 Kn, Ae, Ue, De)
// ---------------------------------------------------------------------------

static CPU_COUNT_CACHE: Mutex<Option<usize>> = Mutex::new(None);
static CODEPAGE_CACHE: Mutex<Option<String>> = Mutex::new(None);
static SMARTCTL_PATH_CACHE: Mutex<Option<Option<String>>> = Mutex::new(None);

// ---------------------------------------------------------------------------
// 工具函数 — 字符串解析与数据处理
// ---------------------------------------------------------------------------

/// 安全整数解析 (pr → parseIntSafe)
/// 尝试将字符串解析为十进制整数, 失败返回 0
pub fn parse_int_safe(s: &str) -> i64 {
    s.trim().parse::<i64>().unwrap_or(0)
}

/// 数字/字母分离提取 (fr → extractNumbersAndLetters)
/// 将输入字符串拆分为纯数字部分和纯字母部分
/// 返回 (字母部分, 数字部分)
pub fn extract_numbers_and_letters(input: &str) -> (String, String) {
    let mut found_digit = false;
    let mut digits = String::new();
    let mut letters = String::new();

    for ch in input.chars() {
        if ch.is_ascii_digit() || found_digit {
            found_digit = true;
            digits.push(ch);
        } else {
            letters.push(ch);
        }
    }
    (letters, digits)
}

/// 对象数组去重 (mr → uniqueObjects)
/// 基于序列化字符串进行去重
pub fn unique_objects<T: serde::Serialize>(items: &[T]) -> Vec<&T> {
    let mut seen = std::collections::HashSet::new();
    let mut result = Vec::new();

    for item in items {
        if let Ok(serialized) = serde_json::to_string(item) {
            if seen.insert(serialized) {
                result.push(item);
            }
        }
    }
    result
}

/// 多字段排序 (gr → sortByFields)
/// 按指定的多个字段名对 serde_json::Value 数组进行字典序排序
pub fn sort_by_fields(items: &mut [serde_json::Value], fields: &[&str]) {
    items.sort_by(|a, b| {
        let mut a_key = String::new();
        let mut b_key = String::new();
        for field in fields {
            if let Some(va) = a.get(field).and_then(|v| v.as_str()) {
                a_key.push_str(va);
            }
            if let Some(vb) = b.get(field).and_then(|v| v.as_str()) {
                b_key.push_str(vb);
            }
        }
        a_key.cmp(&b_key)
    });
}

/// 获取 CPU 核心数 (hr → getCpuCount)
/// 缓存结果, 避免重复调用
pub fn get_cpu_count() -> usize {
    let mut cache = CPU_COUNT_CACHE.lock().unwrap();
    if let Some(count) = *cache {
        return count;
    }
    let count = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(1);
    *cache = Some(count);
    count
}

/// 在文本行中查找键值对 (Ke → findValueInLines)
/// 在字符串切片中查找以指定前缀开头的行, 提取分隔符后的值
/// 广泛用于解析 WMI 输出、系统命令结果等
pub fn find_value_in_lines(
    lines: &[&str],
    key: &str,
    separator: Option<&str>,
    trim_first: bool,
    exact_match: bool,
) -> String {
    let sep = separator.unwrap_or(":");
    let key_lower = key.to_lowercase();

    for line in lines {
        let mut processed = line.replace('\t', "");
        if trim_first {
            processed = processed.trim().to_string();
        }
        let processed_lower = processed.to_lowercase();

        if processed_lower.starts_with(&key_lower) {
            let matches = if exact_match {
                processed_lower.contains(&format!("{}{}", key_lower, sep))
                    || processed_lower.contains(&format!("{} ", key_lower))
            } else {
                true
            };

            if matches {
                let parts: Vec<&str> = if trim_first {
                    processed.trim().splitn(2, sep).collect()
                } else {
                    processed.splitn(2, sep).collect()
                };
                if parts.len() >= 2 {
                    return parts[1].trim().to_string();
                }
            }
        }
    }
    String::new()
}

/// 十六进制转义解码 (xr → hexDecode)
/// 将 \xHH 格式的十六进制转义序列转换为对应字符
pub fn hex_decode(input: &str, radix: Option<u32>) -> String {
    let r = radix.unwrap_or(16);
    let re = regex::Regex::new(r"\\x([0-9A-Fa-f]{2})").unwrap();
    re.replace_all(input, |caps: &regex::Captures| {
        let hex_str = &caps[1];
        let code = u32::from_str_radix(hex_str, r).unwrap_or(0);
        char::from_u32(code).unwrap_or('\0').to_string()
    })
    .to_string()
}

/// 字母提取 (yr → extractLetters)
/// 从混合字符串中提取所有字母字符, 跳过数字
pub fn extract_letters(input: &str) -> String {
    let mut result = String::new();
    let mut digit_state = 0i32;

    for ch in input.chars() {
        if ch.is_ascii_digit() {
            if digit_state == 0 {
                digit_state = 1;
            }
        } else {
            if digit_state <= 1 {
                digit_state = 2;
                result.push(ch);
            }
        }
    }
    result
}

/// 时间字符串解析 (Sr → parseTimeString)
/// 将各种格式的时间字符串解析为 HH:MM 24小时格式
pub fn parse_time_string(input: &str, pm_designator: Option<&str>) -> Option<String> {
    let pm_des = pm_designator.unwrap_or("");
    let upper = input.to_uppercase();
    let letters = extract_letters(&upper);
    let parts: Vec<&str> = upper.split(|c: char| !c.is_alphanumeric()).filter(|s| !s.is_empty()).collect();

    if parts.len() >= 2 {
        let combined = if parts.len() >= 3 {
            format!("{}{}", parts[1], parts[2])
        } else {
            parts[1].to_string()
        };

        let is_pm = combined.contains("PM")
            || combined.contains("P.M.")
            || combined.contains("P. M.")
            || combined.contains('N')
            || combined.contains("CH")
            || combined.contains("ÖS")
            || (!pm_des.is_empty() && combined.contains(pm_des));

        let hour = parse_int_safe(parts[0]);
        let minute = parse_int_safe(&combined);
        let hour = if is_pm && hour < 12 { hour + 12 } else { hour };

        Some(format!("{:02}:{:02}", hour, minute))
    } else {
        None
    }
}

/// 日期时间字符串解析 (Cr → parseDateTimeString)
/// 解析日期时间字符串为 { date: "YYYY-MM-DD", time: "HH:MM" }
pub fn parse_date_time_string(input: &str, options: Option<&HashMap<String, String>>) -> HashMap<String, String> {
    let mut result = HashMap::new();
    result.insert("date".to_string(), String::new());
    result.insert("time".to_string(), String::new());

    let opts = options.cloned().unwrap_or_default();
    let date_format = opts.get("dateFormat").map(|s| s.to_lowercase()).unwrap_or_default();
    let pm_des = opts.get("pmDesignator").map(|s| s.as_str()).unwrap_or("");

    let parts: Vec<&str> = input.split_whitespace().collect();
    if parts.is_empty() {
        return result;
    }

    let date_part = parts[0];

    if date_part.contains('/') {
        let segments: Vec<&str> = date_part.split('/').collect();
        if segments.len() == 3 {
            if segments[0].len() == 4 {
                result.insert("date".to_string(), format!("{}-{:02}-{:02}", segments[0], parse_int_safe(segments[1]), parse_int_safe(segments[2])));
            } else if segments[2].len() == 2 {
                result.insert("date".to_string(), format!("20{}-{:02}-{:02}", segments[2], parse_int_safe(segments[1]), parse_int_safe(segments[0])));
            } else {
                result.insert("date".to_string(), format!("{}-{:02}-{:02}", segments[2], parse_int_safe(segments[0]), parse_int_safe(segments[1])));
            }
        }
    } else if date_part.contains('.') {
        let segments: Vec<&str> = date_part.split('.').collect();
        if segments.len() == 3 {
            result.insert("date".to_string(), format!("{}-{:02}-{:02}", segments[2], parse_int_safe(segments[1]), parse_int_safe(segments[0])));
        }
    } else if date_part.contains('-') {
        let segments: Vec<&str> = date_part.split('-').collect();
        if segments.len() == 3 {
            result.insert("date".to_string(), format!("{}-{:02}-{:02}", segments[0], parse_int_safe(segments[1]), parse_int_safe(segments[2])));
        }
    }

    if parts.len() > 1 {
        let time_part = parts[1..].join(" ");
        if let Some(time_str) = parse_time_string(&time_part, Some(pm_des)) {
            result.insert("time".to_string(), time_str);
        }
    }

    result
}

/// 列式文本分割 (Lr → splitColumnText)
/// 将多列文本按空白字符分割为列对象数组
pub struct ColumnSegment {
    pub from: usize,
    pub to: usize,
    pub cap: String,
}

pub fn split_column_text(text: &str, expected_cols: usize) -> Vec<ColumnSegment> {
    let chars: Vec<char> = text.chars().collect();
    let len = chars.len();
    let mut segments = Vec::new();
    let mut col = 1;
    let mut in_space = false;
    let mut start = 0;

    for (i, &ch) in chars.iter().enumerate() {
        if col <= expected_cols {
            if ch.is_whitespace() && !in_space {
                let end = i - 1;
                segments.push(ColumnSegment {
                    from: start,
                    to: end + 1,
                    cap: text[start..end + 1].to_string(),
                });
                start = end + 2;
                col += 1;
            }
            in_space = ch == ' ';
        } else {
            if !ch.is_whitespace() && in_space {
                let end = i - 1;
                if start < end {
                    segments.push(ColumnSegment {
                        from: start,
                        to: end,
                        cap: text[start..end].to_string(),
                    });
                }
                start = end + 1;
                col += 1;
            }
            in_space = ch == ' ';
        }
    }

    // 最后一列到文本末尾
    let end_pos = len.min(5000);
    segments.push(ColumnSegment {
        from: start,
        to: end_pos,
        cap: text[start..end_pos.min(len)].to_string(),
    });

    // 合并空白列
    let mut i = 0;
    while i < segments.len() {
        if segments[i].cap.trim().is_empty() && i + 1 < segments.len() {
            let next_to = segments[i + 1].to;
            let next_cap = segments[i + 1].cap.clone();
            segments[i].to = next_to;
            segments[i].cap = format!("{}{}", segments[i].cap, next_cap);
            segments.remove(i + 1);
        } else {
            i += 1;
        }
    }

    segments
}

/// 数组查找索引 (wr → findIndexByField)
pub fn find_index_by_field(items: &[serde_json::Value], field: &str, value: &str) -> i64 {
    for (i, item) in items.iter().enumerate() {
        if let Some(v) = item.get(field).and_then(|v| v.as_str()) {
            if v == value {
                return i as i64;
            }
        }
    }
    -1
}

// ---------------------------------------------------------------------------
// PowerShell 管理 (对应原版 Or, Pr, vr, qn)
// ---------------------------------------------------------------------------

/// PowerShell 启动标记和结束标记
const PS_START_MARKER: &str = "--###START###--";
const PS_END_MARKER: &str = "--###ENDCMD###--";
const PS_ID_MARKER: &str = "--##ID##--";
const PS_ERROR_MARKER: &str = "--ERROR--";
const PS_OUTPUT_ENCODING: &str = "$OutputEncoding = [System.Console]::OutputEncoding = [System.Console]::InputEncoding = [System.Text.Encoding]::UTF8 ; ";

/// 初始化 PowerShell 路径 (Ir → initPowerShellPath)
/// Windows 下检测完整 PowerShell 路径
pub fn init_powershell_path() -> String {
    if is_windows() {
        let windir = std::env::var("WINDIR").unwrap_or_else(|_| "C:\\Windows".to_string());
        let full_path = format!(
            "{}\\system32\\WindowsPowerShell\\v1.0\\powershell.exe",
            windir
        );
        if Path::new(&full_path).exists() {
            return full_path;
        }
    }
    "powershell.exe".to_string()
}

/// VirtualBox VBoxManage 路径 (_r → getVboxManagePath)
pub fn get_vbox_manage_path() -> String {
    if is_windows() {
        let install_path = std::env::var("VBOX_INSTALL_PATH")
            .or_else(|_| std::env::var("VBOX_MSI_INSTALL_PATH"))
            .unwrap_or_default();
        if !install_path.is_empty() {
            return format!("\"{}\\VBoxManage.exe\"", install_path);
        }
    }
    "vboxmanage".to_string()
}

// ---------------------------------------------------------------------------
// 系统检测函数
// ---------------------------------------------------------------------------

/// 系统编码检测 (Ar → getCodepage)
pub fn get_codepage() -> String {
    let mut cache = CODEPAGE_CACHE.lock().unwrap();
    if let Some(ref cp) = *cache {
        return cp.clone();
    }

    let cp = if is_windows() {
        match Command::new("chcp").output() {
            Ok(output) => {
                let stdout = String::from_utf8_lossy(&output.stdout);
                let first_line = stdout.lines().next().unwrap_or("");
                let parts: Vec<&str> = first_line.split(':').collect();
                if parts.len() > 1 {
                    parts[1].replace('.', "").trim().to_string()
                } else {
                    "437".to_string()
                }
            }
            Err(_) => "437".to_string(),
        }
    } else if is_linux() || is_mac() || is_freebsd() || is_openbsd() || is_netbsd() {
        match Command::new("sh").arg("-c").arg("echo $LANG").output() {
            Ok(output) => {
                let stdout = String::from_utf8_lossy(&output.stdout);
                let first_line = stdout.lines().next().unwrap_or("");
                let parts: Vec<&str> = first_line.split('.').collect();
                if parts.len() > 1 {
                    let result = parts[1].trim().to_string();
                    if result.is_empty() {
                        "UTF-8".to_string()
                    } else {
                        result
                    }
                } else {
                    "UTF-8".to_string()
                }
            }
            Err(_) => "UTF-8".to_string(),
        }
    } else {
        String::new()
    };

    *cache = Some(cp.clone());
    cp
}

/// smartctl 路径检测 (Er → getSmartctlPath)
pub fn get_smartctl_path() -> Option<String> {
    let mut cache = SMARTCTL_PATH_CACHE.lock().unwrap();
    if let Some(ref cached) = *cache {
        return cached.clone();
    }

    let result = if is_windows() {
        match Command::new("cmd").args(&["/C", "WHERE smartctl 2>nul"]).output() {
            Ok(output) => {
                let stdout = String::from_utf8_lossy(&output.stdout);
                let lines: Vec<&str> = stdout.lines().collect();
                if !lines.is_empty() && lines[0].contains(":\\") {
                    Some(lines[0].trim().to_string())
                } else {
                    None
                }
            }
            Err(_) => None,
        }
    } else if is_linux() || is_mac() || is_freebsd() || is_openbsd() || is_netbsd() {
        match Command::new("sh").arg("-c").arg("which smartctl 2>/dev/null").output() {
            Ok(output) => {
                let stdout = String::from_utf8_lossy(&output.stdout);
                if !stdout.trim().is_empty() {
                    Some(stdout.trim().to_string())
                } else {
                    None
                }
            }
            Err(_) => None,
        }
    } else {
        None
    };

    *cache = Some(result.clone());
    result
}

/// 树莓派检测 (Tr → isRaspberryPi)
pub fn is_raspberry_pi(cpuinfo_lines: Option<&[String]>) -> bool {
    let lines_owned: Vec<String>;
    let lines: Vec<&str> = if let Some(l) = cpuinfo_lines {
        l.iter().map(|s| s.as_str()).collect()
    } else {
        match std::fs::read_to_string("/proc/cpuinfo") {
            Ok(content) => {
                lines_owned = content.lines().map(|s| s.to_string()).collect();
                lines_owned.iter().map(|s| s.as_str()).collect()
            }
            Err(_) => return false,
        }
    };

    let hardware = find_value_in_lines(&lines, "hardware", None, false, false);
    let model = find_value_in_lines(&lines, "model", None, false, false);

    let pi_chips = [
        "BCM2708", "BCM2709", "BCM2710", "BCM2711", "BCM2712",
        "BCM2835", "BCM2836", "BCM2837", "BCM2837B0",
    ];

    (pi_chips.iter().any(|&c| hardware == c))
        || model.contains("Raspberry Pi")
}

/// Raspbian 系统检测 (Dr → isRaspbian)
pub fn is_raspbian() -> bool {
    let content = match std::fs::read_to_string("/etc/os-release") {
        Ok(c) => c,
        Err(_) => return false,
    };
    let lines: Vec<&str> = content.lines().collect();
    let id = find_value_in_lines(&lines, "id", Some("="), false, false);
    id.contains("raspbian")
}

/// Xcode 工具链检测 (br → hasXcode)
pub fn has_xcode() -> bool {
    Path::new("/Library/Developer/CommandLineTools/usr/bin/").exists()
        || Path::new("/Applications/Xcode.app/Contents/Developer/Tools").exists()
        || Path::new("/Library/Developer/Xcode/").exists()
}

// ---------------------------------------------------------------------------
// 字符串处理函数
// ---------------------------------------------------------------------------

/// 字符串清理/截断 (Fr → sanitizeString)
/// 清理字符串中的特殊字符, 限制最大长度 2000
pub fn sanitize_string(input: &str, keep_special: bool) -> String {
    let input = if input.is_empty() { "" } else { input };
    let max_len = input.len().min(2000);
    let mut result = String::new();

    let forbidden: &[char] = &[
        '>', '<', '*', '?', '[', ']', '|', '˚', '$', ';', '&', '#', '\\',
        '\t', '\n', '\r', '\'', '`', '"',
    ];

    for ch in input.chars().take(max_len) {
        if ch.len_utf8() > 1 && !keep_special {
            continue;
        }
        if forbidden.contains(&ch) {
            continue;
        }
        if keep_special && (ch == '(' || ch == ')' || ch == '@' || ch == ' ' || ch == '{' || ch == ';' || ch == '}') {
            continue;
        }
        result.push(ch);
    }
    result
}

/// 十六进制转二进制字符串 (Wr → hexToBinary)
pub fn hex_to_binary(hex: &str) -> String {
    match u32::from_str_radix(hex, 16) {
        Ok(val) => format!("{:08b}", val),
        Err(_) => "00000000".to_string(),
    }
}

/// 递归列出目录文件 (Rr → listFilesRecursive)
pub fn list_files_recursive(dir: &Path) -> Vec<PathBuf> {
    let mut result = Vec::new();
    if !dir.exists() {
        return result;
    }

    fn walk(dir: &Path, result: &mut Vec<PathBuf>) {
        if let Ok(entries) = std::fs::read_dir(dir) {
            for entry in entries.flatten() {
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

/// 版本号比较 (qr → semverCompare)
/// 返回: 1 = a < b (a 更旧), -1 = a > b (a 更新), 0 = 相等
pub fn semver_compare(a: &str, b: &str) -> i32 {
    let a_parts: Vec<&str> = a.split('.').collect();
    let b_parts: Vec<&str> = b.split('.').collect();

    if a_parts[0] < b_parts[0] {
        return 1;
    }
    if a_parts[0] > b_parts[0] {
        return -1;
    }

    // 第一段相等, 比较第二段
    if a_parts.len() >= 2 && b_parts.len() >= 2 {
        if a_parts[1] < b_parts[1] {
            return 1;
        }
        if a_parts[1] > b_parts[1] {
            return -1;
        }

        // 第二段相等, 比较第三段
        if a_parts.len() >= 3 && b_parts.len() >= 3 {
            if a_parts[2] < b_parts[2] {
                return 1;
            }
            if a_parts[2] > b_parts[2] {
                return -1;
            }
        } else if b_parts.len() >= 3 {
            return 1;
        }
    }
    0
}

/// 前缀匹配计数 (kr → countWithPrefix)
pub fn count_with_prefix(items: &[String], prefix: &str) -> usize {
    items.iter().filter(|s| s.starts_with(prefix)).count()
}

/// 前缀匹配计数-去重 (Nr → countUniquePrefix)
pub fn count_unique_prefix(items: &[String], prefix: &str) -> usize {
    let mut seen = Vec::new();
    for s in items {
        if s.starts_with(prefix) && !seen.contains(s) {
            seen.push(s.clone());
        }
    }
    seen.len()
}

/// 清理 "To Be Filled By O.E.M." 字符串 (Qr)
pub fn clean_oem_field(input: &str) -> String {
    input.replace("To Be Filled By O.E.M.", "")
}

// ---------------------------------------------------------------------------
// Apple 型号查询 (Yr → getAppleModel)
// ---------------------------------------------------------------------------

/// Apple 硬件型号信息
pub struct AppleModelInfo {
    pub key: String,
    pub model: String,
    pub version: String,
}

/// 查询 Apple 硬件型号 (Yr → getAppleModel)
/// 根据 Machine Model 标识符返回型号名称和详细信息
pub fn get_apple_model(model_key: &str) -> AppleModelInfo {
    // 大型型号映射表 — 移植自原版 utils.js 行 1252-2433
    // 这里包含主要型号; 完整版约 200+ 条目
    let models: &[(&str, &str, &str, &str, &str, &str)] = &[
        // (key, name, size, processor, year, additional)
        ("Mac15,12", "MacBook Air", "13-inch", "M3", "2024", ""),
        ("Mac14,15", "MacBook Air", "15-inch", "M2", "2024", ""),
        ("Mac14,2", "MacBook Air", "13-inch", "M2", "2022", ""),
        ("MacBookAir10,1", "MacBook Air", "13-inch", "M1", "2020", ""),
        ("Mac16,1", "MacBook Pro", "14-inch", "M4", "2024", ""),
        ("Mac16,6", "MacBook Pro", "14-inch", "M4 Pro", "2024", ""),
        ("Mac16,8", "MacBook Pro", "14-inch", "M4 Max", "2024", ""),
        ("Mac15,3", "MacBook Pro", "14-inch", "M3", "Nov 2023", ""),
        ("Mac15,6", "MacBook Pro", "14-inch", "M3 Pro", "Nov 2023", ""),
        ("Mac15,8", "MacBook Pro", "14-inch", "M3 Pro", "Nov 2023", ""),
        ("Mac15,10", "MacBook Pro", "14-inch", "M3 Max", "Nov 2023", ""),
        ("Mac15,7", "MacBook Pro", "16-inch", "M3 Pro", "Nov 2023", ""),
        ("Mac14,5", "MacBook Pro", "14-inch", "M2 Max", "2023", ""),
        ("Mac14,9", "MacBook Pro", "14-inch", "M2 Max", "2023", ""),
        ("Mac14,6", "MacBook Pro", "16-inch", "M2 Max", "2023", ""),
        ("Mac14,10", "MacBook Pro", "16-inch", "M2 Max", "2023", ""),
        ("Mac14,7", "MacBook Pro", "13-inch", "M2", "2022", ""),
        ("MacBookPro18,3", "MacBook Pro", "14-inch", "M1 Pro", "2021", ""),
        ("MacBookPro18,4", "MacBook Pro", "14-inch", "M1 Max", "2021", ""),
        ("MacBookPro18,1", "MacBook Pro", "16-inch", "M1 Pro", "2021", ""),
        ("MacBookPro18,2", "MacBook Pro", "16-inch", "M1 Max", "2021", ""),
        ("MacBookPro17,1", "MacBook Pro", "13-inch", "M1", "2020", ""),
        ("Mac14,3", "Mac mini", "M2", "", "2023", ""),
        ("Mac14,12", "Mac mini", "M2 Pro", "", "2023", ""),
        ("Macmini9,1", "Mac mini", "M1", "", "2020", ""),
        ("Mac16,11", "Mac mini", "M4 Pro", "", "2024", ""),
        ("Mac16,10", "Mac mini", "M4", "", "2024", ""),
        ("Mac13,1", "Mac Studio", "M1 Max", "", "2022", ""),
        ("Mac13,2", "Mac Studio", "M1 Ultra", "", "2022", ""),
        ("Mac14,13", "Mac Studio", "M2 Max", "", "2023", ""),
        ("Mac14,14", "Mac Studio", "M2 Ultra", "", "2023", ""),
        ("Mac15,14", "Mac Studio", "M3 Ultra", "", "2025", ""),
        ("Mac16,9", "Mac Studio", "M4 Max", "", "2025", ""),
        ("iMac21,1", "iMac", "24-inch", "M1", "2021", ""),
        ("iMac21,2", "iMac", "24-inch", "M1", "2021", ""),
        ("Mac16,3", "iMac", "24-inch", "M4", "2024", "Four ports"),
        ("Mac16,2", "iMac", "24-inch", "M4", "2024", "Two ports"),
        ("Mac15,5", "iMac", "24-inch", "M3", "2023", "Four ports"),
        ("Mac15,4", "iMac", "24-inch", "M3", "2023", "Two ports"),
        ("Mac14,8", "Mac Pro", "", "", "2023", ""),
        ("MacPro7,1", "Mac Pro", "", "", "2019", ""),
        ("MacPro6,1", "Mac Pro", "", "", "Late 2013", ""),
    ];

    for &(key, name, size, processor, year, additional) in models {
        if key == model_key {
            let mut details = Vec::new();
            if !size.is_empty() { details.push(size); }
            if !processor.is_empty() { details.push(processor); }
            if !year.is_empty() { details.push(year); }
            if !additional.is_empty() { details.push(additional); }

            let version = if details.is_empty() {
                name.to_string()
            } else {
                format!("{} ({})", name, details.join(", "))
            };

            return AppleModelInfo {
                key: model_key.to_string(),
                model: name.to_string(),
                version,
            };
        }
    }

    AppleModelInfo {
        key: model_key.to_string(),
        model: "Apple".to_string(),
        version: "Unknown".to_string(),
    }
}

// ---------------------------------------------------------------------------
// 树莓派硬件版本查询 (Os → getRaspberryPiRevision)
// ---------------------------------------------------------------------------

/// 树莓派硬件版本信息
pub struct RaspberryPiInfo {
    pub model: String,
    pub serial: String,
    pub revision_code: String,
    pub memory: u32,
    pub manufacturer: String,
    pub processor: String,
    pub pi_type: String,
    pub revision: String,
}

/// 树莓派 Revision 解码
pub fn get_raspberry_pi_revision(cpuinfo_lines: &[&str]) -> Option<RaspberryPiInfo> {
    let revision = find_value_in_lines(cpuinfo_lines, "revision", Some(":"), true, false);
    let model = find_value_in_lines(cpuinfo_lines, "model:", Some(":"), true, false);
    let serial = find_value_in_lines(cpuinfo_lines, "serial", Some(":"), true, false);

    if revision.is_empty() {
        return None;
    }

    // 旧格式 revision (短编码)
    let old_format: HashMap<&str, (&str, &str, u32, &str, &str)> = [
        ("0002", ("B", "1.0", 256, "Egoman", "BCM2835")),
        ("0003", ("B", "1.0", 256, "Egoman", "BCM2835")),
        ("0004", ("B", "2.0", 256, "Sony UK", "BCM2835")),
        ("0005", ("B", "2.0", 256, "Qisda", "BCM2835")),
        ("0006", ("B", "2.0", 256, "Egoman", "BCM2835")),
        ("0007", ("A", "2.0", 256, "Egoman", "BCM2835")),
        ("0008", ("A", "2.0", 256, "Sony UK", "BCM2835")),
        ("0009", ("A", "2.0", 256, "Qisda", "BCM2835")),
        ("000d", ("B", "2.0", 512, "Egoman", "BCM2835")),
        ("000e", ("B", "2.0", 512, "Sony UK", "BCM2835")),
        ("000f", ("B", "2.0", 512, "Egoman", "BCM2835")),
        ("0010", ("B+", "1.2", 512, "Sony UK", "BCM2835")),
        ("0011", ("CM1", "1.0", 512, "Sony UK", "BCM2835")),
        ("0012", ("A+", "1.1", 256, "Sony UK", "BCM2835")),
        ("0013", ("B+", "1.2", 512, "Embest", "BCM2835")),
        ("0014", ("CM1", "1.0", 512, "Embest", "BCM2835")),
        ("0015", ("A+", "1.1", 256, "Embest", "BCM2835")),
    ].iter().cloned().collect();

    if let Some(&(pi_type, rev, memory, mfr, proc)) = old_format.get(revision.as_str()) {
        return Some(RaspberryPiInfo {
            model: model.clone(),
            serial: serial.clone(),
            revision_code: revision.clone(),
            memory,
            manufacturer: mfr.to_string(),
            processor: proc.to_string(),
            pi_type: pi_type.to_string(),
            revision: rev.to_string(),
        });
    }

    // 新格式 revision (8位编码)
    let padded = format!("{:0>8}", revision.to_lowercase());
    if padded.len() < 8 {
        return None;
    }

    let processors = ["BCM2835", "BCM2836", "BCM2837", "BCM2711", "BCM2712"];
    let manufacturers = ["Sony UK", "Egoman", "Embest", "Sony Japan", "Embest", "Stadium"];

    let type_map: HashMap<&str, &str> = [
        ("00", "A"), ("01", "B"), ("02", "A+"), ("03", "B+"),
        ("04", "2B"), ("05", "Alpha (early prototype)"), ("06", "CM1"),
        ("08", "3B"), ("09", "Zero"), ("0a", "CM3"), ("0c", "Zero W"),
        ("0d", "3B+"), ("0e", "3A+"), ("0f", "Internal use only"),
        ("10", "CM3+"), ("11", "4B"), ("12", "Zero 2 W"), ("13", "400"),
        ("14", "CM4"), ("15", "CM4S"), ("17", "5"), ("18", "CM5"),
        ("19", "500/500+"), ("1a", "CM5 Lite"),
    ].iter().cloned().collect();

    let bits: Vec<u8> = padded.chars()
        .filter_map(|c| c.to_digit(2).map(|d| d as u8))
        .collect();

    if bits.len() < 32 {
        return None;
    }

    // 从 revision 编码中提取字段
    let revision_hex = &padded[2..]; // 跳过 "00" 前缀
    let mem_bits = u32::from_str_radix(&hex_to_binary(&revision_hex[2..3]).replace(|c: char| !c.is_ascii_digit(), ""), 2).unwrap_or(0);
    let mfr_idx = usize::from_str_radix(&revision_hex[3..4], 10).unwrap_or(0);
    let proc_idx = usize::from_str_radix(&revision_hex[4..5], 10).unwrap_or(0);
    let type_code = &revision_hex[5..7];
    let rev_digit = &revision_hex[7..8];

    let memory = 256 * 2u32.pow(mem_bits);
    let manufacturer = manufacturers.get(mfr_idx).unwrap_or(&"Unknown").to_string();
    let processor = processors.get(proc_idx).unwrap_or(&"Unknown").to_string();
    let pi_type = type_map.get(type_code).unwrap_or(&"").to_string();
    let revision_str = format!("1.{}", rev_digit);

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

// ---------------------------------------------------------------------------
// Windows CMD UTF-8 执行 (Vr → execWinCmdUtf8)
// ---------------------------------------------------------------------------

/// 在 Windows CMD 中执行命令, 自动切换 UTF-8 编码
pub fn exec_win_cmd_utf8(cmd: &str) -> std::io::Result<String> {
    let codepage = get_codepage();
    let full_cmd = format!("chcp 65001 > nul && cmd /C {} && chcp {} > nul", cmd, codepage);
    let output = Command::new("cmd").args(&["/C", &full_cmd]).output()?;
    Ok(String::from_utf8_lossy(&output.stdout).to_string())
}

// ---------------------------------------------------------------------------
// 导出模块公共 API (对应原版 T 对象的属性赋值)
// ---------------------------------------------------------------------------

/// 系统信息工具集合 — 对应原版 systeminfo (T) 对象
pub struct SystemInfoUtils;

impl SystemInfoUtils {
    pub fn to_int(s: &str) -> i64 { parse_int_safe(s) }
    pub fn split_by_number(s: &str) -> (String, String) { extract_numbers_and_letters(s) }
    pub fn get_codepage() -> String { get_codepage() }
    pub fn is_function(_f: &dyn Fn()) -> bool { true }
    pub fn cores() -> usize { get_cpu_count() }
    pub fn get_value(lines: &[&str], key: &str) -> String {
        find_value_in_lines(lines, key, None, false, false)
    }
    pub fn decode_escape_sequence(s: &str) -> String { hex_decode(s, None) }
    pub fn parse_date_time(s: &str, opts: Option<&HashMap<String, String>>) -> HashMap<String, String> {
        parse_date_time_string(s, opts)
    }
    pub fn find_object_by_key(items: &[serde_json::Value], field: &str, value: &str) -> i64 {
        find_index_by_field(items, field, value)
    }
    pub fn darwin_xcode_exists() -> bool { has_xcode() }
    pub fn get_vbox_manage() -> String { get_vbox_manage_path() }
    pub fn is_raspberry() -> bool { is_raspberry_pi(None) }
    pub fn is_raspbian() -> bool { is_raspbian() }
    pub fn sanitize_shell_string(s: &str) -> String { sanitize_string(s, false) }
    pub fn hex_to_bin(h: &str) -> String { hex_to_binary(h) }
    pub fn get_files_in_path(dir: &Path) -> Vec<PathBuf> { list_files_recursive(dir) }
    pub fn semver_cmp(a: &str, b: &str) -> i32 { semver_compare(a, b) }
    pub fn get_apple_model_info(key: &str) -> AppleModelInfo { get_apple_model(key) }
    pub fn clean_oem(s: &str) -> String { clean_oem_field(s) }
    pub fn windows_dir() -> String {
        std::env::var("WINDIR").unwrap_or_else(|_| "C:\\Windows".to_string())
    }
}
