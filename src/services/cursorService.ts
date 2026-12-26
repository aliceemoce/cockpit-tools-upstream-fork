import { invoke } from '@tauri-apps/api/core';
import i18n from '../i18n';
import { CursorAccount } from '../types/cursor';

export interface CursorOAuthLoginStartResponse {
  loginId: string;
  verificationUri: string;
  expiresIn: number;
  intervalSeconds: number;
}

/** Cursor OAuth: 开始登录（生成 PKCE，返回浏览器 URL） */
export async function startCursorOAuthLogin(): Promise<CursorOAuthLoginStartResponse> {
  return await invoke('cursor_oauth_login_start');
}

/** Cursor OAuth: 等待轮询完成（用户在浏览器完成登录后返回账号） */
export async function completeCursorOAuthLogin(loginId: string): Promise<CursorAccount> {
  return await invoke('cursor_oauth_login_complete', { loginId });
}

/** Cursor OAuth: 取消登录 */
export async function cancelCursorOAuthLogin(loginId?: string): Promise<void> {
  return await invoke('cursor_oauth_login_cancel', { loginId: loginId ?? null });
}

export async function listCursorAccounts(): Promise<CursorAccount[]> {
  return await invoke('list_cursor_accounts');
}

export type CursorAccountListPage = {
  accounts: CursorAccount[];
  total: number;
  offset: number;
  nextOffset: number;
  hasMore: boolean;
};

export async function listCursorAccountsPage(
  offset: number,
  limit = 200,
): Promise<CursorAccountListPage> {
  const page = await invoke<{
    accounts: CursorAccount[];
    total: number;
    offset: number;
    next_offset: number;
    has_more: boolean;
  }>('list_cursor_accounts_page', { offset, limit });
  return {
    accounts: page.accounts,
    total: page.total,
    offset: page.offset,
    nextOffset: page.next_offset,
    hasMore: page.has_more,
  };
}

export async function deleteCursorAccount(accountId: string): Promise<void> {
  return await invoke('delete_cursor_account', { accountId });
}

export async function deleteCursorAccounts(accountIds: string[]): Promise<void> {
  return await invoke('delete_cursor_accounts', { accountIds });
}

export async function importCursorFromJson(jsonContent: string): Promise<CursorAccount[]> {
  return await invoke('import_cursor_from_json', { jsonContent });
}

export async function importCursorFromLocal(): Promise<CursorAccount[]> {
  return await invoke('import_cursor_from_local');
}

export async function exportCursorAccounts(accountIds: string[]): Promise<string> {
  return await invoke('export_cursor_accounts', { accountIds });
}

export async function refreshCursorToken(accountId: string): Promise<CursorAccount> {
  return await invoke('refresh_cursor_token', { accountId });
}

export async function refreshAllCursorTokens(): Promise<number> {
  return await invoke('refresh_all_cursor_tokens');
}

export async function retryCursorFailedQuotas(accountIds: string[]): Promise<string[]> {
  return await invoke('retry_cursor_failed_quotas', { accountIds });
}

export async function addCursorAccountWithToken(accessToken: string): Promise<CursorAccount> {
  try {
    return await invoke('add_cursor_account_with_token', { accessToken });
  } catch (error) {
    if (String(error).replace(/^Error:\s*/, '') === 'CURSOR_INVALID_BROWSER_TOKEN') {
      throw new Error(i18n.t('cursor.token.invalidBrowserToken'));
    }
    throw error;
  }
}

/** 续杯管家云端拉号：只进账号池，不写入 Cursor */
export async function pullCursorAccountFromXubei(): Promise<CursorAccount> {
  return await invoke('pull_cursor_account_from_xubei');
}

/** 续杯管家无感换号：云端拉号 + wuxian 热替换 + 写入当前 Cursor */
export async function switchCursorAccountFromXubeiSeamless(): Promise<CursorAccount> {
  return await invoke('switch_cursor_account_from_xubei_seamless');
}

/** 续杯管家换号：云端 switch + 写入当前 Cursor（与原版「换号」一致；GUI「换号」按钮走此命令） */
export async function switchCursorAccountFromXubeiPool(): Promise<CursorAccount> {
  return await invoke('switch_cursor_account_from_xubei_pool');
}

/** 只读：续杯 get-token 当前邮箱 */
export async function readWuxianGetTokenEmail(): Promise<string | null> {
  return await invoke('read_wuxian_get_token_email');
}

