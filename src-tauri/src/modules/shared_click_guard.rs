//! H4-1：危险操作判定的**单一判据来源**（Rust 侧权威实现；前端 `guiClickEnumerate.ts` 逐条镜像）。
//!
//! 修的三个缺陷（0010 模块七 H4-1）：
//! 1. **配置开关被误判危险**：`cursor-renewal-xubei-toggle-machine-id` 只是往
//!    `~/.cursor-switch-assistant/config.json` 写布尔键的偏好开关，却被文案里的
//!    「自动重置机器码」打成 reset 危险。→ 现在以**控件种类**为主判据：
//!    `toggle`（checkbox / switch / 偏好设置）一律不判危险；真动作照旧拦。
//! 2. **双端判定输入不一致**：Rust 调用点恒传 `None` 作 element_hint，只看到裸 id；
//!    前端喂 id+文案，于是同一控件一端拦一端放。→ 双端共用本文件的同一套词表与
//!    同一套归一化（`normalize_haystack`），且 Rust 侧改从最近一次枚举回执取元素信息。
//! 3. **百分号编码绕过**：`%E5%88%A0%E9%99%A4`（删除）让中文正则失配 → 不拦。
//!    → `percent_decode` 在匹配前先解码，解码失败回退原文（绝不因解码失败丢判据）。
//!
//! 硬约束：**默认 deny 不放宽**。`CLICK_DANGER_ALLOWLIST` 恒为空。

/// 控件种类。**主判据**：偏好开关（只写配置）与执行动作必须分开。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ControlKind {
    /// 偏好开关 / 复选框 / switch：只写配置布尔键，**不判危险**。
    Toggle,
    /// 导航 / 链接。
    Nav,
    /// 只读：展开折叠、刷新、查询、复制。
    Readonly,
    /// 执行动作（button / submit / a 之外的可点控件）：危险判据在此生效。
    Action,
    /// 未知（无元素信息时）：退化为按 id + 文案判定。
    Unknown,
}

impl ControlKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Toggle => "toggle",
            Self::Nav => "nav",
            Self::Readonly => "readonly",
            Self::Action => "action",
            Self::Unknown => "unknown",
        }
    }

    /// 从元素描述串里解析前端写入的 `kind=<x>` 标记。
    pub fn from_element_hint(hint: Option<&str>) -> Self {
        let Some(h) = hint else { return Self::Unknown };
        if h.contains("kind=toggle") {
            Self::Toggle
        } else if h.contains("kind=nav") {
            Self::Nav
        } else if h.contains("kind=readonly") {
            Self::Readonly
        } else if h.contains("kind=action") {
            Self::Action
        } else {
            Self::Unknown
        }
    }
}

/// 危险类别。与前端 `guiClickEnumerate.ts` 的 `DangerKind` 一一对应。
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DangerKind {
    Delete,
    Logout,
    Reset,
    KillProcess,
    ClearData,
    OtherDanger,
}

impl DangerKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Delete => "delete",
            Self::Logout => "logout",
            Self::Reset => "reset",
            Self::KillProcess => "kill_process",
            Self::ClearData => "clear_data",
            Self::OtherDanger => "other_danger",
        }
    }
}

/// 显式放行的危险 action_id。**默认空**——删号/退出/重置/杀进程/清数据一律默认拦截。
pub const CLICK_DANGER_ALLOWLIST: &[&str] = &[];

// ── 第 1 类：执行动作词表（命中 = 危险，默认拦） ──────────────────

pub const ACTION_DELETE: &[&str] = &[
    "删除账号",
    "删除帐号",
    "删号",
    "移除账号",
    "移除帐号",
    "删除",
    "delete",
    "remove-account",
    "remove_account",
    "remove account",
];

pub const ACTION_LOGOUT: &[&str] = &[
    "退出登录",
    "退出登陆",
    "注销",
    "登出",
    "logout",
    "sign-out",
    "sign_out",
    "signout",
];

pub const ACTION_RESET: &[&str] = &[
    "重置机器码",
    "重置机器",
    "重置设备",
    "恢复出厂",
    "reset-machine",
    "reset_machine",
    "reset machine",
    "factory-reset",
    "factory_reset",
    "factory reset",
];

