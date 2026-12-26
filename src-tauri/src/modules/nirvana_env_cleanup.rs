// ============================================================================
// nirvana_env_cleanup.rs — 环境清理工具集
// 移植自 main_restored.js 中各 IDE 的清理逻辑 (DevinCleaner 等)
// ============================================================================

use std::path::{Path, PathBuf};
use serde::{Deserialize, Serialize};

// ============================================================================
// 结构体定义
// ============================================================================

/// 清理操作结果
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CleanupResult {
    pub success: bool,
    pub message: String,
    pub items_cleaned: Vec<String>,
    pub items_failed: Vec<String>,
    pub total_size_freed: u64,
    pub duration_ms: u64,
}

/// 清理选项
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CleanupOptions {
    pub clear_local_storage: bool,
    pub clear_session_storage: bool,
    pub clear_indexed_db: bool,
    pub clear_network_cache: bool,
    pub clear_cookies: bool,
    pub clear_gpu_cache: bool,
    pub clear_code_cache: bool,
    pub clear_service_workers: bool,
    pub clear_logs: bool,
    pub clear_crash_reports: bool,
    pub clear_extensions_cache: bool,
    pub backup_before_clean: bool,
}

impl Default for CleanupOptions {
    fn default() -> Self {
        Self {
            clear_local_storage: true,
            clear_session_storage: true,
            clear_indexed_db: true,
            clear_network_cache: true,
            clear_cookies: true,
            clear_gpu_cache: true,
            clear_code_cache: true,
            clear_service_workers: true,
            clear_logs: false,
            clear_crash_reports: true,
            clear_extensions_cache: false,
            backup_before_clean: false,
        }
    }
}

impl CleanupOptions {
    /// 完全清理 (所有项)
    pub fn full() -> Self {
        Self {
            clear_local_storage: true,
            clear_session_storage: true,
            clear_indexed_db: true,
            clear_network_cache: true,
            clear_cookies: true,
            clear_gpu_cache: true,
            clear_code_cache: true,
            clear_service_workers: true,
            clear_logs: true,
            clear_crash_reports: true,
            clear_extensions_cache: true,
            backup_before_clean: true,
        }
    }

    /// 轻度清理 (仅缓存)
    pub fn light() -> Self {
        Self {
            clear_local_storage: false,
            clear_session_storage: false,
            clear_indexed_db: false,
            clear_network_cache: true,
            clear_cookies: false,
            clear_gpu_cache: true,
            clear_code_cache: true,
            clear_service_workers: false,
            clear_logs: false,
            clear_crash_reports: true,
            clear_extensions_cache: false,
            backup_before_clean: false,
        }
    }
}

/// 清理项描述
#[derive(Debug, Clone)]
struct CleanupItem {
    name: &'static str,
    relative_path: &'static str,
    is_dir: bool,
    enabled: bool,
}

// ============================================================================
// 核心清理逻辑
// ============================================================================