export type RenewalProgramStatus = {
  program: 'assistant' | 'xubei' | 'wuyou';
  materialReady: boolean;
  backendReady: boolean;
  processRunning: boolean;
  loggedIn: boolean;
  loginUsername: string | null;
  seamlessEmail: string | null;
  getTokenEmail: string | null;
  seamlessSource: string | null;
  seamlessEnabled: boolean;
  autoSwitch: boolean;
  autoResetMachine: boolean;
  autoSendContinue: boolean;
  injectReady: boolean;
  cursorVersion: string | null;
  expiryHint: string | null;
  activeTokenHint: string | null;
  note: string | null;
  /** 续杯自动换号驱动相位（idle/checking/switching/success/failed/disabled） */
  autoSwitchPhase?: string | null;
  autoSwitchLastResult?: string | null;
  autoSwitchLastError?: string | null;
  autoSwitchDriverActive?: boolean | null;
  usagePercent?: number | null;
  /** 额度查询账号来源；当前 Cursor profile 优先，降级来源会明确标注。 */
  quotaSource?: string | null;
  /** 本机 card_activation.json 中 fetch_limit 的缓存快照，不代表提供方后台逐笔计数。 */
  providerDailyLimit?: number | null;
  providerDailyUsed?: number | null;
  providerDailyRemaining?: number | null;
  providerQuotaSource?: string | null;
  /** WP-8 / G3：仅 true 时才允许显示「无限额度」；null/undefined/false 均不得显示 */
  quotaUnlimited?: boolean | null;
  /** 与默认页自动换号分账说明 */
  autoSwitchScopeNote?: string | null;
  /** WP-5 / D2：三开关各自的取值来源（磁盘层 / 默认值），用于区分「用户偏好」与「缺省」 */
  autoSwitchSource?: string | null;
  autoResetMachineSource?: string | null;
  autoSendContinueSource?: string | null;
  autoEnableAutoSwitch?: boolean;
  autoEnableAutoSwitchSource?: string | null;
  /** WP-5 / D3：指定 Cursor 路径 + 来源；active 表示后续解析是否真用它 */
  cursorPathConfigured?: string | null;
  cursorPathSource?: string | null;
  cursorPathActive?: boolean | null;
  /** 0028：定时拉号开关与最近一次结果（复用续费控制台状态上报机制）。 */
  scheduledPullEnabled?: boolean | null;
  scheduledPullLastResult?: string | null;
  /** 0041：外部 TraePool 阶段状态，租到/落盘/进入账号池分别展示。 */
  pullSource?: string | null;
  pullServerLease?: string | null;
  pullLocalSnapshot?: string | null;
  pullEncryptedCopy?: string | null;
  pullCockpitPool?: string | null;
  pullLastResult?: string | null;
  /** 0041：默认 Cursor profile 实际当前账号，与最近租约分开。 */
  cursorCurrentEmail?: string | null;
  cursorCurrentSource?: string | null;
  /** WP-5 / D4：推荐 Cursor 版本 + 可追溯来源 */
  recommendedVersion?: string | null;
  recommendedVersionSource?: string | null;
  /** WP-5 / D2：偏好是否真的从磁盘读到了。false 时三开关值无意义，UI 必须显示「未知」。 */
  prefsReadable?: boolean;
};

export type RenewalConsoleStatus = {
  programs: RenewalProgramStatus[];
  defaultCursorCachedEmail: string | null;
};

export async function getRenewalConsoleStatus(): Promise<RenewalConsoleStatus> {
  return await invoke('get_renewal_console_status');
}

export type XubeiRenewalPrefs = {
  seamlessEnabled: boolean;
  autoEnableAutoSwitch: boolean;
  autoSwitch: boolean;
  autoResetMachine: boolean;
  autoSendContinue: boolean;
  /** 0028：定时拉号开关（每 5 分钟自动拉一个账号）。 */
  scheduledPullEnabled: boolean;
};

export type XubeiRenewalPrefKey =
  | 'seamlessEnabled'
  | 'auto_enable_auto_switch'
  | 'autoSwitch'
  | 'autoResetMachine'
  | 'autoSendContinue'
  | 'scheduledPullEnabled';

export async function getXubeiRenewalPrefs(): Promise<XubeiRenewalPrefs> {
  return await invoke('get_xubei_renewal_prefs');
}

export async function setXubeiRenewalPref(
  key: XubeiRenewalPrefKey,
  value: boolean,
): Promise<XubeiRenewalPrefs> {
  return await invoke('set_xubei_renewal_pref', { key, value });
}

export type XubeiSendSettings = { autoText: string; manualText: string; delaySec: number };

export async function getXubeiSendSettings(): Promise<XubeiSendSettings> {
  return await invoke('get_xubei_send_settings');
}

export async function saveXubeiSendSettings(
  autoText: string, manualText: string, delaySec: number,
): Promise<XubeiSendSettings> {
  return await invoke('save_xubei_send_settings', { autoText, manualText, delaySec });
}

export type RenewalAppsSyncResult = {
  ok: boolean;
  reportPath: string;
  report: Record<string, unknown> | null;
  error: string | null;
};

