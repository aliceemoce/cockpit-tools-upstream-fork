// ============================================================================
// nirvana_app_framework.rs — 移植自 app-framework.js (1067行)
// ============================================================================
//
// 应用框架模块: 用户偏好管理 + 启动画面 + 窗口创建 + 自动更新 + 应用入口
//
// 原始文件: app-framework.js (从 main_restored.js 行 34616-35300 拆分)
// ============================================================================

use serde_json::Value;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

// ---------------------------------------------------------------------------
// 常量
// ---------------------------------------------------------------------------

/// 应用版本号 (对应原版 APP_VERSION)
pub const APP_VERSION: &str = "2.8.4";

/// 远程前端 URL (对应原版 remoteAppUrl)
pub const REMOTE_APP_URL: &str = "https://www.jzzcg.com/jzzcg-ai-suite/";

/// 更新服务器 URL
pub const UPDATE_SERVER_URL: &str = "https://www.jzzcg.com/jzzcg-ai-suite/release";

// ---------------------------------------------------------------------------
// [子模块 1] UserPreferences — 用户偏好管理
// ---------------------------------------------------------------------------

static CACHED_PREFERENCES: Mutex<Option<HashMap<String, Value>>> = Mutex::new(None);

/// 获取偏好文件路径
fn preferences_file_path() -> PathBuf {
    // Tauri 使用 app_data_dir 代替 Electron 的 userData
    let data_dir = crate::modules::nirvana_common::preferences_path()
        .parent()
        .map(|p| p.to_path_buf())
        .unwrap_or_else(|| {
            dirs::data_dir().unwrap_or_else(|| std::path::PathBuf::from("."))
        });
    data_dir.join("user-preferences.json")
}

/// 加载用户偏好 (带缓存) — 对应原版 loadPreferences()
pub fn load_preferences() -> HashMap<String, Value> {
    let mut cache = CACHED_PREFERENCES.lock().unwrap();
    if let Some(ref prefs) = *cache {
        return prefs.clone();
    }

    let path = preferences_file_path();
    if path.exists() {
        if let Ok(data) = std::fs::read_to_string(&path) {
            if let Ok(prefs) = serde_json::from_str::<HashMap<String, Value>>(&data) {
                *cache = Some(prefs.clone());
                return prefs;
            }
        }
    }

    let empty = HashMap::new();
    *cache = Some(empty.clone());
    empty
}

/// 保存用户偏好到文件 — 对应原版 savePreferences()
pub fn save_preferences(prefs: &HashMap<String, Value>) {
    let path = preferences_file_path();
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    match serde_json::to_string_pretty(prefs) {
        Ok(json) => {
            if let Err(e) = std::fs::write(&path, json) {
                eprintln!("[UserPreferences] 写入偏好文件失败: {}", e);
            } else {
                let mut cache = CACHED_PREFERENCES.lock().unwrap();
                *cache = Some(prefs.clone());
            }
        }
        Err(e) => {
            eprintln!("[UserPreferences] 序列化偏好失败: {}", e);
        }
    }
}

/// 获取单个偏好值 — 对应原版 getPreference()
pub fn get_preference(key: &str) -> Option<Value> {
    load_preferences().get(key).cloned()
}

/// 设置单个偏好值 — 对应原版 setPreference()
pub fn set_preference(key: &str, value: Value) {
    let mut prefs = load_preferences();
    prefs.insert(key.to_string(), value);
    save_preferences(&prefs);
}

/// 批量设置偏好值 — 对应原版 setManyPreferences()
pub fn set_many_preferences(updates: &HashMap<String, Value>) {
    let mut prefs = load_preferences();
    for (k, v) in updates {
        prefs.insert(k.clone(), v.clone());
    }
    save_preferences(&prefs);
}

/// 获取所有偏好值 — 对应原版 getAllPreferences()
pub fn get_all_preferences() -> HashMap<String, Value> {
    load_preferences()
}

// ---------------------------------------------------------------------------
// [子模块 2] 启动画面 HTML 生成
// ---------------------------------------------------------------------------