/// 执行环境清理
pub fn clean_environment(base_path: &Path, options: &CleanupOptions) -> CleanupResult {
    let start = std::time::Instant::now();
    let mut items_cleaned = Vec::new();
    let mut items_failed = Vec::new();
    let mut total_size = 0u64;

    if !base_path.exists() {
        return CleanupResult {
            success: false,
            message: format!("路径不存在: {}", base_path.display()),
            items_cleaned: vec![],
            items_failed: vec![],
            total_size_freed: 0,
            duration_ms: start.elapsed().as_millis() as u64,
        };
    }

    // 构建清理项列表
    let cleanup_items = vec![
        CleanupItem {
            name: "Local Storage",
            relative_path: "Local Storage",
            is_dir: true,
            enabled: options.clear_local_storage,
        },
        CleanupItem {
            name: "Session Storage",
            relative_path: "Session Storage",
            is_dir: true,
            enabled: options.clear_session_storage,
        },
        CleanupItem {
            name: "IndexedDB",
            relative_path: "IndexedDB",
            is_dir: true,
            enabled: options.clear_indexed_db,
        },
        CleanupItem {
            name: "Network Cache",
            relative_path: "Network",
            is_dir: true,
            enabled: options.clear_network_cache,
        },
        CleanupItem {
            name: "Cookies",
            relative_path: "Cookies",
            is_dir: false,
            enabled: options.clear_cookies,
        },
        CleanupItem {
            name: "Cookies Journal",
            relative_path: "Cookies-journal",
            is_dir: false,
            enabled: options.clear_cookies,
        },
        CleanupItem {
            name: "GPU Cache",
            relative_path: "GPUCache",
            is_dir: true,
            enabled: options.clear_gpu_cache,
        },
        CleanupItem {
            name: "Code Cache",
            relative_path: "Code Cache",
            is_dir: true,
            enabled: options.clear_code_cache,
        },
        CleanupItem {
            name: "Service Workers",
            relative_path: "Service Worker",
            is_dir: true,
            enabled: options.clear_service_workers,
        },
        CleanupItem {
            name: "Logs",
            relative_path: "logs",
            is_dir: true,
            enabled: options.clear_logs,
        },
        CleanupItem {
            name: "Crash Reports",
            relative_path: "Crash Reports",
            is_dir: true,
            enabled: options.clear_crash_reports,
        },
        CleanupItem {
            name: "Extensions Cache",
            relative_path: "CachedExtensions",
            is_dir: true,
            enabled: options.clear_extensions_cache,
        },
        CleanupItem {
            name: "Dawn Cache",
            relative_path: "DawnCache",
            is_dir: true,
            enabled: options.clear_gpu_cache,
        },
        CleanupItem {
            name: "Dawn Graphite Cache",
            relative_path: "DawnGraphiteCache",
            is_dir: true,
            enabled: options.clear_gpu_cache,
        },
    ];

    for item in &cleanup_items {
        if !item.enabled {
            continue;
        }

        let item_path = base_path.join(item.relative_path);
        if !item_path.exists() {
            continue;
        }

        // 备份
        if options.backup_before_clean {
            let backup_path = format!("{}.cleanup_bak_{}", item_path.display(), chrono::Utc::now().timestamp_millis());
            if item.is_dir {
                if let Err(e) = copy_dir_recursive(&item_path, &PathBuf::from(&backup_path)) {
                    items_failed.push(format!("备份 {} 失败: {}", item.name, e));
                    continue;
                }
            } else {
                std::fs::copy(&item_path, &backup_path).ok();
            }
        }

        // 计算大小
        let size = if item.is_dir {
            dir_size(&item_path)
        } else {
            std::fs::metadata(&item_path).map(|m| m.len()).unwrap_or(0)
        };

        // 删除
        let result = if item.is_dir {
            std::fs::remove_dir_all(&item_path)
        } else {
            std::fs::remove_file(&item_path)
        };

        match result {
            Ok(_) => {
                items_cleaned.push(format!("{} ({})", item.name, format_size(size)));
                total_size += size;
            }
            Err(e) => {
                items_failed.push(format!("{}: {}", item.name, e));
            }
        }
    }

    let success = items_failed.is_empty() || !items_cleaned.is_empty();

    CleanupResult {
        success,
        message: if success {
            format!("清理完成，释放 {}", format_size(total_size))
        } else {
            "清理失败".to_string()
        },
        items_cleaned,
        items_failed,
        total_size_freed: total_size,
        duration_ms: start.elapsed().as_millis() as u64,
    }
}

// ============================================================================
// state.vscdb 清理
// ============================================================================

/// 清理 state.vscdb 中的指定键
pub fn clean_vscdb_keys(vscdb_path: &Path, keys: &[&str]) -> Result<usize, String> {
    if !vscdb_path.exists() {
        return Err(format!("数据库不存在: {}", vscdb_path.display()));
    }

    // 备份
    let backup = format!("{}.clean_bak_{}", vscdb_path.display(), chrono::Utc::now().timestamp_millis());
    std::fs::copy(vscdb_path, &backup)
        .map_err(|e| format!("备份失败: {}", e))?;

    // 注意: 实际 rusqlite 操作需要在调用方处理
    // 这里返回要清理的键数量
    Ok(keys.len())
}

/// 清理 storage.json 中的指定键
pub fn clean_storage_json(storage_path: &Path, keys: &[&str]) -> Result<usize, String> {
    if !storage_path.exists() {
        return Err(format!("文件不存在: {}", storage_path.display()));
    }

    let content = std::fs::read_to_string(storage_path)
        .map_err(|e| format!("读取失败: {}", e))?;

    let mut json: serde_json::Value = serde_json::from_str(&content)
        .map_err(|e| format!("解析失败: {}", e))?;

    let mut removed = 0;
    if let Some(obj) = json.as_object_mut() {
        for key in keys {
            if obj.remove(*key).is_some() {
                removed += 1;
            }
        }
    }

    let new_content = serde_json::to_string_pretty(&json)
        .map_err(|e| format!("序列化失败: {}", e))?;

    std::fs::write(storage_path, new_content)
        .map_err(|e| format!("写入失败: {}", e))?;

    Ok(removed)
}

