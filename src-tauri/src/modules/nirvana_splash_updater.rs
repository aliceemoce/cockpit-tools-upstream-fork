//! 无忧小助手 — 启动画面 + 自动更新管理器 + 应用入口
//!
//! 移植自 main_restored.js 行 34670-35300：
//! - 启动画面 HTML 生成 (ev / generateSplashHtml)
//! - 启动窗口创建 (tv / createSplashWindow)
//! - 远程 URL 加载 (sv / loadRemoteUrl)
//! - 应用 UI 加载 (nv / loadAppUI)
//! - 自动更新管理器 (rv / createAutoUpdater)
//!   - 版本比较
//!   - 强制更新检测
//!   - 更新配置获取 (update-config.json)
//!   - 下载进度跟踪
//!   - 更新状态缓存与重推
//! - 数据迁移 (ov / migrateAppData)
//! - 单实例锁
//! - 日志配置
//! - 全局错误处理

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{json, Value};
use tracing::{info, error, warn};

// ─── 启动画面 ──────────────────────────────────────────────────────────────

/// 生成启动画面 HTML
///
/// 移植自 ev (generateSplashHtml) 函数。
/// 生成带有 Logo + 动画的启动画面 HTML。
pub fn generate_splash_html(icon_path: &str, is_dark: bool) -> String {
    let logo_data_uri = match fs::read(icon_path) {
        Ok(bytes) => {
            let b64 = base64::Engine::encode(
                &base64::engine::general_purpose::STANDARD,
                &bytes,
            );
            format!("data:image/png;base64,{}", b64)
        }
        Err(_) => {
            warn!("[Splash] 无法读取 icon 文件: {}", icon_path);
            String::new()
        }
    };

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

    let logo_html = if !logo_data_uri.is_empty() {
        format!(
            r#"<img class="logo" src="{}" alt="Logo">"#,
            logo_data_uri
        )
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
      -webkit-app-region: drag;
      user-select: none;
      overflow: hidden;
    }}
    .logo {{
      width: 80px;
      height: 80px;
      margin-bottom: 16px;
      animation: logoIn 0.6s ease-out;
    }}
    .title {{
      font-size: 20px;
      font-weight: 600;
      color: {};
      letter-spacing: 1px;
      margin-bottom: 8px;
      animation: fadeIn 0.8s ease-out 0.2s both;
    }}
    .subtitle {{
      font-size: 12px;
      color: {};
      margin-bottom: 24px;
      animation: fadeIn 0.8s ease-out 0.4s both;
    }}
    .dots {{
      display: flex;
      gap: 8px;
      animation: fadeIn 0.8s ease-out 0.6s both;
    }}
    .dot {{
      width: 6px;
      height: 6px;
      border-radius: 50%;
      background: {};
      animation: bounce 1.4s infinite ease-in-out both;
    }}
    .dot:nth-child(1) {{ animation-delay: -0.32s; }}
    .dot:nth-child(2) {{ animation-delay: -0.16s; }}
    .dot:nth-child(3) {{ animation-delay: 0s; }}
    @keyframes logoIn {{
      from {{ transform: scale(0.5); opacity: 0; }}
      to {{ transform: scale(1); opacity: 1; }}
    }}
    @keyframes fadeIn {{
      from {{ opacity: 0; transform: translateY(8px); }}
      to {{ opacity: 1; transform: translateY(0); }}
    }}
    @keyframes bounce {{
      0%, 80%, 100% {{ transform: scale(0); opacity: 0.3; }}
      40% {{ transform: scale(1); opacity: 1; }}
    }}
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
        bg_gradient, title_color, subtitle_color, dot_color, logo_html
    )
}

// ─── 自动更新管理器 ──────────────────────────────────────────────────────

/// 更新状态
#[derive(Clone, Debug)]
pub struct UpdateStatus {
    pub status: String,
    pub version: Option<String>,
    pub release_notes: Option<String>,
    pub force_update: Option<bool>,
    pub update_message: Option<String>,
    pub changelog: Option<String>,
    pub percent: Option<f64>,
    pub transferred: Option<f64>,
    pub total: Option<f64>,
    pub bytes_per_second: Option<f64>,
    pub message: Option<String>,
}

