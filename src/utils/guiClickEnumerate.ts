/**
 * 模块七：可点元素自动枚举 + 危险操作拦截。
 * 稳定 id 形如 enum/<route>/<fingerprint>-<n>；既有 data-action-id 仍可点。
 *
 * H4-1 修复：判据与 Rust `src-tauri/src/modules/shared_click_guard.rs` **逐条镜像**——
 * 同一套词表、同一套归一化、同一套百分号解码。修改任一侧都必须同步另一侧，
 * 否则会退回「前端判危险、Rust 放行」的双端分叉。
 *
 * 三处修复：
 * 1. 偏好开关（只写配置布尔键）以控件种类为主判据，不再因文案「自动重置机器码」被误判 reset；
 * 2. 双端同一判据源（Rust 侧改从枚举回执取 elementInfo，见 gui_in_app_click.rs::element_hint_for）；
 * 3. 匹配前先百分号解码，堵住 `%E5%88%A0%E9%99%A4` 绕过。
 */

export type DangerKind =
  | 'delete'
  | 'logout'
  | 'reset'
  | 'kill_process'
  | 'clear_data'
  | 'other_danger';

/**
 * 控件种类。**主判据**：偏好开关（只写配置）与执行动作必须分开判定。
 * 写入 elementInfo 的 `kind=<x>` 标记，供 Rust 侧 element_hint 复用。
 */
export type ControlKind = 'toggle' | 'nav' | 'readonly' | 'action' | 'unknown';

export type EnumeratedAction = {
  id: string;
  legacyActionId: string | null;
  tag: string;
  role: string;
  text: string;
  ariaLabel: string;
  route: string;
  selectable: boolean;
  visible: boolean;
  disabled: boolean;
  dangerous: boolean;
  dangerKind: DangerKind | null;
  allowlisted: boolean;
  clickableByProtocol: boolean;
  blockReason: string | null;
  elementInfo: string;
};

/** 显式放行的危险 action id（默认空：删号/退出/重置/杀进程一律拦截）。 */
export const CLICK_DANGER_ALLOWLIST: readonly string[] = Object.freeze([]);

// ── 第 1 类：执行动作词表（命中 = 危险，默认拦） ──────────────────────────
// 与 Rust shared_click_guard.rs 的 ACTION_* 常量逐条对应，改动必须同步。
const ACTION_DELETE: readonly string[] = [
  '删除账号',
  '删除帐号',
  '删号',
  '移除账号',
  '移除帐号',
  '删除',
  'delete',
  'remove-account',
  'remove_account',
  'remove account',
];

const ACTION_LOGOUT: readonly string[] = [
  '退出登录',
  '退出登陆',
  '注销',
  '登出',
  'logout',
  'sign-out',
  'sign_out',
  'signout',
];

const ACTION_RESET: readonly string[] = [
  '重置机器码',
  '重置机器',
  '重置设备',
  '恢复出厂',
  'reset-machine',
  'reset_machine',
  'reset machine',
  'factory-reset',
  'factory_reset',
  'factory reset',
];

const ACTION_KILL: readonly string[] = [
  '杀进程',
  '结束进程',
  '强制结束',
  '终止进程',
  'kill-process',
  'kill_process',
  'kill process',
  'terminate',
  'force-quit',
  'force_quit',
  'force quit',
];

const ACTION_CLEAR: readonly string[] = [
  '清理数据',
  '清空数据',
  '清除数据',
  '擦除数据',
  'clear-data',
  'clear_data',
  'clear data',
  'wipe',
];

/** 第 2 类：偏好开关 / 配置写入标记（id 里出现 = 只写配置，不执行动作）。 */
const CONFIG_WRITE_MARKERS: readonly string[] = [
  'toggle',
  'switch',
  'setting',
  'settings',
  'pref',
  'prefs',
  'preference',
  'config',
];