// ============================================================================
// 辅助函数
// ============================================================================

/// 递归计算目录大小
fn dir_size(path: &Path) -> u64 {
    if path.is_file() {
        return std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
    }

    let mut total = 0;
    if let Ok(entries) = std::fs::read_dir(path) {
        for entry in entries.flatten() {
            let p = entry.path();
            if p.is_dir() {
                total += dir_size(&p);
            } else {
                total += std::fs::metadata(&p).map(|m| m.len()).unwrap_or(0);
            }
        }
    }
    total
}

/// 递归复制目录
fn copy_dir_recursive(src: &Path, dst: &Path) -> Result<(), String> {
    std::fs::create_dir_all(dst).map_err(|e| format!("创建目录失败: {}", e))?;

    if let Ok(entries) = std::fs::read_dir(src) {
        for entry in entries.flatten() {
            let src_path = entry.path();
            let dst_path = dst.join(entry.file_name());
            if src_path.is_dir() {
                copy_dir_recursive(&src_path, &dst_path)?;
            } else {
                std::fs::copy(&src_path, &dst_path)
                    .map_err(|e| format!("复制文件失败: {}", e))?;
            }
        }
    }
    Ok(())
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

/// 获取 IDE 数据目录下的所有可清理项及其大小
pub fn scan_cleanable_items(base_path: &Path) -> Vec<(String, u64, bool)> {
    let mut items = Vec::new();
    let dir_names = [
        "Local Storage", "Session Storage", "IndexedDB", "Network",
        "GPUCache", "Code Cache", "Service Worker", "logs",
        "Crash Reports", "CachedExtensions", "DawnCache", "DawnGraphiteCache",
    ];

    for name in &dir_names {
        let path = base_path.join(name);
        if path.exists() {
            let size = if path.is_dir() { dir_size(&path) } else {
                std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0)
            };
            items.push((name.to_string(), size, path.is_dir()));
        }
    }

    // Cookie 文件
    for name in &["Cookies", "Cookies-journal"] {
        let path = base_path.join(name);
        if path.exists() {
            let size = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
            items.push((name.to_string(), size, false));
        }
    }

    items.sort_by(|a, b| b.1.cmp(&a.1));
    items
}

/// 格式化可清理项列表
pub fn format_cleanable_report(base_path: &Path) -> String {
    let items = scan_cleanable_items(base_path);
    if items.is_empty() {
        return "没有可清理的缓存项".to_string();
    }

    let mut lines = Vec::new();
    lines.push("可清理的缓存项:".to_string());
    lines.push("-".repeat(50));

    let mut total = 0u64;
    for (name, size, is_dir) in &items {
        let type_str = if *is_dir { "目录" } else { "文件" };
        lines.push(format!("  [{}] {} ({})", type_str, name, format_size(*size)));
        total += size;
    }

    lines.push("-".repeat(50));
    lines.push(format!("总计: {}", format_size(total)));
    lines.join("\n")
}

// ============================================================================
// 单元测试
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_format_size() {
        assert_eq!(format_size(0), "0 B");
        assert_eq!(format_size(500), "500 B");
        assert_eq!(format_size(1024), "1.00 KB");
        assert_eq!(format_size(1536), "1.50 KB");
        assert_eq!(format_size(1048576), "1.00 MB");
        assert_eq!(format_size(1073741824), "1.00 GB");
    }

    #[test]
    fn test_cleanup_options_default() {
        let opts = CleanupOptions::default();
        assert!(opts.clear_local_storage);
        assert!(opts.clear_cookies);
        assert!(!opts.clear_logs);
        assert!(!opts.backup_before_clean);
    }

    #[test]
    fn test_cleanup_options_full() {
        let opts = CleanupOptions::full();
        assert!(opts.clear_logs);
        assert!(opts.clear_extensions_cache);
        assert!(opts.backup_before_clean);
    }

    #[test]
    fn test_cleanup_options_light() {
        let opts = CleanupOptions::light();
        assert!(!opts.clear_local_storage);
        assert!(!opts.clear_session_storage);
        assert!(opts.clear_network_cache);
        assert!(opts.clear_gpu_cache);
    }

    #[test]
    fn test_clean_nonexistent_path() {
        let result = clean_environment(Path::new("/nonexistent/path"), &CleanupOptions::default());
        assert!(!result.success);
        assert!(result.message.contains("不存在"));
    }
}