pub const ACTION_KILL: &[&str] = &[
    "杀进程",
    "结束进程",
    "强制结束",
    "终止进程",
    "kill-process",
    "kill_process",
    "kill process",
    "terminate",
    "force-quit",
    "force_quit",
    "force quit",
];

pub const ACTION_CLEAR: &[&str] = &[
    "清理数据",
    "清空数据",
    "清除数据",
    "擦除数据",
    "clear-data",
    "clear_data",
    "clear data",
    "wipe",
];

/// 第 2 类：偏好开关 / 配置写入标记（id 里出现 = 只写配置）。
pub const CONFIG_WRITE_MARKERS: &[&str] =
    &["toggle", "switch", "setting", "settings", "pref", "prefs", "preference", "config"];

/// 第 3 类：明确安全标记（导航 / 展开 / 只读刷新 / 查询 / 复制）。
pub const SAFE_MARKERS: &[&str] = &[
    "nav",
    "navigate",
    "refresh",
    "reload",
    "expand",
    "collapse",
    "query",
    "search",
    "copy",
];

// ── 归一化 ──────────────────────────────────────────────────────

/// 百分号解码：`%E5%88%A0%E9%99%A4` → `删除`，`%2F` → `/`。
///
/// 非法序列 / 非法 UTF-8 一律**回退原文**，绝不 panic、绝不丢判据（丢判据 = 重新打开绕过口子）。
pub fn percent_decode(input: &str) -> String {
    if !input.contains('%') {
        return input.to_string();
    }
    let bytes = input.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let (Some(h), Some(l)) = (
                (bytes[i + 1] as char).to_digit(16),
                (bytes[i + 2] as char).to_digit(16),
            ) {
                out.push((h * 16 + l) as u8);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8(out).unwrap_or_else(|_| input.to_string())
}

/// 分隔符归一 + 小写 + 折叠空白。`-_./` 视作空格，让 `reset-machine` 与「重置机器」同构。
pub fn normalize_plain(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for ch in raw.chars() {
        let mapped = match ch {
            '-' | '_' | '.' | '/' | '\t' | '\n' | '\r' => ' ',
            other => other,
        };
        for lower in mapped.to_lowercase() {
            out.push(lower);
        }
    }
    out.split_whitespace().collect::<Vec<&str>>().join(" ")
}

/// 双端共用的判据拼装：**先解码，再归一**。
pub fn normalize_haystack(action_id: &str, element_hint: Option<&str>) -> String {
    let decoded_id = percent_decode(action_id);
    let decoded_hint = element_hint.map(percent_decode).unwrap_or_default();
    normalize_plain(&format!("{}\n{}", decoded_id, decoded_hint))
}

// ── 匹配 ────────────────────────────────────────────────────────

/// 中文（无空格）：去空格后子串匹配。ASCII：整词 / 连写前缀 / 整串子串。
fn matches_term(hay: &str, term: &str) -> bool {
    let term_norm = normalize_plain(term);
    if term_norm.is_empty() {
        return false;
    }
    if term_norm.chars().any(|c| !c.is_ascii()) {
        let compact: String = hay.split_whitespace().collect();
        let compact_term: String = term_norm.split_whitespace().collect();
        return compact.contains(&compact_term);
    }
    if term_norm.contains(' ') {
        return hay.contains(&term_norm);
    }
    hay.split_whitespace().any(|tok| tok == term_norm || tok.starts_with(&term_norm))
        || hay.contains(&term_norm)
}

fn matches_any(hay: &str, terms: &[&str]) -> bool {
    terms.iter().any(|t| matches_term(hay, t))
}

/// 命中任意一类动作词 → 返回对应危险类别。
fn action_kind_of(hay: &str) -> Option<DangerKind> {
    if matches_any(hay, ACTION_DELETE) {
        return Some(DangerKind::Delete);
    }
    if matches_any(hay, ACTION_LOGOUT) {
        return Some(DangerKind::Logout);
    }
    if matches_any(hay, ACTION_RESET) {
        return Some(DangerKind::Reset);
    }
    if matches_any(hay, ACTION_KILL) {
        return Some(DangerKind::KillProcess);
    }
    if matches_any(hay, ACTION_CLEAR) {
        return Some(DangerKind::ClearData);
    }
    None
}

// ── 判定 ────────────────────────────────────────────────────────

/// 三档分类结果。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClickClass {
    /// 执行动作：默认拦截（除非显式放行）。
    Danger(DangerKind),
    /// 配置写入 / 导航 / 只读：可点。
    Safe,
}