impl UpdateStatus {
    pub fn to_json(&self) -> Value {
        let mut obj = serde_json::Map::new();
        obj.insert("status".to_string(), json!(self.status));
        if let Some(ref v) = self.version {
            obj.insert("version".to_string(), json!(v));
        }
        if let Some(ref v) = self.release_notes {
            obj.insert("releaseNotes".to_string(), json!(v));
        }
        if let Some(v) = self.force_update {
            obj.insert("forceUpdate".to_string(), json!(v));
        }
        if let Some(ref v) = self.update_message {
            obj.insert("updateMessage".to_string(), json!(v));
        }
        if let Some(ref v) = self.changelog {
            obj.insert("changelog".to_string(), json!(v));
        }
        if let Some(v) = self.percent {
            obj.insert("percent".to_string(), json!(v));
        }
        if let Some(v) = self.transferred {
            obj.insert("transferred".to_string(), json!(v));
        }
        if let Some(v) = self.total {
            obj.insert("total".to_string(), json!(v));
        }
        if let Some(v) = self.bytes_per_second {
            obj.insert("bytesPerSecond".to_string(), json!(v));
        }
        if let Some(ref v) = self.message {
            obj.insert("message".to_string(), json!(v));
        }
        Value::Object(obj)
    }
}

/// 更新配置（从 update-config.json 获取）
#[derive(Clone, Debug)]
pub struct UpdateConfig {
    pub force_update: Option<bool>,
    pub latest_version: Option<String>,
    pub force_update_message: Option<String>,
    pub min_version: Option<String>,
    pub update_message: Option<String>,
    pub changelog: Option<String>,
}

/// 自动更新管理器
///
/// 移植自 rv (createAutoUpdater) 函数。
pub struct AutoUpdater {
    update_server_url: String,
    platform: String,
    update_config: Option<UpdateConfig>,
    cached_status: Option<UpdateStatus>,
    has_downloaded: bool,
    current_version: String,
}

impl AutoUpdater {
    /// 创建新的自动更新管理器
    pub fn new(update_server_url: Option<&str>, current_version: &str) -> Self {
        let url = update_server_url
            .unwrap_or("https://www.jzzcg.com/jzzcg-ai-suite/release");
        let platform = if cfg!(target_os = "macos") {
            "darwin"
        } else {
            "win32"
        };

        AutoUpdater {
            update_server_url: url.to_string(),
            platform: platform.to_string(),
            update_config: None,
            cached_status: None,
            has_downloaded: false,
            current_version: current_version.to_string(),
        }
    }

    /// 比较两个版本号
    ///
    /// 返回 -1 (v1 < v2), 0 (相等), 1 (v1 > v2)
    pub fn compare_versions(v1: &str, v2: &str) -> i32 {
        fn clean<'a>(s: &'a str) -> &'a str {
            s.trim_start_matches('v')
        }
        let parts1: Vec<u32> = clean(v1)
            .split('.')
            .filter_map(|s| s.parse().ok())
            .collect();
        let parts2: Vec<u32> = clean(v2)
            .split('.')
            .filter_map(|s| s.parse().ok())
            .collect();

        let max_len = parts1.len().max(parts2.len());
        for i in 0..max_len {
            let a = parts1.get(i).copied().unwrap_or(0);
            let b = parts2.get(i).copied().unwrap_or(0);
            if a < b {
                return -1;
            }
            if a > b {
                return 1;
            }
        }
        0
    }

    /// 检查是否需要强制更新
    ///
    /// 移植自 a (shouldForceUpdate) 函数。
    pub fn should_force_update(&self) -> bool {
        if let Some(ref config) = self.update_config {
            // 全局强制更新
            if config.force_update.unwrap_or(false) {
                if let Some(ref latest) = config.latest_version {
                    if Self::compare_versions(&self.current_version, latest) < 0 {
                        info!(
                            "[AutoUpdater] 全局强制更新: {} < {}",
                            self.current_version, latest
                        );
                        return true;
                    }
                }
            }
            // 最低版本检查
            if let Some(ref min_ver) = config.min_version {
                if Self::compare_versions(&self.current_version, min_ver) < 0 {
                    info!(
                        "[AutoUpdater] 低于最低版本: {} < {}",
                        self.current_version, min_ver
                    );
                    return true;
                }
            }
        }
        false
    }

    /// 获取更新配置
    ///
    /// 移植自 c (fetchUpdateConfig) 函数。
    pub async fn fetch_update_config(&self) -> Option<UpdateConfig> {
        let url = format!("{}/update-config.json", self.update_server_url);

        let client = match reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(10))
            .build()
        {
            Ok(c) => c,
            Err(e) => {
                error!("[AutoUpdater] 创建 HTTP 客户端失败: {}", e);
                return None;
            }
        };

        match client
            .get(&url)
            .header("Cache-Control", "no-cache")
            .send()
            .await
        {
            Ok(resp) => match resp.json::<Value>().await {
                Ok(data) => {
                    info!("[AutoUpdater] 获取更新配置成功: {}", data);
                    Some(UpdateConfig {
                        force_update: data["forceUpdate"].as_bool(),
                        latest_version: data["latestVersion"]
                            .as_str()
                            .map(|s| s.to_string()),
                        force_update_message: data["forceUpdateMessage"]
                            .as_str()
                            .map(|s| s.to_string()),
                        min_version: data["minVersion"]
                            .as_str()
                            .map(|s| s.to_string()),
                        update_message: data["updateMessage"]
                            .as_str()
                            .map(|s| s.to_string()),
                        changelog: data["changelog"]
                            .as_str()
                            .map(|s| s.to_string()),
                    })
                }
                Err(e) => {
                    error!("[AutoUpdater] 解析更新配置失败: {}", e);
                    None
                }
            },
            Err(e) => {
                error!("[AutoUpdater] 获取更新配置失败: {}", e);
                None
            }
        }
    }

    /// 设置更新配置
    pub fn set_update_config(&mut self, config: Option<UpdateConfig>) {
        self.update_config = config;
    }

    /// 获取缓存的更新状态
    pub fn get_cached_status(&self) -> Option<&UpdateStatus> {
        self.cached_status.as_ref()
    }

    /// 缓存更新状态
    pub fn set_cached_status(&mut self, status: UpdateStatus) {
        self.cached_status = Some(status);
    }

    /// 获取当前版本
    pub fn get_version(&self) -> &str {
        &self.current_version
    }

    /// 获取下载 URL
    ///
    /// 移植自 u (getDownloadUrl) 函数。
    pub fn get_download_url(&self, version: &str) -> String {
        let arch_suffix = if std::env::consts::ARCH == "aarch64" {
            "-arm64"
        } else {
            ""
        };

        let ext = if cfg!(target_os = "macos") {
            "dmg"
        } else {
            "exe"
        };

        format!(
            "{}/无忧小助手-{}{}.{}",
            self.update_server_url, version, arch_suffix, ext
        )
    }

    /// 获取更新配置信息
    pub fn get_update_config_info(&self) -> Option<Value> {
        self.update_config.as_ref().map(|config| {
            json!({
                "forceUpdate": config.force_update,
                "latestVersion": config.latest_version,
                "forceUpdateMessage": config.force_update_message,
                "minVersion": config.min_version,
                "updateMessage": config.update_message,
                "changelog": config.changelog,
                "isForceUpdate": self.should_force_update(),
                "currentVersion": self.current_version,
                "platform": self.platform
            })
        })
    }

    /// 标记更新已下载
    pub fn mark_downloaded(&mut self) {
        self.has_downloaded = true;
    }

    /// 检查更新是否已下载
    pub fn is_downloaded(&self) -> bool {
        self.has_downloaded
    }
}