/// 生成启动画面 HTML — 对应原版 generateSplashHtml()
pub fn generate_splash_html(icon_path: &Path) -> String {
    let logo_data_uri = match std::fs::read(icon_path) {
        Ok(data) => {
            use base64::Engine;
            let encoded = base64::engine::general_purpose::STANDARD.encode(&data);
            format!("data:image/png;base64,{}", encoded)
        }
        Err(_) => String::new(),
    };

    let is_dark = get_preference("theme")
        .and_then(|v| v.as_str().map(|s| s == "dark"))
        .unwrap_or(false);

    let bg_gradient = if is_dark {
        "linear-gradient(135deg, #0f0a1a 0%, #1a1030 50%, #0f0a1a 100%)"
    } else {
        "linear-gradient(135deg, #f8fafc 0%, #f1f5f9 50%, #f8fafc 100%)"
    };

    let title_color = if is_dark { "#c084fc" } else { "#7c3aed" };
    let subtitle_color = if is_dark {
        "rgba(167,139,250,0.5)"
    } else {
        "rgba(100,116,139,0.6)"
    };
    let dot_color = if is_dark { "#a78bfa" } else { "#8b5cf6" };
    let bg_color = if is_dark { "#0f0a1a" } else { "#f8fafc" };

    let logo_img = if !logo_data_uri.is_empty() {
        format!(r#"<img class="logo" src="{}" alt="Logo">"#, logo_data_uri)
    } else {
        String::new()
    };

    format!(
        r#"<!DOCTYPE html>
<html>
<head>
  <meta charset="utf-8">
  <style>
    * {{ margin: 0; padding: 0; box-sizing: border-box; }}
    body {{
      background: {};
      display: flex;
      flex-direction: column;
      align-items: center;
      justify-content: center;
      height: 100vh;
      font-family: -apple-system, BlinkMacSystemFont, 'Segoe UI', system-ui, sans-serif;
      user-select: none;
      overflow: hidden;
    }}
    .logo {{
      width: 80px; height: 80px; margin-bottom: 16px;
      animation: logoIn 0.6s ease-out;
    }}
    .title {{
      font-size: 20px; font-weight: 600; color: {};
      letter-spacing: 1px; margin-bottom: 8px;
      animation: fadeIn 0.8s ease-out 0.2s both;
    }}
    .subtitle {{
      font-size: 12px; color: {}; margin-bottom: 24px;
      animation: fadeIn 0.8s ease-out 0.4s both;
    }}
    .dots {{ display: flex; gap: 8px; animation: fadeIn 0.8s ease-out 0.6s both; }}
    .dot {{
      width: 6px; height: 6px; border-radius: 50%; background: {};
      animation: bounce 1.4s infinite ease-in-out both;
    }}
    .dot:nth-child(1) {{ animation-delay: -0.32s; }}
    .dot:nth-child(2) {{ animation-delay: -0.16s; }}
    .dot:nth-child(3) {{ animation-delay: 0s; }}
    @keyframes logoIn {{ from {{ transform: scale(0.5); opacity: 0; }} to {{ transform: scale(1); opacity: 1; }} }}
    @keyframes fadeIn {{ from {{ opacity: 0; transform: translateY(8px); }} to {{ opacity: 1; transform: translateY(0); }} }}
    @keyframes bounce {{ 0%, 80%, 100% {{ transform: scale(0); opacity: 0.3; }} 40% {{ transform: scale(1); opacity: 1; }} }}
  </style>
</head>
<body>
  {}
  <div class="title">无忧小助手</div>
  <div class="subtitle">NIRVANA · 正在启动</div>
  <div class="dots">
    <div class="dot"></div>
    <div class="dot"></div>
    <div class="dot"></div>
  </div>
</body>
</html>"#,
        bg_gradient, title_color, subtitle_color, dot_color, logo_img
    )
}

// ---------------------------------------------------------------------------
// [子模块 3] AutoUpdater — 自动更新管理器
// ---------------------------------------------------------------------------

/// 更新状态
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct UpdateStatus {
    pub status: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub percent: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub transferred: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub total: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bytes_per_second: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub force_update: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub update_message: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub changelog: Option<String>,
    pub platform: String,
}

/// 更新配置 (从 update-config.json 获取)
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct UpdateConfig {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub forceUpdate: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub latestVersion: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub minVersion: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub forceUpdateMessage: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub updateMessage: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub changelog: Option<String>,
}

/// 语义化版本比较 — 对应原版 compareVersions()
/// 返回: -1 (a < b), 0 (相等), 1 (a > b)
pub fn compare_versions(a: &str, b: &str) -> i32 {
    let a_clean = a.trim_start_matches('v');
    let b_clean = b.trim_start_matches('v');

    let a_parts: Vec<u64> = a_clean
        .split('.')
        .filter_map(|s| s.parse().ok())
        .collect();
    let b_parts: Vec<u64> = b_clean
        .split('.')
        .filter_map(|s| s.parse().ok())
        .collect();

    let max_len = a_parts.len().max(b_parts.len());
    for i in 0..max_len {
        let num_a = a_parts.get(i).copied().unwrap_or(0);
        let num_b = b_parts.get(i).copied().unwrap_or(0);
        if num_a < num_b {
            return -1;
        }
        if num_a > num_b {
            return 1;
        }
    }
    0
}

/// 判断是否需要强制更新 — 对应原版 isForceUpdate()
pub fn is_force_update(current_ver: &str, config: &Option<UpdateConfig>) -> bool {
    if let Some(cfg) = config {
        if cfg.forceUpdate == Some(true) {
            if let Some(ref latest) = cfg.latestVersion {
                if compare_versions(current_ver, latest) < 0 {
                    return true;
                }
            }
        }
        if let Some(ref min_ver) = cfg.minVersion {
            if compare_versions(current_ver, min_ver) < 0 {
                return true;
            }
        }
    }
    false
}

/// 构造下载 URL — 对应原版 buildDownloadUrl()
pub fn build_download_url(version: &str) -> String {
    let arch_suffix = if std::env::consts::ARCH == "aarch64" {
        "-arm64"
    } else {
        ""
    };
    let filename = format!("无忧小助手-{}{}.dmg", version, arch_suffix);
    format!("{}/{}", UPDATE_SERVER_URL, filename)
}

// ---------------------------------------------------------------------------
// [子模块 4] 应用入口 — 数据迁移 + 邮箱脱敏 + 单实例锁
// ---------------------------------------------------------------------------

/// 数据迁移: windsurf_assistant → nirvana — 对应原版 migrateAppData()
pub fn migrate_app_data() {
    let old_name = "windsurf_assistant";
    let new_name = "nirvana";

    if let Ok(app_data) = std::env::var("APPDATA") {
        let old_path = Path::new(&app_data).join(old_name);
        let new_path = Path::new(&app_data).join(new_name);

        if old_path.exists() && !new_path.exists() {
            println!(
                "[Nirvana Migration] 发现旧数据，开始搬家: {} -> {}",
                old_path.display(),
                new_path.display()
            );
            match std::fs::rename(&old_path, &new_path) {
                Ok(_) => println!("[Nirvana Migration] 搬家成功！所有数据已保留。"),
                Err(e) => eprintln!("[Nirvana Migration] 搬家遇到点小问题: {}", e),
            }
        }
    }
}

/// 邮箱脱敏 — 对应原版 maskEmail()
pub fn mask_email(email: &str) -> String {
    if email.is_empty() {
        return String::new();
    }

    let at_idx = email.find('@');
    if at_idx.is_none() || at_idx == Some(0) {
        return email.to_string();
    }

    let at_pos = at_idx.unwrap();
    let local_part = &email[..at_pos];
    let domain_part = &email[at_pos..];

    if local_part.len() <= 2 {
        return format!("{}***{}", &local_part[..1], domain_part);
    }
    if local_part.len() <= 5 {
        return format!(
            "{}***{}{}",
            &local_part[..1],
            &local_part[local_part.len() - 1..],
            domain_part
        );
    }
    format!(
        "{}***{}{}",
        &local_part[..3],
        &local_part[local_part.len() - 2..],
        domain_part
    )
}

// ---------------------------------------------------------------------------
// IPC 注册辅助 (Tauri 命令)
// ---------------------------------------------------------------------------

/// user-preferences:get — 获取单个偏好
#[cfg_attr(feature = "tauri-runtime", tauri::command)]
pub fn cmd_preference_get(key: String) -> Option<Value> {
    get_preference(&key)
}

/// user-preferences:set — 设置单个偏好
#[cfg_attr(feature = "tauri-runtime", tauri::command)]
pub fn cmd_preference_set(key: String, value: Value) -> bool {
    set_preference(&key, value);
    true
}

/// user-preferences:set-many — 批量设置偏好
#[cfg_attr(feature = "tauri-runtime", tauri::command)]
pub fn cmd_preference_set_many(updates: HashMap<String, Value>) -> bool {
    set_many_preferences(&updates);
    true
}

/// user-preferences:get-all — 获取所有偏好
#[cfg_attr(feature = "tauri-runtime", tauri::command)]
pub fn cmd_preference_get_all() -> HashMap<String, Value> {
    get_all_preferences()
}

/// updater:get-version — 获取当前版本
#[cfg_attr(feature = "tauri-runtime", tauri::command)]
pub fn cmd_get_version() -> HashMap<String, String> {
    let mut result = HashMap::new();
    result.insert("version".to_string(), APP_VERSION.to_string());
    result
}

/// updater:open-download-url — 打开下载 URL
#[cfg_attr(feature = "tauri-runtime", tauri::command)]
pub fn cmd_open_download_url(version: Option<String>) -> HashMap<String, String> {
    let ver = version
        .or_else(|| None)
        .unwrap_or_default();
    if ver.is_empty() {
        let mut result = HashMap::new();
        result.insert("success".to_string(), "false".to_string());
        result.insert("message".to_string(), "No version specified".to_string());
        return result;
    }
    let url = build_download_url(&ver);
    // 在 Tauri 中使用 shell 打开 URL
    if cfg!(target_os = "windows") {
        let _ = std::process::Command::new("cmd").args(&["/C", "start", &url]).spawn();
    } else if cfg!(target_os = "macos") {
        let _ = std::process::Command::new("open").arg(&url).spawn();
    } else {
        let _ = std::process::Command::new("xdg-open").arg(&url).spawn();
    }
    let mut result = HashMap::new();
    result.insert("success".to_string(), "true".to_string());
    result.insert("url".to_string(), url);
    result
}