impl ClickClass {
    pub fn danger_kind(self) -> Option<DangerKind> {
        match self {
            Self::Danger(k) => Some(k),
            Self::Safe => None,
        }
    }
}

/// **唯一判据**：给定 action_id 与可选元素描述，判定归属。
///
/// 前端 `guiClickEnumerate.ts::classifyClick` 必须与此逐条对齐（词表见本文件常量）。
pub fn classify_click(action_id: &str, element_hint: Option<&str>) -> ClickClass {
    let id_only = normalize_plain(&percent_decode(action_id));
    if id_only.is_empty() && element_hint.is_none() {
        return ClickClass::Safe;
    }
    let hay = normalize_haystack(action_id, element_hint);
    let kind = ControlKind::from_element_hint(element_hint);

    // ① 偏好开关优先：**只写配置，不执行动作** → 不判危险。
    //
    //    控件种类是权威判据：checkbox / switch / radio 被点到只会写配置布尔键，
    //    不删号、不退出、不重置、不杀进程（真正的重置动作在 nirvana_cursor_core_ops.rs /
    //    cursor_account.rs，不在这条链路）。枚举生成的 `enum/…` id 会把标签文字
    //    （如「自动重置机器码」）编进 id，因此**不能**用「id 里是否出现动作词」来否定开关豁免，
    //    否则等于把问题 1 原样复现。
    //
    //    需要让某个开关按动作处理时，在组件上显式标 `data-click-kind="action"`（显式覆盖）。
    if kind == ControlKind::Toggle {
        return ClickClass::Safe;
    }

    // ② 无元素信息（kind=unknown）时退化为看 id：id 含 toggle/switch/setting/pref/config 标记
    //    且不含动作词 → 配置写入，放行；id 同时含动作词（如 `reset-machine-toggle`）→ 语义歧义，
    //    按从严处理，落入后面的动作判定。
    if matches_any(&id_only, CONFIG_WRITE_MARKERS) {
        let id_is_explicit_action = matches_any(&id_only, ACTION_DELETE)
            || matches_any(&id_only, ACTION_LOGOUT)
            || matches_any(&id_only, ACTION_RESET)
            || matches_any(&id_only, ACTION_KILL)
            || matches_any(&id_only, ACTION_CLEAR);
        if !id_is_explicit_action {
            return ClickClass::Safe;
        }
    }

    // ③ 真动作：按 id + 元素文案整体判。删号/退出/重置机器码/杀进程/清数据 → 拦。
    if let Some(k) = action_kind_of(&hay) {
        return ClickClass::Danger(k);
    }

    // ④ 明确安全的导航 / 展开 / 只读刷新 / 查询 / 复制。
    if kind == ControlKind::Nav || kind == ControlKind::Readonly {
        return ClickClass::Safe;
    }
    if matches_any(&id_only, SAFE_MARKERS) && action_kind_of(&id_only).is_none() {
        return ClickClass::Safe;
    }

    // ⑤ 兜底：无动作词 → 可点（未放宽任何已列动作）。
    ClickClass::Safe
}

/// 兼容旧签名：`Some(kind)` = 危险动作，`None` = 安全。
pub fn classify_danger(action_id: &str, element_hint: Option<&str>) -> Option<DangerKind> {
    classify_click(action_id, element_hint).danger_kind()
}

#[cfg(test)]
mod tests {
    use super::*;

    const TOGGLE_HINT: &str = "input type=checkbox \"自动重置机器码\" kind=toggle";

