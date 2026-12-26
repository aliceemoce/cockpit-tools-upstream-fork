//! 无忧小助手 — 用户偏好管理
//!
//! 移植自 main_restored.js 行 34616-34668：
//! - 读写 user-preferences.json
//! - get/set/setMany/getAll 操作
//! - IPC 注册 (user-preferences:get / set / set-many / get-all)

use std::fs;
use std::path::PathBuf;
use std::sync::Mutex;

use serde_json::{json, Value};
use tracing::{info, error};

// ─── 全局偏好存储 ──────────────────────────────────────────────────────────

/// 偏好文件路径缓存
static PREFS_PATH: Mutex<Option<PathBuf>> = Mutex::new(None);

/// 偏好数据缓存
static PREFS_DATA: Mutex<Option<Value>> = Mutex::new(None);

// ─── 初始化 ──────────────────────────────────────────────────────────────

/// 初始化用户偏好模块
///
/// 设置偏好文件路径。在 Tauri 中，userData 目录由 Tauri 管理。
pub fn init_user_prefs(data_dir: &PathBuf) {
    let prefs_path = data_dir.join("user-preferences.json");
    let mut path = PREFS_PATH.lock().unwrap();
    *path = Some(prefs_path);

    // 预加载
    load_preferences();
    info!("[UserPreferences] 初始化完成");
}

// ─── 核心操作 ──────────────────────────────────────────────────────────────

/// 加载偏好文件
///
/// 移植自 hn (loadPreferences) 函数。
fn load_preferences() -> Value {
    // 检查缓存
    {
        let data = PREFS_DATA.lock().unwrap();
        if let Some(ref prefs) = *data {
            return prefs.clone();
        }
    }

    let path = {
        let p = PREFS_PATH.lock().unwrap();
        p.clone()
    };

    let prefs = if let Some(ref p) = path {
        if p.exists() {
            match fs::read_to_string(p) {
                Ok(content) => match serde_json::from_str::<Value>(&content) {
                    Ok(parsed) => parsed,
                    Err(e) => {
                        error!("[UserPreferences] 解析偏好文件失败: {}", e);
                        json!({})
                    }
                },
                Err(e) => {
                    error!("[UserPreferences] 读取偏好文件失败: {}", e);
                    json!({})
                }
            }
        } else {
            json!({})
        }
    } else {
        json!({})
    };

    // 缓存
    {
        let mut data = PREFS_DATA.lock().unwrap();
        *data = Some(prefs.clone());
    }

    prefs
}

/// 保存偏好到文件
///
/// 移植自 nu (savePreferences) 函数。
fn save_preferences(prefs: &Value) {
    let path = {
        let p = PREFS_PATH.lock().unwrap();
        p.clone()
    };

    if let Some(ref p) = path {
        if let Some(parent) = p.parent() {
            let _ = fs::create_dir_all(parent);
        }
        match serde_json::to_string_pretty(prefs) {
            Ok(json_str) => match fs::write(p, json_str) {
                Ok(_) => {
                    // 更新缓存
                    let mut data = PREFS_DATA.lock().unwrap();
                    *data = Some(prefs.clone());
                }
                Err(e) => {
                    error!("[UserPreferences] 写入偏好文件失败: {}", e);
                }
            },
            Err(e) => {
                error!("[UserPreferences] 序列化偏好失败: {}", e);
            }
        }
    }
}

/// 获取单个偏好值
///
/// 移植自 gn (getPreference) 函数。
pub fn get_preference(key: &str) -> Option<Value> {
    let prefs = load_preferences();
    prefs.get(key).cloned()
}

/// 设置单个偏好值
///
/// 移植自 Qx (setPreference) 函数。
pub fn set_preference(key: &str, value: Value) {
    let mut prefs = load_preferences();
    if let Some(obj) = prefs.as_object_mut() {
        obj.insert(key.to_string(), value);
    }
    save_preferences(&prefs);
}

/// 批量设置偏好值
///
/// 移植自 Yx (setManyPreferences) 函数。
pub fn set_many_preferences(values: &Value) {
    let mut prefs = load_preferences();
    if let Some(obj) = prefs.as_object_mut() {
        if let Some(new_vals) = values.as_object() {
            for (k, v) in new_vals {
                obj.insert(k.clone(), v.clone());
            }
        }
    }
    save_preferences(&prefs);
}

/// 获取所有偏好值
///
/// 移植自 Xx (getAllPreferences) 函数。
pub fn get_all_preferences() -> Value {
    load_preferences()
}

// ─── 便捷方法 ──────────────────────────────────────────────────────────────

/// 获取主题设置
pub fn get_theme() -> String {
    get_preference("theme")
        .and_then(|v| v.as_str().map(|s| s.to_string()))
        .unwrap_or_else(|| "system".to_string())
}

/// 设置主题
pub fn set_theme(theme: &str) {
    set_preference("theme", json!(theme));
}

/// 获取是否深色模式
pub fn is_dark_mode() -> bool {
    let theme = get_theme();
    if theme == "dark" {
        return true;
    }
    if theme == "system" {
        // 在 Tauri 中可以通过系统 API 检测
        // 这里默认返回 false
        return false;
    }
    false
}

// ─── IPC 结果构建 ──────────────────────────────────────────────────────────

/// 处理 user-preferences:get IPC
pub fn ipc_get(key: &str) -> Option<Value> {
    get_preference(key)
}

/// 处理 user-preferences:set IPC
pub fn ipc_set(key: &str, value: Value) -> bool {
    set_preference(key, value);
    true
}

/// 处理 user-preferences:set-many IPC
pub fn ipc_set_many(values: &Value) -> bool {
    set_many_preferences(values);
    true
}

/// 处理 user-preferences:get-all IPC
pub fn ipc_get_all() -> Value {
    get_all_preferences()
}