export async function syncRenewalAppsAutoUpdate(
  launchXubei = false,
): Promise<RenewalAppsSyncResult> {
  return await invoke('sync_renewal_apps_auto_update', { launchXubei });
}

export async function updateCursorAccountTags(accountId: string, tags: string[]): Promise<CursorAccount> {
  return await invoke('update_cursor_account_tags', { accountId, tags });
}

export async function getCursorAccountsIndexPath(): Promise<string> {
  return await invoke('get_cursor_accounts_index_path');
}

export async function injectCursorAccount(accountId: string): Promise<string> {
  return await invoke('inject_cursor_account', { accountId });
}

export type WuyouNativeStatus = {
  materialReady: boolean;
  installed: boolean;
  fingerprintVerified: boolean;
  traditionalSwitchReady: boolean;
  cloudPullAvailable: boolean;
  seamlessAvailable: boolean;
  backendReady: boolean;
  referenceAsarSha256?: string | null;
  installAsarSha256?: string | null;
  installAsarPath?: string | null;
  referenceAsarPath?: string | null;
  accountSourceTag: string;
  note: string;
};

export async function getWuyouNativeStatus(): Promise<WuyouNativeStatus> {
  return await invoke('get_wuyou_native_status');
}

export async function wuyouTraditionalSwitch(accountId: string): Promise<string> {
  return await invoke('wuyou_traditional_switch', { accountId });
}

/** 默认自动换号：与多开「启动」同构（自动选号），不指定账号 */
export async function injectCursorAccountAuto(): Promise<string> {
  return await invoke('inject_cursor_account_auto');
}

/** 0032：读换号方式（default / xubei / xubei_fallback_local） */
export async function getSwitchMethod(): Promise<string> {
  return await invoke('get_switch_method');
}

/** 0032：写换号方式（default / xubei / xubei_fallback_local） */
export async function setSwitchMethod(method: string): Promise<string> {
  return await invoke('set_switch_method', { method });
}

/** 0032：管家拉云端失败拉本地（云端优先，失败自动降级本地号池） */
export async function switchCursorAccountWithFallback(): Promise<string> {
  return await invoke('switch_cursor_account_with_fallback');
}

/** 续杯管家 Basic 注入（workbench i0/i1/i2 + exthost + main）；alone 不依赖管家进程 */
export async function injectXubeiBasic(allowLiveWrite = false): Promise<string> {
  return await invoke('inject_xubei_basic', { allowLiveWrite });
}

/** 0012：当前账号实时额度快照（强制拉 usage；查不到 queried=false，禁止当满额度） */
export type CursorCurrentQuotaSnapshot = {
  accountId: string | null;
  queried: boolean;
  remainingPercent: number | null;
  error?: string | null;
  account?: CursorAccount | null;
};

export async function getCursorCurrentQuotaRealtime(): Promise<CursorCurrentQuotaSnapshot> {
  const raw = await invoke<{
    accountId: string | null;
    queried: boolean;
    remainingPercent: number | null;
    error?: string | null;
    account?: CursorAccount | null;
  }>('refresh_cursor_current_account_realtime');
  return {
    accountId: raw.accountId ?? null,
    queried: raw.queried === true,
    remainingPercent: raw.remainingPercent ?? null,
    error: raw.error ?? null,
    account: raw.account ?? null,
  };
}

export async function probeCursorAccountChat(accountId: string): Promise<CursorAccount> {
  return await invoke('probe_cursor_account_chat', { accountId });
}

/** 窗内对话验活结果：在真实 Cursor 窗口里新建对话并发消息 */
export interface CursorChatVerifyResult {
  scope: string;
  user_data_dir: string;
  cdp_port: number;
  dialogue_ok: boolean;
  probe_tag: string;
  error: string | null;
  tail_excerpt: string;
  /** 窗口内识别到的失败原文原因（认证错误 / 请求卡死 / 限流 / 排队） */
  failure_reason: string | null;
  /** 是否成功触发了 Cursor 的「新建对话」 */
  new_chat_created: boolean;
  input_selector: string;
  send_selector: string;
  screenshot_path?: string;
  screenshot_error?: string;
}

/**
 * 窗内对话验活：把账号换进默认 Cursor 并启动，然后在**真实窗口**里新建一个对话、
 * 发一条带标记的消息，读回 AI 回复或失败原因。
 *
 * 与 `probeCursorAccountChat`（命令行临时目录探针）的区别：那条在 %TEMP% 隔离目录里
 * 跑完即删，窗口内不留任何痕迹；这条会在窗口里真的多出一个对话，验活证据可见。
 */
export async function verifyCursorAccountChat(
  accountId?: string,
  screenshotPath?: string,
): Promise<CursorChatVerifyResult> {
  return await invoke('verify_cursor_account_chat', { accountId, screenshotPath });
}

