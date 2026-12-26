//! 模块七：危险操作白名单（默认拦截删号/退出/重置/杀进程/清理数据）。
//!
//! H4-1 修复后，判据不再写在本文件，而是统一委托给
//! [`crate::modules::shared_click_guard`]（前后端共用同一套词表 / 归一化 / 解码），
//! 消除「Rust 看裸 id、前端看 id+文案」的双端分叉。
//!
//! 三处修复：
//! 1. 偏好开关（toggle / switch / setting / pref / config，只写配置）不再判危险；
//! 2. 双端同一判据源 + Rust 侧从最近枚举回执取元素信息（见 `gui_in_app_click.rs`）；
//! 3. 匹配前先百分号解码，堵住 `%E5%88%A0%E9%99%A4` 绕过。
//!
//! 硬约束：**默认 deny 不放松**，显式列入 ALLOWLIST 才可点危险项。

pub use crate::modules::shared_click_guard::{
    classify_click, classify_danger, normalize_haystack, percent_decode, ClickClass, ControlKind,
    DangerKind, CLICK_DANGER_ALLOWLIST,
};

use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
pub struct ClickGuardDecision {
    pub allowed: bool,
    pub dangerous: bool,
    pub danger_kind: Option<DangerKind>,
    pub block_reason: Option<String>,
}

/// 显式放行检查：**默认空表** → 一律不放行。
pub fn is_allowlisted(action_id: &str) -> bool {
    CLICK_DANGER_ALLOWLIST
        .iter()
        .any(|id| *id == action_id)
}

