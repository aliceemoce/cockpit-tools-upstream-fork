//! 续杯管家续费台偏好：读写 `~/.wuxian-assistant` 与 `~/.cursor-switch-assistant/config.json`（对齐管家 14.3.x）。

use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};

use crate::modules::atomic_write;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct XubeiRenewalPrefs {
    pub seamless_enabled: bool,
    pub auto_enable_auto_switch: bool,
    pub auto_switch: bool,
    pub auto_reset_machine: bool,
    pub auto_send_continue: bool,
    /// 0041：兼容旧配置字段；云端定时拉号已停用，始终返回 false。
    pub scheduled_pull_enabled: bool,
}

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum XubeiRenewalPrefKey {
    SeamlessEnabled,
    AutoEnableAutoSwitch,
    AutoSwitch,
    AutoResetMachine,
    AutoSendContinue,
    /// 0028：定时拉号开关键（config.json: scheduled_pull_enabled）。
    ScheduledPullEnabled,
}

/// 「换号后自动发送」设置（对齐管家 `AutoSendContinueSettingsDialog`）。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct XubeiSendSettings {
    pub auto_text: String,
    pub manual_text: String,
    pub delay_sec: u32,
}

/// 自动/手动发送继续的默认文本（管家 `DEFAULT_AUTO_CONTINUE_TEXT` / `DEFAULT_MANUAL_CONTINUE_TEXT` 取证值）。
pub const XUBEI_SEND_TEXT_DEFAULT: &str = "继续";
/// 自动发送延迟上限（秒）。**0–600 为本程序自定区间**：管家 `MAX_CONTINUE_DELAY_SEC` 的具体数值
/// 在二进制打包常量中，本次取证未取到（见 `docs/implementation/0024-xubei-console-parity.md`）。
pub const XUBEI_SEND_DELAY_MAX: u32 = 600;

fn normalize_send_text(raw: &str) -> String {
    let t = raw.trim();
    if t.is_empty() {
        XUBEI_SEND_TEXT_DEFAULT.to_string()
    } else {
        t.to_string()
    }
}

fn wuxian_dir() -> Result<PathBuf, String> {
    let home = dirs::home_dir().ok_or_else(|| "无法获取用户主目录".to_string())?;
    Ok(home.join(".wuxian-assistant"))
}

fn xubei_config_path() -> Result<PathBuf, String> {
    let home = dirs::home_dir().ok_or_else(|| "无法获取用户主目录".to_string())?;
    Ok(home.join(".cursor-switch-assistant").join("config.json"))
}

fn read_json(path: &Path) -> Option<Value> {
    let raw = fs::read_to_string(path).ok()?;
    serde_json::from_str(&raw).ok()
}

fn write_json_pretty(path: &Path, value: &Value) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("创建目录失败 {}: {}", parent.display(), e))?;
    }
    let body = serde_json::to_string_pretty(value).map_err(|e| e.to_string())?;
    atomic_write::write_string_atomic(path, &body).map_err(|e| format!("写入 {} 失败: {}", path.display(), e))
}

fn pref_bool_enabled_or_auto_switch(pref: &Value) -> Option<bool> {
    pref.get("enabled")
        .and_then(|x| x.as_bool())
        .or_else(|| pref.get("auto_switch").and_then(|x| x.as_bool()))
}

/// 规则5 纯函数：`auto_switch` 判据优先级链（故意不接收 seamless 层）。
///
/// 1. `auto_switch_pref.json`（最高）
/// 2. `~/.cursor-switch-assistant/config.json` 的 `auto_switch`
/// 3. 默认 `true`
///
/// `seamless_state.json` 的 `config.auto_switch` 仅为派生态回显，禁止参与判据。
#[must_use]
pub fn resolve_auto_switch_from_layers(pref: Option<bool>, xubei_config: Option<bool>) -> bool {
    if let Some(v) = pref {
        return v;
    }
    if let Some(v) = xubei_config {
        return v;
    }
    true
}