/** 第 3 类：明确安全标记（导航 / 展开 / 只读刷新 / 查询 / 复制）。 */
const SAFE_MARKERS: readonly string[] = [
  'nav',
  'navigate',
  'refresh',
  'reload',
  'expand',
  'collapse',
  'query',
  'search',
  'copy',
];

const ALL_ACTION_TERMS: ReadonlyArray<readonly string[]> = [
  ACTION_DELETE,
  ACTION_LOGOUT,
  ACTION_RESET,
  ACTION_KILL,
  ACTION_CLEAR,
];

const CLICKABLE_SELECTOR = [
  'button',
  '[role="button"]',
  'a[href]',
  'input[type="button"]',
  'input[type="submit"]',
  'input[type="reset"]',
  'summary',
  '[onclick]',
  '[aria-checked]',
  '[data-action-id]',
].join(',');

export function currentRouteKey(): string {
  try {
    const hash = (window.location.hash || '').replace(/^#\/?/, '') || 'root';
    const path = window.location.pathname || '/';
    return `${path}#${hash}`.replace(/[^a-zA-Z0-9._/-]+/g, '_').slice(0, 80);
  } catch {
    return 'unknown';
  }
}

function slugText(raw: string): string {
  const s = raw.trim().replace(/\s+/g, ' ').slice(0, 40);
  if (!s) return 'empty';
  return s
    .replace(/[^\w\u4e00-\u9fff-]+/g, '_')
    .replace(/_+/g, '_')
    .replace(/^_|_$/g, '')
    .slice(0, 32) || 'empty';
}

function simpleHash(input: string): string {
  let h = 2166136261;
  for (let i = 0; i < input.length; i += 1) {
    h ^= input.charCodeAt(i);
    h = Math.imul(h, 16777619);
  }
  return (h >>> 0).toString(36);
}

function domPathFingerprint(el: Element): string {
  const parts: string[] = [];
  let node: Element | null = el;
  let depth = 0;
  while (node && depth < 8) {
    const parent: Element | null = node.parentElement;
    const tagName = node.tagName;
    let idx = 0;
    if (parent) {
      const siblings = Array.from(parent.children).filter(
        (c: Element) => c.tagName === tagName,
      );
      idx = Math.max(0, siblings.indexOf(node));
    }
    parts.push(`${tagName.toLowerCase()}${idx}`);
    node = parent;
    depth += 1;
  }
  return simpleHash(parts.join('>'));
}

/** 百分号解码：`%E5%88%A0%E9%99%A4` → `删除`。非法序列原样保留（绝不丢判据）。 */
export function percentDecode(input: string): string {
  if (!input.includes('%')) return input;
  try {
    const decoded = decodeURIComponent(input);
    return decoded || input;
  } catch {
    // 逐段解码，尽量还原可解部分；解不出的保留原文
    return input.replace(/%([0-9A-Fa-f]{2})/g, (m) => {
      try {
        return decodeURIComponent(m);
      } catch {
        return m;
      }
    });
  }
}

/** 分隔符归一 + 小写 + 折叠空白：`-_./` 视作空格。 */
export function normalizePlain(raw: string): string {
  return raw
    .replace(/[-_./\t\r\n]+/g, ' ')
    .toLowerCase()
    .split(/\s+/)
    .filter(Boolean)
    .join(' ');
}

/** 双端共用的判据拼装：**先解码，再归一**。 */
export function normalizeHaystack(actionId: string, elementHint?: string | null): string {
  return normalizePlain(`${percentDecode(actionId)}\n${percentDecode(elementHint || '')}`);
}

function isCjk(text: string): boolean {
  return /[^\x00-\x7f]/.test(text);
}

/** 中文：去空格后子串匹配。ASCII：整词 / 连写前缀 / 整串子串。 */
function matchesTerm(hay: string, term: string): boolean {
  const termNorm = normalizePlain(term);
  if (!termNorm) return false;
  if (isCjk(termNorm)) {
    return hay.split(/\s+/).join('').includes(termNorm.split(/\s+/).join(''));
  }
  if (termNorm.includes(' ')) {
    return hay.includes(termNorm);
  }
  return (
    hay.split(/\s+/).some((tok) => tok === termNorm || tok.startsWith(termNorm)) ||
    hay.includes(termNorm)
  );
}

function matchesAny(hay: string, terms: readonly string[]): boolean {
  return terms.some((t) => matchesTerm(hay, t as string));
}

function actionKindOf(hay: string): DangerKind | null {
  if (matchesAny(hay, ACTION_DELETE)) return 'delete';
  if (matchesAny(hay, ACTION_LOGOUT)) return 'logout';
  if (matchesAny(hay, ACTION_RESET)) return 'reset';
  if (matchesAny(hay, ACTION_KILL)) return 'kill_process';
  if (matchesAny(hay, ACTION_CLEAR)) return 'clear_data';
  return null;
}

/** 从元素描述串里解析 `kind=<x>` 标记。 */
export function controlKindFromHint(hint?: string | null): ControlKind {
  if (!hint) return 'unknown';
  if (hint.includes('kind=toggle')) return 'toggle';
  if (hint.includes('kind=nav')) return 'nav';
  if (hint.includes('kind=readonly')) return 'readonly';
  if (hint.includes('kind=action')) return 'action';
  return 'unknown';
}

/**
 * **唯一判据**：给定 action_id 与可选元素描述，判定危险类别。
 *
 * 与 Rust `shared_click_guard.rs::classify_click` 逐条对齐；返回 null 表示可点。
 */
export function classifyDanger(actionId: string, elementHint?: string | null): DangerKind | null {
  const idOnly = normalizePlain(percentDecode(actionId));
  if (!idOnly && !elementHint) return null;
  const hay = normalizeHaystack(actionId, elementHint);
  const kind = controlKindFromHint(elementHint);

  // ① 偏好开关优先：**只写配置，不执行动作** → 不判危险。
  //
  //    控件种类是权威判据：checkbox / switch / radio 被点到只会写配置布尔键，
  //    不删号、不退出、不重置、不杀进程（真正的重置动作在 nirvana_cursor_core_ops.rs /
  //    cursor_account.rs，不在这条链路）。枚举生成的 `enum/…` id 会把标签文字
  //    （如「自动重置机器码」）编进 id，因此**不能**用「id 里是否出现动作词」来否定开关豁免，
  //    否则等于把问题 1 原样复现。
  //
  //    需要让某个开关按动作处理时，在组件上显式标 `data-click-kind="action"`（显式覆盖）。
  if (kind === 'toggle') return null;

  // ② 无元素信息（kind=unknown）时退化为看 id：id 含 toggle/switch/setting/pref/config 标记
  //    且不含动作词 → 配置写入，放行；id 同时含动作词（如 `reset-machine-toggle`）→ 语义歧义，
  //    按从严处理，落入后面的动作判定。
  if (matchesAny(idOnly, CONFIG_WRITE_MARKERS as string[])) {
    const idIsExplicitAction = ALL_ACTION_TERMS.some((group) =>
      matchesAny(idOnly, group as string[]),
    );
    if (!idIsExplicitAction) return null;
  }

  // ③ 真动作：按 id + 元素文案整体判。删号/退出/重置机器码/杀进程/清数据 → 拦。
  const actionKind = actionKindOf(hay);
  if (actionKind) return actionKind;

  // ④ 明确安全的导航 / 展开 / 只读刷新 / 查询 / 复制。
  if (kind === 'nav' || kind === 'readonly') return null;
  if (matchesAny(idOnly, SAFE_MARKERS as string[]) && !actionKindOf(idOnly)) return null;

  // ⑤ 兜底：无动作词 → 可点（未放宽任何已列动作）。
  return null;
}

export function isAllowlisted(actionId: string): boolean {
  return CLICK_DANGER_ALLOWLIST.includes(actionId);
}

/**
 * 危险判定入口。
 *
 * H4-1：参数从「单个 haystack」改为 `(actionId, elementHint)`，与 Rust
 * `click_action_whitelist.rs::evaluate_click_guard` 同签名同语义 —— 以前调用方
 * 自己拼字符串，一端拼文案一端不拼，正是双端分叉的根因。
 */
export function evaluateClickGuard(actionId: string, elementHint?: string | null): {
  allowed: boolean;
  dangerous: boolean;
  dangerKind: DangerKind | null;
  blockReason: string | null;
} {
  const dangerKind = classifyDanger(actionId, elementHint);
  if (!dangerKind) {
    return { allowed: true, dangerous: false, dangerKind: null, blockReason: null };
  }
  if (isAllowlisted(actionId)) {
    return { allowed: true, dangerous: true, dangerKind, blockReason: null };
  }
  return {
    allowed: false,
    dangerous: true,
    dangerKind,
    blockReason: `blocked_by_whitelist: danger=${dangerKind}; action_id=${actionId}; default deny delete/logout/reset/kill/clear`,
  };
}

function isDisabled(node: HTMLElement): boolean {
  const ariaDisabled = node.getAttribute('aria-disabled') === 'true';
  return (
    node.hasAttribute('disabled') ||
    (node as HTMLButtonElement).disabled === true ||
    ariaDisabled ||
    node.getAttribute('data-disabled') === 'true'
  );
}

function isVisible(node: HTMLElement): boolean {
  try {
    const style = window.getComputedStyle(node);
    if (style.display === 'none' || style.visibility === 'hidden') return false;
    return node.getClientRects().length > 0;
  } catch {
    return true;
  }
}

/**
 * 判定控件种类。**主判据**：偏好开关（只写配置）与执行动作分开判定。
 *
 * - checkbox / switch / radio → toggle（配置写入，不判危险）
 * - a[href] / [role=link] → nav
 * - summary / aria-expanded / 显式 data-click-kind=readonly → readonly
 * - button / submit / [role=button] / [data-action-id] 等 → action
 */
export function controlKindOf(el: Element): ControlKind {
  const explicit = (el.getAttribute('data-click-kind') || '').trim().toLowerCase();
  if (explicit === 'toggle' || explicit === 'nav' || explicit === 'readonly' || explicit === 'action') {
    return explicit;
  }
  const tag = el.tagName.toLowerCase();
  const type = (el.getAttribute('type') || '').toLowerCase();
  const role = (el.getAttribute('role') || '').toLowerCase();
  if (tag === 'input' && (type === 'checkbox' || type === 'radio')) return 'toggle';
  if (role === 'switch' || role === 'checkbox' || role === 'radio') return 'toggle';
  if (tag === 'a' || role === 'link') return 'nav';
  if (tag === 'summary' || el.hasAttribute('aria-expanded')) return 'readonly';
  return 'action';
}

function elementInfoOf(el: HTMLElement): string {
  const tagName = el.tagName.toLowerCase();
  const text = (el.textContent || '').trim().slice(0, 60);
  const role = el.getAttribute('role') || '';
  const checked = el.getAttribute('aria-checked') || '';
  const disabled = isDisabled(el);
  // H4-1：写入 kind=<x> 标记，供 Rust 侧 element_hint_for 复用同一控件种类判据
  const kind = controlKindOf(el);
  return `${tagName}${text ? ` "${text}"` : ''}${role ? ` role=${role}` : ''}${checked ? ` checked=${checked}` : ''}${disabled ? ' [disabled]' : ''} kind=${kind}`;
}

function buildEnumId(route: string, el: HTMLElement, index: number): string {
  const legacy = el.getAttribute('data-action-id') || '';
  if (legacy) {
    // 兼容：有既有 id 时枚举条目仍暴露 legacy，同时给出 enum 别名便于批量脚本统一处理
    return `enum/${route}/legacy-${slugText(legacy)}-${index}`;
  }
  const tag = el.tagName.toLowerCase();
  const text = slugText(
    (el.getAttribute('aria-label') || el.textContent || el.getAttribute('title') || '').trim(),
  );
  const fp = domPathFingerprint(el);
  return `enum/${route}/${tag}-${text}-${fp}-${index}`;
}

export function enumerateClickableActions(options?: { stampEnumId?: boolean }): {
  route: string;
  totalClickable: number;
  actions: EnumeratedAction[];
  legacyActionIds: string[];
} {
  const stamp = options?.stampEnumId !== false;
  const route = currentRouteKey();
  const nodes = Array.from(document.querySelectorAll(CLICKABLE_SELECTOR)) as HTMLElement[];
  const seen = new Set<HTMLElement>();
  const actions: EnumeratedAction[] = [];
  const legacyActionIds: string[] = [];

  nodes.forEach((el, index) => {
    if (seen.has(el)) return;
    seen.add(el);
    const legacy = el.getAttribute('data-action-id');
    if (legacy) legacyActionIds.push(legacy);
    const text = (el.textContent || '').trim().slice(0, 80);
    const ariaLabel = el.getAttribute('aria-label') || '';
    const role = el.getAttribute('role') || '';
    const id = buildEnumId(route, el, index);
    if (stamp) {
      el.setAttribute('data-enum-id', id);
    }
    const info = elementInfoOf(el);
    // H4-1：不再自己拼 haystack —— 传 (id, elementInfo) 给同一判据，
    // 与 Rust evaluate_click_guard(id, element_info) 同签名，消除双端分叉。
    const dangerKind = classifyDanger(legacy || id, info);
    const allowlisted = isAllowlisted(legacy || id);
    const dangerous = dangerKind != null;
    const blockReason =
      dangerous && !allowlisted
        ? `blocked_by_whitelist: danger=${dangerKind}; action_id=${legacy || id}; default deny delete/logout/reset/kill/clear`
        : null;
    actions.push({
      id,
      legacyActionId: legacy,
      tag: el.tagName.toLowerCase(),
      role,
      text,
      ariaLabel,
      route,
      selectable: true,
      visible: isVisible(el),
      disabled: isDisabled(el),
      dangerous,
      dangerKind,
      allowlisted,
      clickableByProtocol: !dangerous || allowlisted,
      blockReason,
      elementInfo: info,
    });
  });

  return {
    route,
    totalClickable: actions.length,
    actions,
    legacyActionIds: Array.from(new Set(legacyActionIds)),
  };
}

export function findClickTarget(actionId: string): HTMLElement | null {
  if (!actionId) return null;
  const byLegacy = Array.from(
    document.querySelectorAll(`[data-action-id="${cssEscape(actionId)}"]`),
  ) as HTMLElement[];
  const byEnum = Array.from(
    document.querySelectorAll(`[data-enum-id="${cssEscape(actionId)}"]`),
  ) as HTMLElement[];
  const candidates = [...byLegacy, ...byEnum];
  if (candidates.length === 0 && actionId.startsWith('enum/')) {
    // 未 stamp 时现场枚举一次再匹配
    enumerateClickableActions({ stampEnumId: true });
    const again = Array.from(
      document.querySelectorAll(`[data-enum-id="${cssEscape(actionId)}"]`),
    ) as HTMLElement[];
    candidates.push(...again);
  }
  return (
    candidates.find((node) => !isDisabled(node) && isVisible(node)) ??
    candidates.find((node) => isVisible(node)) ??
    candidates[0] ??
    null
  );
}

function cssEscape(value: string): string {
  if (typeof CSS !== 'undefined' && typeof CSS.escape === 'function') {
    return CSS.escape(value);
  }
  return value.replace(/["\\]/g, '\\$&');
}

export function describeElement(el: HTMLElement | null): string | undefined {
  return el ? elementInfoOf(el) : undefined;
}

export { isDisabled as isClickTargetDisabled, isVisible as isClickTargetVisible, CLICKABLE_SELECTOR };
