//! 续杯管家自动换号主动驱动（切片 0010 模块二）。
//!
//! 与默认页 `commands::cursor_instance::spawn_runtime_auto_switch` **分账**：
//! - 本驱动只读 `xubei_renewal_prefs::resolve_auto_switch_enabled()`（续杯 pref 优先级链）
//! - **不**读取、不写入 `config.auto_switch_enabled`
//! - 触发路径使用本地 Cockpit 账号池，不调用云端租号 switch
//! - **不**改默认实例 `bind_account_id`
//!
//! 详见 `docs/adr/0003-xubei-auto-switch-driver.md`。

use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::Serialize;
use serde_json::json;
use tauri::Emitter;

use crate::modules::{cursor_account, logger, xubei_renewal_prefs};

/// 对齐原版 `quota_monitor_sec` 量级。
pub const TICK_SECS: u64 = 7;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    Disabled,
    Idle,
    Checking,
    Switching,
    Success,
    Failed,
}

impl Phase {
    pub fn as_str(self) -> &'static str {
        match self {
            Phase::Disabled => "disabled",
            Phase::Idle => "idle",
            Phase::Checking => "checking",
            Phase::Switching => "switching",
            Phase::Success => "success",
            Phase::Failed => "failed",
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DriverSnapshot {
    pub phase: String,
    pub last_result: Option<String>,
    pub last_error: Option<String>,
    pub last_email_before: Option<String>,
    pub last_email_after: Option<String>,
    pub usage_percent: Option<i32>,
    pub should_switch: bool,
    /// 续杯 pref 是否开启（与默认页开关无关）。
    pub driver_active: bool,
    pub updated_at_ms: u64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageCheckResult {
    pub should_switch: bool,
    pub quota_full: bool,
    pub usage_full: bool,
    pub percent: Option<i32>,
    pub status: String,
    pub email: Option<String>,
    pub account_id: Option<String>,
    pub reason: Option<String>,
}

impl UsageCheckResult {
    pub fn to_api_json(&self) -> serde_json::Value {
        json!({
            "should_switch": self.should_switch,
            "quota_full": self.quota_full,
            "usage_full": self.usage_full,
            "percent": self.percent,
            "status": self.status,
            "email": self.email,
            "account_id": self.account_id,
            "reason": self.reason,
        })
    }
}

/// Return the stable response used when the renewal auto-switch preference is
/// disabled. This is side-effect free: callers must not read quota data or
/// refresh an account while the feature is off.
pub fn disabled_usage_check() -> UsageCheckResult {
    UsageCheckResult {
        should_switch: false,
        quota_full: false,
        usage_full: false,
        percent: None,
        status: "disabled".to_string(),
        email: None,
        account_id: None,
        reason: Some("auto_switch disabled by pref".to_string()),
    }
}

#[derive(Debug, Clone)]
struct InnerState {
    phase: Phase,
    last_result: Option<String>,
    last_error: Option<String>,
    last_email_before: Option<String>,
    last_email_after: Option<String>,
    usage_percent: Option<i32>,
    should_switch: bool,
    updated_at: Instant,
}

impl Default for InnerState {
    fn default() -> Self {
        Self {
            phase: Phase::Idle,
            last_result: None,
            last_error: None,
            last_email_before: None,
            last_email_after: None,
            usage_percent: None,
            should_switch: false,
            updated_at: Instant::now(),
        }
    }
}

fn state() -> &'static Mutex<InnerState> {
    static STATE: OnceLock<Mutex<InnerState>> = OnceLock::new();
    STATE.get_or_init(|| Mutex::new(InnerState::default()))
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn set_phase(phase: Phase) {
    if let Ok(mut g) = state().lock() {
        g.phase = phase;
        g.updated_at = Instant::now();
    }
}

fn patch_usage(percent: Option<i32>, should_switch: bool) {
    if let Ok(mut g) = state().lock() {
        g.usage_percent = percent;
        g.should_switch = should_switch;
        g.updated_at = Instant::now();
    }
}

fn record_outcome(
    phase: Phase,
    before: Option<String>,
    after: Option<String>,
    result: impl Into<String>,
    error: Option<String>,
) {
    if let Ok(mut g) = state().lock() {
        g.phase = phase;
        g.last_email_before = before;
        g.last_email_after = after;
        g.last_result = Some(result.into());
        g.last_error = error;
        g.updated_at = Instant::now();
    }
}

/// 供 UI / `collect_renewal_console_status` 读取。
pub fn snapshot() -> DriverSnapshot {
    let pref_on = xubei_renewal_prefs::resolve_auto_switch_enabled();
    let guard = state().lock().ok();
    let (phase, last_result, last_error, before, after, percent, should_switch) =
        if let Some(g) = guard.as_ref() {
            (
                g.phase,
                g.last_result.clone(),
                g.last_error.clone(),
                g.last_email_before.clone(),
                g.last_email_after.clone(),
                g.usage_percent,
                g.should_switch,
            )
        } else {
            (Phase::Idle, None, None, None, None, None, false)
        };
    let phase = if !pref_on { Phase::Disabled } else { phase };
    DriverSnapshot {
        phase: phase.as_str().to_string(),
        last_result,
        last_error,
        last_email_before: before,
        last_email_after: after,
        usage_percent: percent,
        should_switch,
        driver_active: pref_on,
        updated_at_ms: now_ms(),
    }
}

fn wx_ratelimit_flag_active() -> bool {
    let Some(home) = dirs::home_dir() else {
        return false;
    };
    let flag = home
        .join("AppData")
        .join("Roaming")
        .join("Cursor")
        .join("wx_ratelimit.flag");
    if !flag.is_file() {
        return false;
    }
    let Ok(meta) = std::fs::metadata(&flag) else {
        return false;
    };
    let Ok(modified) = meta.modified() else {
        return false;
    };
    modified.elapsed().unwrap_or(Duration::from_secs(999)) < Duration::from_secs(120)
}

/// 真实额度判定（供 `/api/check-usage` 与驱动 tick 共用）。
///
/// **不**读取 `config.auto_switch_enabled`；是否执行换号由调用方看续杯 pref。
/// 阈值数字复用 `auto_switch_threshold`（仅数值），**不**套用默认页 `selected_accounts` 范围。
pub fn evaluate_usage_check() -> UsageCheckResult {
    // Keep the gate inside the evaluator as well as at the HTTP boundary so
    // direct callers cannot accidentally perform a quota check while disabled.
    if !xubei_renewal_prefs::resolve_auto_switch_enabled() {
        return disabled_usage_check();
    }

    if wx_ratelimit_flag_active() {
        let email = cursor_account::read_wuxian_get_token_email().ok().flatten();
        let account_id = email
            .as_deref()
            .and_then(cursor_account::find_account_id_by_email);
        let percent = account_id
            .as_deref()
            .and_then(cursor_account::load_account)
            .and_then(|acc| cursor_account::cursor_overview_remaining_percent(&acc));
        return UsageCheckResult {
            should_switch: true,
            quota_full: percent.is_some_and(|p| p <= 0),
            usage_full: percent.is_some_and(|p| p <= 0),
            percent,
            status: "rate_limited".to_string(),
            email,
            account_id,
            reason: Some("wx_ratelimit.flag active".to_string()),
        };
    }

    let email = match cursor_account::read_wuxian_get_token_email() {
        Ok(Some(e)) if !e.trim().is_empty() => e,
        Ok(Some(_)) | Ok(None) => {
            return UsageCheckResult {
                should_switch: false,
                quota_full: false,
                usage_full: false,
                percent: None,
                status: "no_email".to_string(),
                email: None,
                account_id: None,
                reason: Some("get-token email empty".to_string()),
            };
        }
        Err(err) => {
            return UsageCheckResult {
                should_switch: false,
                quota_full: false,
                usage_full: false,
                percent: None,
                status: "get_token_unreachable".to_string(),
                email: None,
                account_id: None,
                reason: Some(err),
            };
        }
    };

    let Some(account_id) = cursor_account::find_account_id_by_email(&email) else {
        return UsageCheckResult {
            should_switch: false,
            quota_full: false,
            usage_full: false,
            percent: None,
            status: "no_account".to_string(),
            email: Some(email),
            account_id: None,
            reason: Some("current email not in cockpit pool".to_string()),
        };
    };

    let Some(account) = cursor_account::load_account(&account_id) else {
        return UsageCheckResult {
            should_switch: false,
            quota_full: false,
            usage_full: false,
            percent: None,
            status: "no_account".to_string(),
            email: Some(email),
            account_id: Some(account_id),
            reason: Some("account id missing on disk".to_string()),
        };
    };

    if account
        .chat_probe
        .as_ref()
        .is_some_and(|p| p.outcome == "rate_limited")
    {
        let percent = cursor_account::cursor_overview_remaining_percent(&account);
        return UsageCheckResult {
            should_switch: true,
            quota_full: percent.is_some_and(|p| p <= 0),
            usage_full: percent.is_some_and(|p| p <= 0),
            percent,
            status: "chat_rate_limited".to_string(),
            email: Some(email),
            account_id: Some(account_id),
            reason: Some("chat_probe rate_limited".to_string()),
        };
    }

    let threshold = crate::modules::config::get_user_config()
        .auto_switch_threshold
        .clamp(0, 100);
    let percent = cursor_account::cursor_overview_remaining_percent(&account);
    let quota_full = percent.is_some_and(|p| p <= 0);
    let usage_full = quota_full;

    let (should_switch, status, reason) = match percent {
        Some(remaining) if remaining <= threshold => (
            true,
            if remaining <= 0 {
                "quota_exhausted".to_string()
            } else {
                "quota_low".to_string()
            },
            Some(format!(
                "remaining={} <= threshold={}",
                remaining, threshold
            )),
        ),
        None if cursor_account::has_quota_query_failed(&account) => (
            true,
            "quota_query_failed".to_string(),
            Some("quota query failed".to_string()),
        ),
        None if !cursor_account::has_effective_plan_budget(&account) => (
            true,
            "no_plan_budget".to_string(),
            Some("no effective plan budget".to_string()),
        ),
        Some(_) => (
            false,
            "ok".to_string(),
            Some("threshold not met".to_string()),
        ),
        None => (
            false,
            "percent_unknown".to_string(),
            Some("remaining percent unavailable".to_string()),
        ),
    };

    UsageCheckResult {
        should_switch,
        quota_full,
        usage_full,
        percent,
        status,
        email: Some(email),
        account_id: Some(account_id),
        reason,
    }
}

/// 启动后续杯专用 tick；不得削弱默认页 tick。
pub fn spawn(app: tauri::AppHandle) {
    logger::log_info(
        "[XubeiAutoSwitch] driver spawned (renewal-only; ignores config.auto_switch_enabled)",
    );
    tauri::async_runtime::spawn(async move {
        loop {
            tick(&app).await;
            tokio::time::sleep(Duration::from_secs(TICK_SECS)).await;
        }
    });
}

async fn tick(app: &tauri::AppHandle) {
    // 分账：只看续杯 pref，绝不看默认页开关。
    if !xubei_renewal_prefs::resolve_auto_switch_enabled() {
        set_phase(Phase::Disabled);
        return;
    }

    set_phase(Phase::Checking);

    // 额度刷新：仅刷新续杯当前号；失败仍用磁盘缓存判定。
    let account_id_for_refresh = tokio::task::spawn_blocking(|| evaluate_usage_check().account_id)
        .await
        .ok()
        .flatten();

    if let Some(id) = account_id_for_refresh {
        let refresh_result = tokio::time::timeout(
            Duration::from_secs(8),
            cursor_account::refresh_account_fast_async(&id),
        )
        .await;
        match refresh_result {
            Ok(Ok(_)) => {}
            Ok(Err(err)) => logger::log_warn(&format!(
                "[XubeiAutoSwitch] 额度刷新失败，仍用磁盘缓存: id={}, err={}",
                id, err
            )),
            Err(_) => logger::log_warn(&format!(
                "[XubeiAutoSwitch] 额度刷新超时(8s)，仍用磁盘缓存: id={}",
                id
            )),
        }
    }

    let decision = match tokio::task::spawn_blocking(evaluate_usage_check).await {
        Ok(v) => v,
        Err(err) => {
            logger::log_warn(&format!("[XubeiAutoSwitch] evaluate join error: {err}"));
            set_phase(Phase::Failed);
            return;
        }
    };
    patch_usage(decision.percent, decision.should_switch);

    if !decision.should_switch {
        set_phase(Phase::Idle);
        logger::log_info(&format!(
            "[XubeiAutoSwitch] skip: status={}, percent={:?}, email={:?}, reason={:?}",
            decision.status, decision.percent, decision.email, decision.reason
        ));
        return;
    }

    let before = decision.email.clone();
    set_phase(Phase::Switching);
    logger::log_info(&format!(
        "[XubeiAutoSwitch] triggering seamless switch: from={:?}, status={}, percent={:?}",
        before, decision.status, decision.percent
    ));

    // 自动换号只从本地池选择并等待真实 Cursor 应用完成；不调用云端租号接口。
    let switch_result = cursor_account::local_pool_switch_from_wuxian_state_async().await;

    match switch_result {
        Ok(email_after) => {
            record_outcome(
                Phase::Success,
                before.clone(),
                Some(email_after.clone()),
                format!("auto_switch_ok:{email_after}"),
                None,
            );
            logger::log_info(&format!(
                "[XubeiAutoSwitch] success: from={:?}, to={}",
                before, email_after
            ));
            let _ = app.emit("accounts:refresh", json!({ "source": "xubei-auto-switch" }));
        }
        Err(err) => {
            record_outcome(
                Phase::Failed,
                before.clone(),
                None,
                "auto_switch_fail".to_string(),
                Some(err.clone()),
            );
            logger::log_warn(&format!(
                "[XubeiAutoSwitch] failed: from={:?}, err={}",
                before, err
            ));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn usage_api_json_includes_real_fields_not_noop() {
        let sample = UsageCheckResult {
            should_switch: true,
            quota_full: true,
            usage_full: true,
            percent: Some(0),
            status: "quota_exhausted".to_string(),
            email: Some("a@b.c".to_string()),
            account_id: Some("id1".to_string()),
            reason: Some("remaining=0".to_string()),
        };
        let v = sample.to_api_json();
        assert_eq!(v["status"], "quota_exhausted");
        assert_eq!(v["percent"], 0);
        assert_ne!(v["status"], "noop");
        assert_eq!(v["should_switch"], true);
    }

    #[test]
    fn disabled_usage_check_has_no_switch_signal() {
        let v = disabled_usage_check().to_api_json();
        assert_eq!(v["status"], "disabled");
        assert_eq!(v["should_switch"], false);
        assert_eq!(v["quota_full"], false);
        assert_eq!(v["usage_full"], false);
        assert_eq!(v["percent"], serde_json::Value::Null);
    }

    #[test]
    fn phase_strings_cover_observability_vocab() {
        assert_eq!(Phase::Switching.as_str(), "switching");
        assert_eq!(Phase::Success.as_str(), "success");
        assert_eq!(Phase::Failed.as_str(), "failed");
    }

    #[test]
    fn driver_phase_strings_are_stable() {
        assert_eq!(Phase::Idle.as_str(), "idle");
        assert_eq!(Phase::Checking.as_str(), "checking");
    }
}
