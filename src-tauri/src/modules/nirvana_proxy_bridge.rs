//! Nirvana Proxy 桥：探测 / 启动 / 组合状态 / 打开 Qoder 无感开关（0006 A7/Q4）。
//!
//! 号源 = 无忧 `qoder-pool`；换号逻辑 = Proxy 进程内（MITM + DNS/hosts + rewrite）。
//! Cockpit 把无忧账号写入 Proxy 本地 `accounts.db` 的 `qoder_accounts.extra`，
//! **替换** Proxy 默认 cloud-pool 号源；不在 Cockpit 重做 MITM。

use serde::Serialize;
use serde_json::{json, Value};
use std::fs;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProxyDetectResult {
    pub found: bool,
    pub path: Option<String>,
    pub candidates_checked: usize,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProxyLaunchResult {
    pub success: bool,
    pub found: bool,
    pub path: Option<String>,
    pub already_running: bool,
    pub message: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProxyComboStatus {
    pub found: bool,
    pub path: Option<String>,
    pub running: bool,
    pub settings_path: Option<String>,
    pub proxy_port: u16,
    pub proxy_port_listening: bool,
    pub qoder_switch_enabled: bool,
    pub qoder_path: Option<String>,
    pub qoder_path_exists: bool,
    pub logged_in: bool,
    pub clash_enabled: bool,
    pub clash_api_url: Option<String>,
    pub clash_api_reachable: bool,
    /// Proxy 进程在跑 + settings 已开 Qoder 无感开关。
    pub qoder_proxy_ready: bool,
    pub clash_ip_rotate_ready: bool,
    /// Proxy 本地 `qoder_accounts` 行数（无忧号源注入目标）。
    pub qoder_local_pool_count: u64,
    pub accounts_db_path: Option<String>,
    pub notes: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProxyPrepareResult {
    pub success: bool,
    pub message: String,
    pub settings_path: Option<String>,
    pub backup_path: Option<String>,
    pub qoder_switch_enabled: bool,
    pub qoder_path: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProxyFeedResult {
    pub success: bool,
    pub message: String,
    pub email: Option<String>,
    pub accounts_db_path: Option<String>,
    pub qoder_local_pool_count: u64,
    pub prepare: Option<ProxyPrepareResult>,
    pub account: Option<Value>,
}

fn push_join(dir: Option<PathBuf>, parts: &[&str], out: &mut Vec<PathBuf>) {
    if let Some(mut d) = dir {
        for p in parts {
            d = d.join(p);
        }
        out.push(d);
    }
}

fn candidate_paths() -> Vec<PathBuf> {
    let mut out = Vec::new();
    #[cfg(windows)]
    {
        let userprofile = std::env::var_os("USERPROFILE").map(PathBuf::from);
        let local = std::env::var_os("LOCALAPPDATA").map(PathBuf::from);
        let appdata = std::env::var_os("APPDATA").map(PathBuf::from);
        let pf = std::env::var_os("ProgramFiles")
            .map(PathBuf::from)
            .or_else(|| Some(PathBuf::from(r"C:\Program Files")));
        let pf86 = std::env::var_os("ProgramFiles(x86)")
            .map(PathBuf::from)
            .or_else(|| Some(PathBuf::from(r"C:\Program Files (x86)")));
        let home = userprofile.clone();

        push_join(local.clone(), &["Programs", "nirvana-proxy", "nirvana-proxy.exe"], &mut out);
        push_join(local.clone(), &["nirvana-proxy", "nirvana-proxy.exe"], &mut out);
        push_join(appdata.clone(), &["nirvana-proxy", "nirvana-proxy.exe"], &mut out);
        push_join(appdata.clone(), &["nirvana-proxy.exe"], &mut out);
        push_join(home.clone(), &["Desktop", "nirvana-proxy.exe"], &mut out);
        push_join(home.clone(), &["Downloads", "nirvana-proxy.exe"], &mut out);
        push_join(pf.clone(), &["nirvana-proxy", "nirvana-proxy.exe"], &mut out);
        push_join(pf86.clone(), &["nirvana-proxy", "nirvana-proxy.exe"], &mut out);
        push_join(
            userprofile.clone(),
            &[".antigravity_cockpit", "bin", "nirvana-proxy.exe"],
            &mut out,
        );
        push_join(
            local.clone(),
            &["Programs", "Nirvana Proxy", "nirvana-proxy.exe"],
            &mut out,
        );
    }
    #[cfg(target_os = "macos")]
    {
        let home = std::env::var_os("HOME").map(PathBuf::from);
        out.push(PathBuf::from("/Applications/nirvana-proxy.app"));
        out.push(PathBuf::from("/Applications/Nirvana Proxy.app"));
        push_join(home.clone(), &["Applications", "nirvana-proxy.app"], &mut out);
        push_join(home.clone(), &["Applications", "Nirvana Proxy.app"], &mut out);
        push_join(home.clone(), &["Desktop", "nirvana-proxy"], &mut out);
        push_join(home.clone(), &["Downloads", "nirvana-proxy"], &mut out);
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        let home = std::env::var_os("HOME").map(PathBuf::from);
        push_join(home.clone(), &["bin", "nirvana-proxy"], &mut out);
        out.push(PathBuf::from("/usr/local/bin/nirvana-proxy"));
    }
    out
}

fn path_exists(p: &Path) -> bool {
    p.exists()
}

fn which_proxy() -> Option<PathBuf> {
    #[cfg(windows)]
    let cmd = ("where", "nirvana-proxy.exe");
    #[cfg(not(windows))]
    let cmd = ("which", "nirvana-proxy");

    let output = Command::new(cmd.0).arg(cmd.1).output().ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&output.stdout);
    let first = text.lines().next()?.trim();
    if first.is_empty() {
        return None;
    }
    let p = PathBuf::from(first);
    if path_exists(&p) {
        Some(p)
    } else {
        None
    }
}

pub fn detect_install() -> ProxyDetectResult {
    let candidates = candidate_paths();
    let checked = candidates.len();
    for p in &candidates {
        if path_exists(p) {
            return ProxyDetectResult {
                found: true,
                path: Some(p.display().to_string()),
                candidates_checked: checked,
            };
        }
    }
    if let Some(p) = which_proxy() {
        return ProxyDetectResult {
            found: true,
            path: Some(p.display().to_string()),
            candidates_checked: checked + 1,
        };
    }
    ProxyDetectResult {
        found: false,
        path: None,
        candidates_checked: checked,
    }
}

pub fn is_running() -> bool {
    #[cfg(windows)]
    {
        let output = Command::new("tasklist")
            .args(["/FI", "IMAGENAME eq nirvana-proxy.exe", "/NH"])
            .output();
        if let Ok(output) = output {
            let text = String::from_utf8_lossy(&output.stdout).to_lowercase();
            return text.contains("nirvana-proxy.exe");
        }
        false
    }
    #[cfg(not(windows))]
    {
        let output = Command::new("pgrep")
            .args(["-f", "nirvana-proxy"])
            .output();
        matches!(output, Ok(o) if o.status.success() && !o.stdout.is_empty())
    }
}

fn tcp_reachable(host: &str, port: u16) -> bool {
    let Ok(addr) = format!("{}:{}", host, port).parse::<SocketAddr>() else {
        return false;
    };
    std::net::TcpStream::connect_timeout(&addr, Duration::from_millis(400)).is_ok()
}

fn settings_dir() -> Option<PathBuf> {
    std::env::var_os("APPDATA").map(|a| PathBuf::from(a).join("NirvanaProxy"))
}

fn settings_path() -> Option<PathBuf> {
    settings_dir().map(|d| d.join("settings.json"))
}

fn auth_path() -> Option<PathBuf> {
    settings_dir().map(|d| d.join("auth.json"))
}

fn read_json_file(path: &Path) -> Option<Value> {
    let raw = fs::read_to_string(path).ok()?;
    serde_json::from_str(&raw).ok()
}

fn default_qoder_candidates() -> Vec<PathBuf> {
    let mut out = Vec::new();
    #[cfg(windows)]
    {
        let local = std::env::var_os("LOCALAPPDATA").map(PathBuf::from);
        push_join(local.clone(), &["Programs", "Qoder"], &mut out);
        push_join(local.clone(), &["Programs", "Qoder IDE"], &mut out);
        push_join(local.clone(), &["Qoder"], &mut out);
    }
    out
}

fn detect_qoder_install_dir() -> Option<String> {
    for p in default_qoder_candidates() {
        let exe = p.join("Qoder.exe");
        if exe.is_file() || p.is_dir() {
            return Some(p.display().to_string());
        }
    }
    None
}

fn parse_clash_port(api_url: &str) -> u16 {
    // http://127.0.0.1:9090 → 9090
    if let Some(rest) = api_url.rsplit(':').next() {
        let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
        if let Ok(p) = digits.parse::<u16>() {
            if p > 0 {
                return p;
            }
        }
    }
    9090
}

pub fn combo_status() -> ProxyComboStatus {
    let detect = detect_install();
    let running = is_running();
    let sp = settings_path();
    let settings = sp.as_ref().and_then(|p| read_json_file(p));
    let auth = auth_path().and_then(|p| read_json_file(&p));

    let proxy_port = settings
        .as_ref()
        .and_then(|v| v.get("proxyPort"))
        .and_then(|x| x.as_u64())
        .unwrap_or(18080) as u16;
    let qoder_switch_enabled = settings
        .as_ref()
        .and_then(|v| v.get("qoderSwitchEnabled"))
        .and_then(|x| x.as_bool())
        .unwrap_or(false);
    let clash_enabled = settings
        .as_ref()
        .and_then(|v| v.get("clashEnabled"))
        .and_then(|x| x.as_bool())
        .unwrap_or(false);
    let clash_api_url = settings
        .as_ref()
        .and_then(|v| v.get("clashApiUrl"))
        .and_then(|x| x.as_str())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    let qoder_path = settings
        .as_ref()
        .and_then(|v| v.pointer("/idePaths/qoder"))
        .and_then(|x| x.as_str())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .or_else(detect_qoder_install_dir);
    let qoder_path_exists = qoder_path
        .as_ref()
        .map(|p| {
            let pb = PathBuf::from(p);
            pb.is_dir() || pb.join("Qoder.exe").is_file() || pb.is_file()
        })
        .unwrap_or(false);
    let logged_in = auth
        .as_ref()
        .and_then(|v| v.get("token"))
        .and_then(|x| x.as_str())
        .map(|s| !s.trim().is_empty())
        .unwrap_or(false);

    let proxy_port_listening = tcp_reachable("127.0.0.1", proxy_port);
    let clash_port = clash_api_url
        .as_deref()
        .map(parse_clash_port)
        .unwrap_or(9090);
    let clash = tcp_reachable("127.0.0.1", clash_port);

    let mut notes = Vec::new();
    if !detect.found {
        notes.push("未找到 nirvana-proxy.exe".into());
    } else {
        notes.push(format!("已定位 Proxy：{}", detect.path.clone().unwrap_or_default()));
    }
    if let Some(ref p) = sp {
        notes.push(format!("settings：{}", p.display()));
    } else {
        notes.push("未找到 %APPDATA%\\NirvanaProxy\\settings.json".into());
    }
    notes.push(format!(
        "Qoder 无感开关 qoderSwitchEnabled={}；目标路径 {}",
        qoder_switch_enabled,
        qoder_path.clone().unwrap_or_else(|| "(未配置)".into())
    ));
    if running {
        notes.push(format!(
            "进程在跑；MITM 端口 :{} {}",
            proxy_port,
            if proxy_port_listening { "已监听" } else { "尚未监听/刚启动" }
        ));
    } else {
        notes.push("Proxy 未运行".into());
    }
    if logged_in {
        notes.push("Proxy auth.json 有登录态（不回显；供 Proxy 自己用，不是 Cockpit 云池）".into());
    } else {
        notes.push("Proxy auth.json 无登录态".into());
    }
    if clash_enabled {
        notes.push(format!(
            "settings.clashEnabled=true；API {:?} 可达={}",
            clash_api_url.clone().unwrap_or_else(|| format!("127.0.0.1:{}", clash_port)),
            clash
        ));
    } else {
        notes.push("settings.clashEnabled=false（出口轮换可选；账号无感不依赖 Clash）".into());
    }
    let accounts_db = accounts_db_path();
    let pool_count = qoder_local_pool_count();
    notes.push(format!(
        "Proxy 本地 qoder_accounts={}；db={}",
        pool_count,
        accounts_db
            .as_ref()
            .map(|p| p.display().to_string())
            .unwrap_or_else(|| "(无 APPDATA)".into())
    ));
    notes.push(
        "号源=无忧 qoder-pool；换号=Proxy MITM/rewrite。Cockpit 写入 accounts.db，不重做 cloud-pool。"
            .into(),
    );
    if pool_count == 0 {
        notes.push("本地 Qoder 号池为空：请先「无忧拉号写入 Proxy」。".into());
    }

    let qoder_proxy_ready = running && qoder_switch_enabled;
    ProxyComboStatus {
        found: detect.found,
        path: detect.path,
        running,
        settings_path: sp.map(|p| p.display().to_string()),
        proxy_port,
        proxy_port_listening,
        qoder_switch_enabled,
        qoder_path,
        qoder_path_exists,
        logged_in,
        clash_enabled,
        clash_api_url,
        clash_api_reachable: clash,
        qoder_proxy_ready,
        clash_ip_rotate_ready: clash_enabled && clash,
        qoder_local_pool_count: pool_count,
        accounts_db_path: accounts_db.map(|p| p.display().to_string()),
        notes,
    }
}

pub fn prepare_qoder_combo() -> ProxyPrepareResult {
    let Some(dir) = settings_dir() else {
        return ProxyPrepareResult {
            success: false,
            message: "无 APPDATA，无法写 NirvanaProxy settings".into(),
            settings_path: None,
            backup_path: None,
            qoder_switch_enabled: false,
            qoder_path: None,
        };
    };
    let _ = fs::create_dir_all(&dir);
    let path = dir.join("settings.json");
    let mut settings = read_json_file(&path).unwrap_or_else(|| json!({}));
    if !settings.is_object() {
        settings = json!({});
    }

    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let backup_path = dir.join(format!("settings.bak_cockpit_{}.json", ts));
    let backup_ok = fs::write(&backup_path, settings.to_string()).is_ok();

    let qoder = detect_qoder_install_dir().unwrap_or_else(|| {
        std::env::var("LOCALAPPDATA")
            .map(|l| PathBuf::from(l).join("Programs").join("Qoder").display().to_string())
            .unwrap_or_else(|_| String::new())
    });

    if let Some(obj) = settings.as_object_mut() {
        obj.insert("qoderSwitchEnabled".into(), Value::Bool(true));
        obj.insert("qoderTarget".into(), Value::String("qoder".into()));
        if !obj.contains_key("proxyPort") {
            obj.insert("proxyPort".into(), json!(18080));
        }
        let ide = obj
            .entry("idePaths".to_string())
            .or_insert_with(|| json!({}));
        if let Some(ide_obj) = ide.as_object_mut() {
            if !qoder.is_empty() {
                ide_obj.insert("qoder".into(), Value::String(qoder.clone()));
            }
        }
    }

    match fs::write(&path, serde_json::to_string_pretty(&settings).unwrap_or_else(|_| settings.to_string())) {
        Ok(()) => ProxyPrepareResult {
            success: true,
            message: if backup_ok {
                "已打开 qoderSwitchEnabled，并写入 idePaths.qoder；原 settings 已备份。请启动/重启 Nirvana Proxy；号源用无忧写入的本地 qoder_accounts。".into()
            } else {
                "已打开 qoderSwitchEnabled（备份失败也已写入）。请启动/重启 Nirvana Proxy。".into()
            },
            settings_path: Some(path.display().to_string()),
            backup_path: if backup_ok {
                Some(backup_path.display().to_string())
            } else {
                None
            },
            qoder_switch_enabled: true,
            qoder_path: if qoder.is_empty() { None } else { Some(qoder) },
        },
        Err(e) => ProxyPrepareResult {
            success: false,
            message: format!("写入 settings.json 失败: {}", e),
            settings_path: Some(path.display().to_string()),
            backup_path: if backup_ok {
                Some(backup_path.display().to_string())
            } else {
                None
            },
            qoder_switch_enabled: false,
            qoder_path: if qoder.is_empty() { None } else { Some(qoder) },
        },
    }
}

pub fn launch() -> ProxyLaunchResult {
    // 启动前先把 Qoder 无感开关/路径写进 Proxy settings（不碰 cloud-pool API）
    let prep = prepare_qoder_combo();
    let prep_note = if prep.success {
        "；已打开 qoderSwitchEnabled"
    } else {
        ""
    };

    if is_running() {
        let detect = detect_install();
        return ProxyLaunchResult {
            success: true,
            found: detect.found,
            path: detect.path,
            already_running: true,
            message: format!("Nirvana Proxy 已在运行{}", prep_note),
        };
    }

    let detect = detect_install();
    let Some(path) = detect.path.clone() else {
        return ProxyLaunchResult {
            success: false,
            found: false,
            path: None,
            already_running: false,
            message: "未找到 Nirvana Proxy，请先安装或把 nirvana-proxy.exe 放到常见目录".into(),
        };
    };

    #[cfg(windows)]
    let started = Command::new("cmd")
        .args(["/C", "start", "", &path])
        .spawn()
        .is_ok();
    #[cfg(target_os = "macos")]
    let started = {
        let mut c = Command::new("open");
        c.arg(&path);
        c.spawn().is_ok()
    };
    #[cfg(not(any(windows, target_os = "macos")))]
    let started = Command::new(&path).spawn().is_ok();

    if started {
        ProxyLaunchResult {
            success: true,
            found: true,
            path: Some(path),
            already_running: false,
            message: format!("已启动 Nirvana Proxy{}", prep_note),
        }
    } else {
        ProxyLaunchResult {
            success: false,
            found: true,
            path: Some(path),
            already_running: false,
            message: "启动失败（无法创建进程）".into(),
        }
    }
}

fn accounts_db_path() -> Option<PathBuf> {
    std::env::var_os("APPDATA").map(|a| PathBuf::from(a).join("NirvanaProxy").join("accounts.db"))
}

fn qoder_local_pool_count() -> u64 {
    let Some(path) = accounts_db_path() else {
        return 0;
    };
    if !path.exists() {
        return 0;
    }
    let Ok(conn) = rusqlite::Connection::open(&path) else {
        return 0;
    };
    conn.query_row("SELECT COUNT(*) FROM qoder_accounts", [], |r| r.get::<_, i64>(0))
        .map(|n| n as u64)
        .unwrap_or(0)
}

fn str_field(account: &Value, keys: &[&str]) -> String {
    for k in keys {
        if let Some(s) = account.get(*k).and_then(|v| v.as_str()) {
            let s = s.trim();
            if !s.is_empty() {
                return s.to_string();
            }
        }
    }
    String::new()
}

/// 把无忧账号映射成 Proxy `qoder_accounts.extra`（map[string]string JSON）。
/// Proxy Qoder 模块读 `security_oauth_token`；同时冗余 token/access_token 兜底。
pub fn build_qoder_extra_from_wuyou(account: &Value) -> Result<(String, Value), String> {
    let email = str_field(account, &["email"]);
    if email.is_empty() {
        return Err("账号缺少 email".into());
    }
    let access = str_field(account, &["access_token"]);
    let device = str_field(account, &["qoder_device_token", "device_token"]);
    let oauth = str_field(account, &["security_oauth_token"]);
    let primary = if !oauth.is_empty() {
        oauth.clone()
    } else if !access.is_empty() {
        access.clone()
    } else {
        device.clone()
    };
    if primary.is_empty() {
        return Err("账号缺少 access_token / qoder_device_token / security_oauth_token".into());
    }
    let refresh = str_field(account, &["refresh_token"]);
    let password = str_field(account, &["password"]);
    let uid = str_field(account, &["qoder_uid", "uid", "yx_uid"]);
    let machine_id = str_field(account, &["machine_id"]);

    let mut extra = serde_json::Map::new();
    extra.insert("token".into(), Value::String(primary.clone()));
    extra.insert("security_oauth_token".into(), Value::String(primary.clone()));
    if !access.is_empty() {
        extra.insert("access_token".into(), Value::String(access));
    }
    if !device.is_empty() {
        extra.insert("device_token".into(), Value::String(device.clone()));
        extra.insert("qoder_device_token".into(), Value::String(device));
    }
    if !refresh.is_empty() {
        extra.insert("refresh_token".into(), Value::String(refresh));
    }
    if !password.is_empty() {
        extra.insert("password".into(), Value::String(password));
    }
    if !uid.is_empty() {
        extra.insert("uid".into(), Value::String(uid.clone()));
        extra.insert("yx_uid".into(), Value::String(uid));
    }
    if !machine_id.is_empty() {
        extra.insert("machine_id".into(), Value::String(machine_id));
    }
    extra.insert("source".into(), Value::String("wuyou-qoder-pool".into()));
    Ok((email, Value::Object(extra)))
}

pub fn upsert_qoder_local_pool(email: &str, extra: &Value) -> Result<u64, String> {
    let path = accounts_db_path().ok_or_else(|| "无 APPDATA，无法写 NirvanaProxy accounts.db".to_string())?;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("创建 NirvanaProxy 目录失败: {e}"))?;
    }
    let conn = rusqlite::Connection::open(&path)
        .map_err(|e| format!("打开 accounts.db 失败: {e}"))?;
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS qoder_accounts (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            email TEXT NOT NULL UNIQUE,
            status TEXT NOT NULL DEFAULT 'active',
            login_count INTEGER NOT NULL DEFAULT 0,
            last_used_at TEXT DEFAULT '',
            created_at TEXT NOT NULL DEFAULT (datetime('now','localtime')),
            updated_at TEXT NOT NULL DEFAULT (datetime('now','localtime')),
            error_message TEXT DEFAULT '',
            extra TEXT DEFAULT '{}'
        );",
    )
    .map_err(|e| format!("确保 qoder_accounts 表失败: {e}"))?;

    let extra_text = serde_json::to_string(extra).unwrap_or_else(|_| "{}".into());
    conn.execute(
        "INSERT INTO qoder_accounts (email, status, extra, created_at, updated_at, error_message)
         VALUES (?1, 'active', ?2, datetime('now','localtime'), datetime('now','localtime'), '')
         ON CONFLICT(email) DO UPDATE SET
           status='active',
           extra=excluded.extra,
           error_message='',
           updated_at=datetime('now','localtime')",
        rusqlite::params![email, extra_text],
    )
    .map_err(|e| format!("写入 qoder_accounts 失败: {e}"))?;
    Ok(qoder_local_pool_count())
}