// ─── 数据迁移 ──────────────────────────────────────────────────────────────

/// 执行数据迁移：windsurf_assistant → nirvana
///
/// 移植自 ov (migrateAppData) 函数。
pub fn migrate_app_data(app_data_dir: &Path) {
    let old_name = "windsurf_assistant";
    let new_name = "nirvana";

    let old_path = app_data_dir.join(old_name);
    let new_path = app_data_dir.join(new_name);

    if old_path.exists() && !new_path.exists() {
        info!(
            "[Nirvana Migration] 发现旧数据，开始搬家: {} -> {}",
            old_path.display(),
            new_path.display()
        );
        match fs::rename(&old_path, &new_path) {
            Ok(_) => {
                info!("[Nirvana Migration] 搬家成功！所有数据已保留。");
            }
            Err(e) => {
                error!("[Nirvana Migration] 搬家遇到点小问题: {}", e);
            }
        }
    }
}

// ─── 加载失败页面 ──────────────────────────────────────────────────────────

/// 生成加载失败时的错误页面 HTML
pub fn generate_error_html() -> String {
    r#"<!DOCTYPE html><html><head><meta charset="utf-8"><title>加载失败</title></head>
      <body style="display:flex;flex-direction:column;align-items:center;justify-content:center;height:100vh;font-family:system-ui;background:#0f0a1a;color:#e2e8f0;">
        <h1 style="color:#c084fc;">加载失败</h1>
        <p style="color:#a78bfa80;">无法连接远程服务器且本地文件缺失</p>
        <button onclick="location.reload()" style="margin-top:20px;padding:10px 24px;background:#7c3aed;color:white;border:none;border-radius:8px;cursor:pointer;font-size:14px;">重试</button>
      </body></html>"#
        .to_string()
}

// ─── 版本常量 ──────────────────────────────────────────────────────────────

/// 应用版本号
/// 从 Cargo.toml 读取
pub fn get_app_version() -> String {
    env!("CARGO_PKG_VERSION").to_string()
}

/// 获取应用名称
pub fn get_app_name() -> &'static str {
    "无忧小助手"
}

/// 获取应用副标题
pub fn get_app_subtitle() -> &'static str {
    "NIRVANA"
}