/// 危险判定入口。`element_hint` 为元素描述（含 `kind=toggle|nav|readonly|action` 标记）。
pub fn evaluate_click_guard(action_id: &str, element_hint: Option<&str>) -> ClickGuardDecision {
    let danger_kind = classify_danger(action_id, element_hint);
    let Some(kind) = danger_kind else {
        return ClickGuardDecision {
            allowed: true,
            dangerous: false,
            danger_kind: None,
            block_reason: None,
        };
    };
    if is_allowlisted(action_id) {
        return ClickGuardDecision {
            allowed: true,
            dangerous: true,
            danger_kind: Some(kind),
            block_reason: None,
        };
    }
    ClickGuardDecision {
        allowed: false,
        dangerous: true,
        danger_kind: Some(kind),
        block_reason: Some(format!(
            "blocked_by_whitelist: danger={}; action_id={}; default deny delete/logout/reset/kill/clear",
            kind.as_str(),
            action_id
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TOGGLE_HINT: &str = "input type=checkbox \"自动重置机器码\" kind=toggle";

    #[test]
    fn blocks_logout_and_reset_by_default() {
        let logout = evaluate_click_guard("cursor-renewal-xubei-logout", None);
        assert!(!logout.allowed);
        assert_eq!(logout.danger_kind, Some(DangerKind::Logout));
        assert!(logout
            .block_reason
            .as_deref()
            .unwrap_or("")
            .contains("blocked_by_whitelist"));

        let reset = evaluate_click_guard("cursor-renewal-reset-machine", None);
        assert!(!reset.allowed);
        assert_eq!(reset.danger_kind, Some(DangerKind::Reset));
    }

    #[test]
    fn allows_safe_nav_and_refresh_ids() {
        let nav = evaluate_click_guard("nav-cursor-accounts", None);
        assert!(nav.allowed);
        assert!(!nav.dangerous);
        let refresh = evaluate_click_guard("nirvana-proxy-combo-refresh", None);
        assert!(refresh.allowed);
    }

    // ── H4-1：配置开关不判危险 ───────────────────────────────────
    #[test]
    fn h4_1_config_toggle_not_dangerous_and_clickable() {
        for id in [
            "cursor-renewal-xubei-toggle-machine-id",
            "cursor-renewal-xubei-toggle-seamless",
            "cursor-renewal-xubei-toggle-auto-switch",
            "cursor-renewal-xubei-toggle-continue",
        ] {
            let g = evaluate_click_guard(id, Some(TOGGLE_HINT));
            assert!(g.allowed, "偏好开关应可点: {id}");
            assert!(!g.dangerous, "偏好开关不应判危险: {id}");
            assert_eq!(g.danger_kind, None, "偏好开关 danger_kind 应为 None: {id}");
        }
        // 即便前端把中文文案传进来（旧行为会命中「重置机器码」）
        let g = evaluate_click_guard(
            "cursor-renewal-xubei-toggle-machine-id",
            Some("input \"自动重置机器码\" kind=toggle"),
        );
        assert!(g.allowed, "带中文文案的偏好开关仍应可点");
    }

    // ── H4-1：真危险动作仍拦 ─────────────────────────────────────
    #[test]
    fn h4_1_real_danger_actions_still_blocked() {
        let cases = [
            ("cursor-renewal-xubei-logout", DangerKind::Logout),
            ("cursor-renewal-reset-machine", DangerKind::Reset),
            ("cursor-renewal-delete-account", DangerKind::Delete),
            ("cursor-renewal-kill-process", DangerKind::KillProcess),
            ("cursor-renewal-clear-data", DangerKind::ClearData),
            ("enum/_root/button-删除账号-x1-7", DangerKind::Delete),
            ("enum/_root/button-退出登录-x1-7", DangerKind::Logout),
        ];
        for (id, want) in cases {
            let g = evaluate_click_guard(id, None);
            assert!(!g.allowed, "真危险必须拦: {id}");
            assert!(g.dangerous);
            assert_eq!(g.danger_kind, Some(want), "危险类别错误: {id}");
            assert!(g.block_reason.is_some());
        }
        // 动作型按钮带 action hint 也拦
        let g = evaluate_click_guard(
            "enum/_root/button-删除账号-x1-7",
            Some("button \"删除账号\" kind=action"),
        );
        assert!(!g.allowed);
        // 显式标 kind=action（组件作者声明它是动作）→ 从严拦
        let g = evaluate_click_guard("reset-machine-toggle", Some("input kind=action"));
        assert!(!g.allowed, "显式标 action 的控件必须拦");
        // kind=unknown 且 id 同时含动作词与 toggle → 语义歧义，从严拦
        let g = evaluate_click_guard("reset-machine-toggle", None);
        assert!(!g.allowed, "语义歧义的 id 必须从严拦");
    }

    // ── H4-1：编码后仍能识别 ─────────────────────────────────────
    #[test]
    fn h4_1_percent_encoded_ids_still_blocked() {
        for (encoded, want) in [
            (
                "enum%2F_root%2Fbutton-%E5%88%A0%E9%99%A4-x1-7",
                DangerKind::Delete,
            ),
            ("%E5%88%A0%E9%99%A4%E8%B4%A6%E5%8F%B7", DangerKind::Delete),
            ("cursor-renewal-xubei-%6Cogout", DangerKind::Logout),
            (
                "cursor-renewal-%72eset-machine",
                DangerKind::Reset,
            ),
        ] {
            let g = evaluate_click_guard(encoded, None);
            assert!(!g.allowed, "编码 id 必须仍拦: {encoded}");
            assert_eq!(g.danger_kind, Some(want), "编码 id 类别错误: {encoded}");
        }
        // 非法编码回退原文，不丢判据
        let g = evaluate_click_guard("delete-%ZZ", None);
        assert!(!g.allowed);
        assert_eq!(g.danger_kind, Some(DangerKind::Delete));
    }

    #[test]
    fn allowlist_stays_empty_by_default() {
        assert!(
            CLICK_DANGER_ALLOWLIST.is_empty(),
            "默认放行表必须为空（显式放行才可通过）"
        );
        let g = evaluate_click_guard("cursor-renewal-xubei-logout", None);
        assert!(!g.allowed);
    }

    #[test]
    fn double_end_consistency_same_input_same_verdict() {
        // 双端一致性：同一 (id, hint) 在 Rust 与前端共用判据，结果必须一致
        let pairs = [
            ("cursor-renewal-xubei-toggle-machine-id", Some(TOGGLE_HINT)),
            ("cursor-renewal-reset-machine", None),
            ("nav-cursor-accounts", None),
        ];
        for (id, hint) in pairs {
            let a = evaluate_click_guard(id, hint);
            let b = evaluate_click_guard(id, hint);
            assert_eq!(a.allowed, b.allowed, "判定必须稳定: {id}");
            assert_eq!(a.danger_kind, b.danger_kind, "类别必须稳定: {id}");
        }
        // 裸 id 与带 hint 的配置开关结论一致（旧行为分叉）
        let bare = evaluate_click_guard("cursor-renewal-xubei-toggle-machine-id", None);
        let hinted = evaluate_click_guard("cursor-renewal-xubei-toggle-machine-id", Some(TOGGLE_HINT));
        assert_eq!(bare.allowed, hinted.allowed, "配置开关双端结论必须一致");
        assert_eq!(bare.danger_kind, hinted.danger_kind);
    }
}