/// 无忧拉号 → 写入 Proxy 本地 qoder 号池 → 打开无感开关。
/// 若 Proxy 已在跑，可能需重启才能加载 DB（进程内 Store 不会自动热加载外部写入）。
pub fn feed_wuyou_qoder_into_proxy_pool(
    account_type: Option<String>,
    use_points: Option<bool>,
) -> ProxyFeedResult {
    let pulled = crate::modules::nirvana_qoder::pull_account(account_type, use_points);
    let ok = pulled.get("success").and_then(|v| v.as_bool()).unwrap_or(false);
    if !ok {
        return ProxyFeedResult {
            success: false,
            message: pulled
                .get("message")
                .and_then(|v| v.as_str())
                .unwrap_or("无忧拉号失败")
                .to_string(),
            email: pulled.get("email").and_then(|v| v.as_str()).map(String::from),
            accounts_db_path: accounts_db_path().map(|p| p.display().to_string()),
            qoder_local_pool_count: qoder_local_pool_count(),
            prepare: None,
            account: pulled.get("account").cloned(),
        };
    }
    let account = pulled.get("account").cloned().unwrap_or(Value::Null);
    let (email, extra) = match build_qoder_extra_from_wuyou(&account) {
        Ok(v) => v,
        Err(e) => {
            return ProxyFeedResult {
                success: false,
                message: format!("拉号成功但映射 Proxy extra 失败: {e}"),
                email: pulled.get("email").and_then(|v| v.as_str()).map(String::from),
                accounts_db_path: accounts_db_path().map(|p| p.display().to_string()),
                qoder_local_pool_count: qoder_local_pool_count(),
                prepare: None,
                account: Some(account),
            };
        }
    };
    let count = match upsert_qoder_local_pool(&email, &extra) {
        Ok(c) => c,
        Err(e) => {
            return ProxyFeedResult {
                success: false,
                message: format!("拉号成功但写入 Proxy accounts.db 失败: {e}"),
                email: Some(email),
                accounts_db_path: accounts_db_path().map(|p| p.display().to_string()),
                qoder_local_pool_count: qoder_local_pool_count(),
                prepare: None,
                account: Some(account),
            };
        }
    };
    let prepare = prepare_qoder_combo();
    let restart_hint = if is_running() {
        "；Proxy 已在运行，请重启 Proxy 以加载新号"
    } else {
        "；请启动 Nirvana Proxy"
    };
    ProxyFeedResult {
        success: true,
        message: format!(
            "已把无忧账号 {} 写入 Proxy 本地 qoder_accounts（共 {} 条）{}",
            email, count, restart_hint
        ),
        email: Some(email),
        accounts_db_path: accounts_db_path().map(|p| p.display().to_string()),
        qoder_local_pool_count: count,
        prepare: Some(prepare),
        account: Some(account),
    }
}