/// 指定 Cursor 路径的来源（WP-5 / D3）。
///
/// `pick_cursor_path` 把用户选的路径写到 `~/.cursor-switch-assistant/cursor_path.json`，
/// 历史上全仓无读取方，属「写了不读」。本枚举给 UI 一个可追溯的来源标签：
/// `Configured` 表示确实读到了用户指定值，其余表示当前实际生效的是别的东西。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CursorPathSource {
    /// 读自 `cursor_path.json`（用户显式指定）。
    Configured,
    /// 无 `cursor_path.json`，回落到 `UserConfig.cursor_app_path`（全局 Cockpit 配置）。
    GlobalConfig,
    /// 两者都没有。
    None,
}

/// 指定 Cursor 路径：口径与 `pick_cursor_path`（`commands/cursor.rs`）落盘格式保持一致。
///
/// 返回 `(路径, 来源)`。路径原样返回，**不做** exists 过滤：
/// 用户指定的目标可能暂不存在（例如 Cursor 未安装/路径打错），此时必须让 UI 能显示
/// 「已指定但目标不存在」，而不是静默回落假装没配过。
#[must_use]
pub fn resolve_configured_cursor_path_layer() -> (Option<String>, CursorPathSource) {
    let Some(home) = dirs::home_dir() else {
        return (None, CursorPathSource::None);
    };
    let Some(doc) = read_json(&home.join(".cursor-switch-assistant").join("cursor_path.json"))
    else {
        return (None, CursorPathSource::None);
    };
    let Some(raw) = doc
        .get("cursor_path")
        .and_then(|x| x.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
    else {
        return (None, CursorPathSource::None);
    };
    (Some(raw.to_string()), CursorPathSource::Configured)
}

/// 后续解析实际会用的 Cursor 启动路径（WP-5 / D3「生效」证据）：
/// 优先指定路径（存在才算生效），回落 Cockpit 全局 `resolve_cursor_launch_path()`。
#[must_use]
pub fn resolve_effective_cursor_launch_path() -> (Option<String>, CursorPathSource) {
    if let (Some(p), src) = resolve_configured_cursor_path_layer() {
        let candidate = std::path::PathBuf::from(&p);
        // 用户可能选到目录（历史对话允许「Cursor 安装目录」），补 Cursor.exe 再判。
        let exec = if candidate.is_dir() {
            candidate.join("Cursor.exe")
        } else {
            candidate
        };
        if exec.is_file() {
            return (Some(exec.to_string_lossy().to_string()), src);
        }
    }
    match crate::modules::cursor_instance::resolve_cursor_launch_path() {
        Ok(p) => (Some(p.to_string_lossy().to_string()), CursorPathSource::GlobalConfig),
        Err(_) => (None, CursorPathSource::None),
    }
}

/// 规则5 磁盘解析入口 + 来源标签（WP-5 / D2）。
///
/// 返回 `(值, 来源)`。来源用于 UI 与 QA 追溯「这个开关值到底从哪层读来的」，
/// 避免把「默认值」当成「用户真实偏好」展示。不读 seamless 作判据（ADR-0002）。
#[must_use]
pub fn resolve_auto_switch_layer() -> (bool, &'static str) {
    let pref_json = wuxian_dir()
        .ok()
        .and_then(|d| read_json(&d.join("auto_switch_pref.json")));
    if let Some(v) = pref_json.as_ref().and_then(pref_bool_enabled_or_auto_switch) {
        return (v, "auto_switch_pref.json");
    }
    let xubei_json = xubei_config_path().ok().and_then(|p| read_json(&p));
    if let Some(v) = xubei_json
        .as_ref()
        .and_then(|c| c.get("auto_switch").and_then(|x| x.as_bool()))
    {
        return (v, "cursor-switch-assistant/config.json:auto_switch");
    }
    (resolve_auto_switch_from_layers(None, None), "default(优先级链缺省=true)")
}

/// 规则5 磁盘解析入口：单一事实来源 + 优先级链。不读 seamless 作判据。
pub fn resolve_auto_switch_enabled() -> bool {
    resolve_auto_switch_layer().0
}

/// 自动重置机器码：读 `~/.cursor-switch-assistant/config.json:auto_reset_machine`，缺则缺省 true。
#[must_use]
pub fn resolve_auto_reset_machine_layer() -> (bool, &'static str) {
    match xubei_config_path().ok().and_then(|p| read_json(&p)) {
        Some(cfg) => match cfg.get("auto_reset_machine").and_then(|x| x.as_bool()) {
            Some(v) => (v, "config.json:auto_reset_machine"),
            None => (true, "default(config.json 无该键)"),
        },
        None => (true, "default(config.json 不可读)"),
    }
}

/// 换号后自动发送继续：`auto_resume_continue_pref.json` > `config.json:auto_send_continue_after_switch` > true。
#[must_use]
pub fn resolve_auto_send_continue_layer() -> (bool, &'static str) {
    if let Ok(wuxian) = wuxian_dir() {
        if let Some(pref) = read_json(&wuxian.join("auto_resume_continue_pref.json")) {
            if let Some(v) = pref.get("enabled").and_then(|x| x.as_bool()) {
                return (v, "auto_resume_continue_pref.json:enabled");
            }
        }
    }
    if let Some(cfg) = xubei_config_path().ok().and_then(|p| read_json(&p)) {
        if let Some(v) = cfg
            .get("auto_send_continue_after_switch")
            .and_then(|x| x.as_bool())
        {
            return (v, "config.json:auto_send_continue_after_switch");
        }
    }
    (true, "default(无偏好文件)")
}

/// 「自动开启自动换号」：读 `~/.cursor-switch-assistant/config.json:auto_enable_auto_switch`。
///
/// 管家语义：该开关需用户主动勾选才「武装」；缺键/缺文件/不可读一律缺省 **false**
/// （false 时 `arm_auto_switch_after_manual_success` 不会自动打开自动换号）。
#[must_use]
pub fn resolve_auto_enable_auto_switch_layer() -> (bool, &'static str) {
    match xubei_config_path().ok().and_then(|p| read_json(&p)) {
        Some(cfg) => match cfg.get("auto_enable_auto_switch").and_then(|x| x.as_bool()) {
            Some(v) => (v, "config.json:auto_enable_auto_switch"),
            None => (false, "default(config.json 无该键)"),
        },
        None => (false, "default(config.json 不可读)"),
    }
}

pub fn read_xubei_renewal_prefs() -> Result<XubeiRenewalPrefs, String> {
    let wuxian = wuxian_dir()?;
    let seamless = read_json(&wuxian.join("seamless_state.json"));

    let seamless_enabled = seamless
        .as_ref()
        .and_then(|v| v.get("config"))
        .and_then(|c| c.get("enabled"))
        .and_then(|x| x.as_bool())
        .unwrap_or(false);

    // 规则5：auto_switch 判据走 resolve_*；seamless 仅用于 seamless_enabled 等其它字段。
    let (auto_switch, _src) = resolve_auto_switch_layer();
    let (auto_enable_auto_switch, _src) = resolve_auto_enable_auto_switch_layer();
    let (auto_reset_machine, _src) = resolve_auto_reset_machine_layer();
    let (auto_send_continue, _src) = resolve_auto_send_continue_layer();

    // 0041：云端定时拉号已停用。保留磁盘字段仅为旧版本兼容，但不再把它当作执行开关。
    let scheduled_pull_enabled = false;

    Ok(XubeiRenewalPrefs {
        seamless_enabled,
        auto_enable_auto_switch,
        auto_switch,
        auto_reset_machine,
        auto_send_continue,
        scheduled_pull_enabled,
    })
}

/// 0041：定时云端拉号永久关闭；保留函数仅兼容旧调用方。
#[must_use]
pub fn scheduled_pull_should_trigger(_enabled: bool) -> bool {
    false
}

/// 读取「换号后自动发送」设置：文本缺失/空白回落默认「继续」，延迟缺失/类型不对/负数回落 0，
/// **且读侧把延迟夹到 `0..=XUBEI_SEND_DELAY_MAX`**。
///
/// 注意与保存侧的分工：`save_xubei_send_settings` 对越界是「拒绝并返回 Err、不静默夹取」；
/// 这里夹取是**对 config.json 被外部手改的防御性上限**。该值会参与
/// `resume_available_at_ms = now + delay*1000`，外部写入极大值会导致长时间不下发。
pub fn read_xubei_send_settings() -> XubeiSendSettings {
    let cfg = xubei_config_path().ok().and_then(|p| read_json(&p));
    let read_text = |key: &str| {
        cfg.as_ref()
            .and_then(|c| c.get(key))
            .and_then(|x| x.as_str())
            .map(normalize_send_text)
            .unwrap_or_else(|| XUBEI_SEND_TEXT_DEFAULT.to_string())
    };
    let auto_text = read_text("auto_send_continue_text");
    let manual_text = read_text("manual_send_continue_text");
    let raw_delay = cfg
        .as_ref()
        .and_then(|c| c.get("auto_send_continue_delay_sec"))
        .and_then(|x| x.as_i64())
        .filter(|v| *v >= 0)
        .map(|v| v as u32)
        .unwrap_or(0);
    let delay_sec = raw_delay.min(XUBEI_SEND_DELAY_MAX);
    XubeiSendSettings {
        auto_text,
        manual_text,
        delay_sec,
    }
}

/// 保存「换号后自动发送」设置。延迟 > `XUBEI_SEND_DELAY_MAX` 直接返回 Err（不静默夹取）；
/// 文本空白回落默认「继续」；写三键后返回重读值。
pub fn save_xubei_send_settings(
    auto_text: &str,
    manual_text: &str,
    delay_sec: u32,
) -> Result<XubeiSendSettings, String> {
    if delay_sec > XUBEI_SEND_DELAY_MAX {
        return Err(format!(
            "自动发送延迟必须在 0–{XUBEI_SEND_DELAY_MAX} 秒之间，收到 {delay_sec}"
        ));
    }
    let auto = normalize_send_text(auto_text);
    let manual = normalize_send_text(manual_text);
    merge_xubei_config(|cfg| {
        cfg.insert("auto_send_continue_text".to_string(), json!(auto));
        cfg.insert("manual_send_continue_text".to_string(), json!(manual));
        cfg.insert("auto_send_continue_delay_sec".to_string(), json!(delay_sec));
    })?;
    Ok(read_xubei_send_settings())
}

fn merge_xubei_config<F>(mutator: F) -> Result<(), String>
where
    F: FnOnce(&mut Map<String, Value>),
{
    let path = xubei_config_path()?;
    let mut root = read_json(&path).unwrap_or_else(|| json!({}));
    let obj = root
        .as_object_mut()
        .ok_or_else(|| "config.json 不是对象".to_string())?;
    mutator(obj);
    write_json_pretty(&path, &root)
}

fn merge_seamless_config(enabled: Option<bool>, auto_switch: Option<bool>) -> Result<(), String> {
    let path = wuxian_dir()?.join("seamless_state.json");
    let mut root = read_json(&path).unwrap_or_else(|| json!({}));
    let obj = root.as_object_mut().ok_or_else(|| "seamless_state 不是对象".to_string())?;
    let config = obj
        .entry("config")
        .or_insert_with(|| json!({}));
    let cfg_obj = config
        .as_object_mut()
        .ok_or_else(|| "seamless_state.config 不是对象".to_string())?;
    if let Some(v) = enabled {
        cfg_obj.insert("enabled".to_string(), json!(v));
    }
    if let Some(v) = auto_switch {
        cfg_obj.insert("auto_switch".to_string(), json!(v));
    }
    write_json_pretty(&path, &root)
}

/// 模块一总闸（病根4）：任何非用户点击来源的 `auto_switch=false` 写入一律拦截并记日志。
///
/// 唯一合法的关闭来源 = 用户在续杯页/设置页的显式操作（`source` = `"user"`）。
/// 若来源不是用户且目标值 = `false`，则拦截本次写入（返回 `false`，调用方应丢弃该值），
/// 保留用户原有偏好，并写一条 warn 审计日志（含来源标签，便于事后 grep「偷关」）。
/// 注意：本函数只负责「判定 + 记日志」，不碰磁盘；落盘由调用方按返回值决定是否继续。
#[must_use]
pub fn guard_against_stealth_off(key: XubeiRenewalPrefKey, value: bool, source: &str) -> bool {
    if matches!(key, XubeiRenewalPrefKey::AutoSwitch) && !value && source != "user" {
        crate::modules::logger::log_warn(&format!(
            "[偷关防御][拦截] 非用户来源请求关闭 auto_switch，已忽略。source={source}, 新值=false, 保留用户既有偏好"
        ));
        return false;
    }
    true
}

pub fn set_xubei_renewal_pref(key: XubeiRenewalPrefKey, value: bool) -> Result<XubeiRenewalPrefs, String> {
    set_xubei_renewal_pref_with_source(key, value, "user")
}

/// 带来源标签的写入入口。用户显式操作传 `"user"`；任何非用户调用方必须经此并传入真实来源，
/// 以便总闸拦截偷关。返回 Err 表示本次写入被总闸拦截，未改任何磁盘文件。
pub fn set_xubei_renewal_pref_with_source(
    key: XubeiRenewalPrefKey,
    value: bool,
    source: &str,
) -> Result<XubeiRenewalPrefs, String> {
    if !guard_against_stealth_off(key, value, source) {
        return Err(format!(
            "auto_switch 关闭被总闸拦截：非用户来源({}) 不得关闭自动换号",
            source
        ));
    }
    match key {
        XubeiRenewalPrefKey::SeamlessEnabled => {
            merge_seamless_config(Some(value), None)?;
        }
        XubeiRenewalPrefKey::AutoEnableAutoSwitch => {
            // 注意：本键不套用 guard_against_stealth_off —— 该总闸只管 AutoSwitch。
            merge_xubei_config(|cfg| {
                cfg.insert("auto_enable_auto_switch".to_string(), json!(value));
            })?;
        }
        XubeiRenewalPrefKey::AutoSwitch => {
            let pref_path = wuxian_dir()?.join("auto_switch_pref.json");
            write_json_pretty(&pref_path, &json!({ "enabled": value }))?;
            merge_seamless_config(None, Some(value))?;
            merge_xubei_config(|cfg| {
                cfg.insert("auto_switch".to_string(), json!(value));
            })?;
        }
        XubeiRenewalPrefKey::AutoResetMachine => {
            merge_xubei_config(|cfg| {
                cfg.insert("auto_reset_machine".to_string(), json!(value));
            })?;
        }
        XubeiRenewalPrefKey::AutoSendContinue => {
            let pref_path = wuxian_dir()?.join("auto_resume_continue_pref.json");
            write_json_pretty(&pref_path, &json!({ "enabled": value }))?;
            merge_xubei_config(|cfg| {
                cfg.insert("auto_send_continue_after_switch".to_string(), json!(value));
            })?;
        }
        XubeiRenewalPrefKey::ScheduledPullEnabled => {
            if value {
                return Err("定时云端拉号已停用；请使用手动“拉号”按钮".to_string());
            }
            merge_xubei_config(|cfg| {
                cfg.insert("scheduled_pull_enabled".to_string(), json!(false));
            })?;
        }
    }
    read_xubei_renewal_prefs()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn read_prefs_does_not_panic_without_files() {
        let _ = read_xubei_renewal_prefs();
    }

    #[test]
    fn write_auto_reset_machine_roundtrip() {
        let before = read_xubei_renewal_prefs().expect("read before");
        let flipped = !before.auto_reset_machine;
        let after = set_xubei_renewal_pref(XubeiRenewalPrefKey::AutoResetMachine, flipped)
            .expect("write flip");
        assert_eq!(after.auto_reset_machine, flipped);
        let restored = set_xubei_renewal_pref(
            XubeiRenewalPrefKey::AutoResetMachine,
            before.auto_reset_machine,
        )
        .expect("restore");
        assert_eq!(restored.auto_reset_machine, before.auto_reset_machine);
    }

    #[test]
    fn write_auto_enable_auto_switch_roundtrip() {
        let before = read_xubei_renewal_prefs().expect("read before");
        let flipped = !before.auto_enable_auto_switch;
        let after = set_xubei_renewal_pref(XubeiRenewalPrefKey::AutoEnableAutoSwitch, flipped)
            .expect("write flip");
        assert_eq!(after.auto_enable_auto_switch, flipped);
        let restored = set_xubei_renewal_pref(
            XubeiRenewalPrefKey::AutoEnableAutoSwitch,
            before.auto_enable_auto_switch,
        )
        .expect("restore");
        assert_eq!(restored.auto_enable_auto_switch, before.auto_enable_auto_switch);
    }

    #[test]
    fn scheduled_pull_is_fail_closed() {
        let pre = read_xubei_renewal_prefs().expect("read prefs");
        assert!(!pre.scheduled_pull_enabled, "定时拉号必须关闭");

        assert!(set_xubei_renewal_pref(XubeiRenewalPrefKey::ScheduledPullEnabled, true).is_err());
        let reread = read_xubei_renewal_prefs().expect("reread");
        assert!(!reread.scheduled_pull_enabled, "重启读回必须仍为关闭");

        // 还原现场，避免污染本机 config.json
        let restored = set_xubei_renewal_pref(XubeiRenewalPrefKey::ScheduledPullEnabled, false)
            .expect("restore off");
        assert!(!restored.scheduled_pull_enabled, "还原后必须 false");
    }

    #[test]
    fn scheduled_pull_should_trigger_pure() {
        // 0041：即使旧调用方传入 true，也不得触发云端请求。
        assert!(!scheduled_pull_should_trigger(true), "旧开关不得触发");
        assert!(!scheduled_pull_should_trigger(false), "disabled 必须不触发");
    }

    #[test]
    fn auto_enable_auto_switch_layer_reports_source() {
        let (v, src) = resolve_auto_enable_auto_switch_layer();
        let _ = v;
        assert!(!src.is_empty(), "auto_enable_auto_switch 必须报告来源");
    }

    #[test]
    fn send_settings_roundtrip_and_delay_out_of_range_rejected() {
        let before = read_xubei_send_settings();
        let saved = save_xubei_send_settings("自动文本", "手动文本", 42).expect("save ok");
        assert_eq!(saved.auto_text, "自动文本");
        assert_eq!(saved.manual_text, "手动文本");
        assert_eq!(saved.delay_sec, 42);
        // 重读一致
        let reread = read_xubei_send_settings();
        assert_eq!(reread.auto_text, "自动文本");
        assert_eq!(reread.manual_text, "手动文本");
        assert_eq!(reread.delay_sec, 42);
        // 空白文本回落默认
        let defaulted = save_xubei_send_settings("   ", "", 0).expect("save blank ok");
        assert_eq!(defaulted.auto_text, XUBEI_SEND_TEXT_DEFAULT);
        assert_eq!(defaulted.manual_text, XUBEI_SEND_TEXT_DEFAULT);
        assert_eq!(defaulted.delay_sec, 0);
        // 越界拒绝（不静默夹取）
        let err = save_xubei_send_settings("a", "b", XUBEI_SEND_DELAY_MAX + 1)
            .expect_err("delay over max must Err");
        assert!(err.contains("0–600"), "错误文案须含合法区间: {err}");
        // 还原
        let _ = save_xubei_send_settings(&before.auto_text, &before.manual_text, before.delay_sec);
    }

    #[test]
    fn stealth_off_guard_blocks_non_user_false() {
        assert!(
            !guard_against_stealth_off(XubeiRenewalPrefKey::AutoSwitch, false, "hot_path"),
            "non-user false must be blocked"
        );
        assert!(
            !guard_against_stealth_off(XubeiRenewalPrefKey::AutoSwitch, false, "fo_sync"),
            "fo_sync false must be blocked"
        );
        assert!(
            guard_against_stealth_off(XubeiRenewalPrefKey::AutoSwitch, false, "user"),
            "explicit user may turn off"
        );
        assert!(
            guard_against_stealth_off(XubeiRenewalPrefKey::AutoSwitch, true, "hot_path"),
            "non-user true is allowed"
        );
    }

    #[test]
    fn set_auto_switch_false_from_non_user_is_rejected() {
        let before = read_xubei_renewal_prefs().expect("read before");
        let err = set_xubei_renewal_pref_with_source(
            XubeiRenewalPrefKey::AutoSwitch,
            false,
            "unit_test_stealth",
        )
        .expect_err("stealth false must Err");
        assert!(
            err.contains("总闸拦截") || err.contains("不得关闭"),
            "unexpected err: {err}"
        );
        let after = read_xubei_renewal_prefs().expect("read after");
        assert_eq!(
            after.auto_switch, before.auto_switch,
            "rejected write must not change disk pref"
        );
    }

    #[test]
    fn rule5_priority_pref_beats_config_and_ignores_seamless_layer() {
        // seamless 故意不在参数里：即使磁盘 seamless=false，判据函数也无法吃到它。
        assert_eq!(resolve_auto_switch_from_layers(Some(true), Some(false)), true);
        assert_eq!(resolve_auto_switch_from_layers(Some(false), Some(true)), false);
        assert_eq!(resolve_auto_switch_from_layers(None, Some(false)), false);
        assert_eq!(resolve_auto_switch_from_layers(None, Some(true)), true);
        assert_eq!(resolve_auto_switch_from_layers(None, None), true);
    }

    // ---- WP-5 / D2：开关值必须带可读来源，不许用「默认值」冒充「用户偏好」 ----

    #[test]
    fn wp5_toggle_source_labels_are_reported() {
        let (v, src) = resolve_auto_switch_layer();
        // 本机构造下只断言「有值 + 来源非空」，不断言具体来源（依赖真实磁盘）。
        let _ = v;
        assert!(!src.is_empty(), "auto_switch 必须报告来源");

        let (_, m_src) = resolve_auto_reset_machine_layer();
        assert!(!m_src.is_empty(), "auto_reset_machine 必须报告来源");

        let (_, c_src) = resolve_auto_send_continue_layer();
        assert!(!c_src.is_empty(), "auto_send_continue 必须报告来源");
    }

    #[test]
    fn wp5_auto_switch_layer_matches_resolve_enabled() {
        // 来源标签版与布尔版必须一致，否则 UI 展示值与实际判据值会分叉。
        assert_eq!(resolve_auto_switch_layer().0, resolve_auto_switch_enabled());
    }

    // ---- WP-5 / D3：指定 Cursor 路径必须有读取方 ----

    #[test]
    fn wp5_cursor_path_layer_returns_source() {
        let (path, src) = resolve_configured_cursor_path_layer();
        match src {
            CursorPathSource::Configured => {
                assert!(path.is_some(), "Configured 必须带路径");
                assert!(!path.unwrap_or_default().trim().is_empty());
            }
            CursorPathSource::None => assert!(path.is_none(), "None 不得带路径"),
            CursorPathSource::GlobalConfig => {
                unreachable!("本函数不产生 GlobalConfig")
            }
        }
    }

    #[test]
    fn wp5_effective_cursor_path_never_reports_none_with_path() {
        let (path, src) = resolve_effective_cursor_launch_path();
        if path.is_some() {
            assert!(
                matches!(src, CursorPathSource::Configured | CursorPathSource::GlobalConfig),
                "有路径就必须有来源"
            );
        }
    }

    /// WP-5 P1 返工：指定路径现在真的纳入 `cursor_instance::resolve_cursor_launch_path()`
    /// 的优先级链。三条用例覆盖「未指定→回落 / 指定但不存在→回落 / 指定且存在→生效」。
    ///
    /// 说明：前两条在当前机器上可直接跑（无 cursor_path.json 或指向不存在的文件），
    /// 第三条需要在临时目录造一个文件名含 "cursor" 的可执行文件来验证覆盖生效。
    #[test]
    fn wp5_p1_pinned_path_enters_resolution_chain() {
        use crate::modules::cursor_instance;

        let (pinned, src) = resolve_configured_cursor_path_layer();
        let global = cursor_instance::resolve_cursor_launch_path().ok();

        match src {
            CursorPathSource::None => {
                // 未指定：解析结果必须来自全局 config，二者一致 → 回落语义未变。
                assert!(pinned.is_none());
                let (effective, eff_src) = resolve_effective_cursor_launch_path();
                assert_eq!(
                    eff_src,
                    CursorPathSource::GlobalConfig,
                    "未指定时必须回落全局配置"
                );
                assert_eq!(
                    effective,
                    global.map(|p| p.to_string_lossy().to_string()),
                    "未指定时生效路径必须等于全局解析结果"
                );
            }
            CursorPathSource::Configured => {
                let raw = pinned.as_deref().unwrap_or_default();
                let candidate = std::path::Path::new(raw);
                let exec = if candidate.is_dir() {
                    candidate.join("Cursor.exe")
                } else {
                    candidate.to_path_buf()
                };
                if exec.is_file() && cursor_path_looks_like_cursor(&exec) {
                    // 指定且存在且像 Cursor：必须真的生效（覆盖全局）。
                    assert_eq!(
                        global.as_deref(),
                        Some(exec.as_path()),
                        "指定路径存在时必须覆盖全局解析结果"
                    );
                } else {
                    // 指定但文件不存在 / 是目录 / 不像 Cursor：必须回落全局。
                    let (effective, eff_src) = resolve_effective_cursor_launch_path();
                    assert_eq!(eff_src, CursorPathSource::GlobalConfig, "目标不可用时必须回落");
                    assert_ne!(
                        effective.as_deref(),
                        Some(exec.to_string_lossy().as_ref()),
                        "不可用的指定路径不得成为生效路径"
                    );
                }
            }
            CursorPathSource::GlobalConfig => unreachable!("本函数不产生 GlobalConfig"),
        }
    }

    /// 造一个临时的「像 Cursor」可执行文件，验证指定路径确实能覆盖全局解析（第三条用例）。
    #[test]
    fn wp5_p1_pinned_existing_file_overrides_global() {
        use crate::modules::cursor_instance;

        let Some(home) = dirs::home_dir() else {
            return; // 无主目录：环境不具备，跳过而非伪造通过
        };
        let cfg_dir = home.join(".cursor-switch-assistant");
        let cfg_path = cfg_dir.join("cursor_path.json");
        let existed_before = cfg_path.exists();
        let backup = if existed_before {
            fs::read_to_string(&cfg_path).ok()
        } else {
            None
        };

        // 临时目录里造一个文件名含 cursor 的假可执行文件
        let tmp = std::env::temp_dir().join(format!("cockpit-wp5-{}", std::process::id()));
        let _ = fs::create_dir_all(&tmp);
        let fake = tmp.join("Cursor.exe");
        let _ = fs::write(&fake, b"not a real exe");
        assert!(fake.is_file(), "测试前置失败：无法在临时目录造桩文件，环境不具备");

        let _ = fs::create_dir_all(&cfg_dir);
        let doc = serde_json::json!({ "cursor_path": fake.to_string_lossy() });
        // 写不进就 panic：否则下面的断言会被静默跳过，变成「假通过」。
        crate::modules::atomic_write::write_string_atomic(
            &cfg_path,
            &serde_json::to_string_pretty(&doc).unwrap_or_default(),
        )
        .expect("测试前置失败：无法写入 cursor_path.json");

        let result = Some((
            cursor_instance::resolve_cursor_launch_path().ok(),
            resolve_effective_cursor_launch_path(),
        ));

        // 还原现场：优先恢复原文件，原本没有就删除测试文件
        match backup {
            Some(text) => {
                let _ = crate::modules::atomic_write::write_string_atomic(&cfg_path, &text);
            }
            None => {
                let _ = fs::remove_file(&cfg_path);
            }
        }
        let _ = fs::remove_file(&fake);
        let _ = fs::remove_dir(&tmp);

        let (resolved, (effective, eff_src)) =
            result.expect("测试前置失败：未取到解析结果");
        let fake_str = fake.to_string_lossy().to_string();
        assert_eq!(eff_src, CursorPathSource::Configured, "来源必须标为指定");
        assert_eq!(
            resolved.as_deref().map(|p| p.to_string_lossy().to_string()),
            Some(fake_str.clone()),
            "指定且存在时必须覆盖全局解析"
        );
        assert_eq!(
            effective,
            Some(fake_str),
            "生效路径必须等于指定路径"
        );
    }

    /// 与 `cursor_instance::path_looks_like_cursor` 同口径的本地判定（该函数是私有的）。
    fn cursor_path_looks_like_cursor(path: &std::path::Path) -> bool {
        path.to_string_lossy().to_lowercase().contains("cursor")
    }
}