export async function probeCursorAccountsChat(accountIds: string[]): Promise<CursorAccount[]> {
  return await invoke('probe_cursor_accounts_chat', { accountIds });
}

/** 指定 Cursor 路径：打开文件对话框选择 Cursor.exe */
export async function pickCursorPath(): Promise<string> {
  return await invoke('pick_cursor_path');
}

/** 手动发送继续：向 wuxian 本地服务发送 resume 信号 */
export async function manualSendContinue(): Promise<string> {
  return await invoke('manual_send_continue');
}

/** 重置 Cursor 机器码 */
export async function resetCursorMachineId(): Promise<string> {
  return await invoke('reset_cursor_machine_id');
}

/** 还原续杯注入（从 .bak 备份恢复被注入的 Cursor 文件） */
export async function restoreCursorInjection(): Promise<string> {
  return await invoke('restore_cursor_injection');
}

/** 启动 Cockpit 内置 wuxian 无感 HTTP 服务 */
export async function startWuxianSeamlessServer(): Promise<Record<string, unknown>> {
  return await invoke('start_wuxian_seamless_server');
}

/** 停止 Cockpit 内置 wuxian 无感 HTTP 服务 */
export async function stopWuxianSeamlessServer(): Promise<Record<string, unknown>> {
  return await invoke('stop_wuxian_seamless_server');
}

/** 查询 wuxian 无感服务状态 */
export async function getWuxianSeamlessServerStatus(): Promise<Record<string, unknown>> {
  return await invoke('get_wuxian_seamless_server_status');
}

/** 激活卡密 */
export async function activateCardKey(cardKey: string): Promise<Record<string, unknown>> {
  return await invoke('activate_card_key', { cardKey });
}

/** 查授权：对齐原版 GET /api/v1/license */
export async function verifyCardKey(): Promise<Record<string, unknown>> {
  return await invoke('verify_card_key');
}

/** 修改续杯管家密码 */
export async function changeXubeiPassword(
  oldPassword: string,
  newPassword: string,
): Promise<Record<string, unknown>> {
  return await invoke('change_xubei_password', { oldPassword, newPassword });
}

/** 退出续杯管家登录 */
export async function logoutXubei(): Promise<Record<string, unknown>> {
  return await invoke('logout_xubei');
}

/** 对话备份概况：数量 / 最新备份文件名 / 是否存在网络配置备份 / Cursor 是否在运行 */
export type XubeiBackupStatus = {
  count: number;
  latest: string | null;
  hasNetworkBackup: boolean;
  cursorRunning: boolean;
};

export async function getXubeiBackupStatus(): Promise<XubeiBackupStatus> {
  return await invoke('xubei_get_backup_status');
}

/**
 * 全量备份对话的结果（管家 other_features.py:150-280）。
 *
 * 字段名对齐 `src-tauri/src/commands/xubei_other_features.rs::BackupOutcomePayload`
 * —— 该结构体**没有** `rename_all`，serde 直接输出 Rust 字段原名，
 * 所以这里是 `elapsed_sec` / `skip_reason`，不是 camelCase。
 */
export type XubeiBackupOutcome = {
  ok: boolean;
  path: string | null;
  size: number;
  method: string;
  elapsed_sec: number;
  message: string;
  skipped: boolean;
  skip_reason: string | null;
};

export async function backupXubeiAllChats(
  allowLarge: boolean,
  timeoutSec: number,
  maxBytes?: number,
): Promise<XubeiBackupOutcome> {
  return await invoke('xubei_backup_all_chats', {
    maxBytes: maxBytes ?? null,
    allowLarge,
    timeoutSec,
  });
}

/** 导入对话备份的结果（管家 :283-350） */
export type XubeiImportOutcome = {
  ok: boolean;
  imported: string | null;
  safety: string | null;
  message: string;
};

export async function importXubeiLatestChat(
  filename?: string | null,
): Promise<XubeiImportOutcome> {
  return await invoke('xubei_import_latest_chat', { filename: filename ?? null });
}

/** 删除指定对话备份，只允许传备份文件名（管家 :530-546） */
export async function deleteXubeiBackup(filename: string): Promise<boolean> {
  return await invoke('xubei_delete_backup', { filename });
}

/** 重置会话网络设置（清除代理，重置前自动备份，管家 :393-432） */
export async function resetXubeiSessionNetwork(): Promise<Record<string, unknown>> {
  return await invoke('xubei_reset_session_network');
}

/** 从备份恢复会话网络设置（管家 :435-484） */
export async function restoreXubeiSessionNetwork(): Promise<Record<string, unknown>> {
  return await invoke('xubei_restore_session_network');
}

/** 当前网络/代理设置键值（管家 :549-562），未设置的键不出现在结果里 */
export async function getXubeiNetworkSettings(): Promise<Record<string, unknown>> {
  return await invoke('xubei_get_network_settings');
}