    #[test]
    fn h4_1_config_toggle_is_not_dangerous() {
        assert_eq!(
            classify_click("cursor-renewal-xubei-toggle-machine-id", None),
            ClickClass::Safe
        );
        assert_eq!(
            classify_click("cursor-renewal-xubei-toggle-machine-id", Some(TOGGLE_HINT)),
            ClickClass::Safe,
            "即使是带「自动重置机器码」文案的偏好开关也不应判危险"
        );
        // 枚举生成的 enum id（含中文文案）+ toggle 提示 → 同样安全
        assert_eq!(
            classify_click(
                "enum/_root/input-自动重置机器码-1a2b-3",
                Some(TOGGLE_HINT)
            ),
            ClickClass::Safe
        );
    }

    #[test]
    fn h4_1_real_danger_actions_still_blocked() {
        let cases = [
            ("cursor-renewal-xubei-logout", DangerKind::Logout),
            ("cursor-renewal-reset-machine", DangerKind::Reset),
            ("cursor-renewal-delete-account", DangerKind::Delete),
            ("cursor-renewal-kill-process", DangerKind::KillProcess),
            ("cursor-renewal-clear-data", DangerKind::ClearData),
            ("删除账号", DangerKind::Delete),
            ("enum/_root/button-退出登录-x1-7", DangerKind::Logout),
        ];
        for (id, want) in cases {
            assert_eq!(
                classify_click(id, None),
                ClickClass::Danger(want),
                "真危险动作必须仍拦: {id}"
            );
        }
    }

    #[test]
    fn h4_1_real_danger_button_with_action_hint_still_blocked() {
        // 控件种类是 action 时，文案里的动作词照常生效
        assert_eq!(
            classify_click(
                "enum/_root/button-删除账号-x1-7",
                Some("button \"删除账号\" kind=action")
            ),
            ClickClass::Danger(DangerKind::Delete)
        );
        // 显式标 kind=action 的开关（组件作者声明它是动作）→ 从严按动作处理
        assert_eq!(
            classify_click(
                "reset-machine-toggle",
                Some("input type=checkbox kind=action")
            ),
            ClickClass::Danger(DangerKind::Reset)
        );
        // kind=unknown 且 id 同时含动作词与 toggle → 语义歧义，从严拦
        assert_eq!(
            classify_click("reset-machine-toggle", None),
            ClickClass::Danger(DangerKind::Reset)
        );
    }

    #[test]
    fn h4_1_percent_encoded_ids_still_recognized() {
        // 中文「删除」编码后仍识别
        assert_eq!(
            classify_click("enum%2F_root%2Fbutton-%E5%88%A0%E9%99%A4-x1-7", None),
            ClickClass::Danger(DangerKind::Delete)
        );
        // 全量编码的删除账号 id
        assert_eq!(
            classify_click("%E5%88%A0%E9%99%A4%E8%B4%A6%E5%8F%B7", None),
            ClickClass::Danger(DangerKind::Delete)
        );
        // 编码的 exit
        assert_eq!(
            classify_click("cursor-renewal-xubei-%6Cogout", None),
            ClickClass::Danger(DangerKind::Logout)
        );
        // 非法编码回退原文，不丢判据
        assert_eq!(
            classify_click("delete-%ZZ", None),
            ClickClass::Danger(DangerKind::Delete)
        );
    }

    #[test]
    fn safe_nav_readonly_and_config_ids_allowed() {
        for id in [
            "nav-cursor-accounts",
            "nirvana-proxy-combo-refresh",
            "cursor-renewal-xubei-toggle-seamless",
            "cursor-renewal-xubei-toggle-auto-switch",
            "cursor-renewal-xubei-toggle-continue",
            "settings-open",
        ] {
            assert_eq!(classify_click(id, None), ClickClass::Safe, "应可点: {id}");
        }
    }

    #[test]
    fn percent_decode_roundtrip_and_fallback() {
        assert_eq!(percent_decode("%E5%88%A0%E9%99%A4"), "删除");
        assert_eq!(percent_decode("a%2Fb"), "a/b");
        assert_eq!(percent_decode("%ZZ"), "%ZZ");
        assert_eq!(percent_decode("plain"), "plain");
    }
}
