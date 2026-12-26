/**
 * 无忧小助手 (nirvana) 前端服务层。
 *
 * 封装所有 Tauri invoke 调用，对应原版 50+ IPC 通道。
 * 6 个 IDE：Cursor / Kiro / Qoder / Trae / Warp / Windsurf
 */

import { invoke } from '@tauri-apps/api/core';

// Cockpit 账号池切号（NirvanaConsole 在 Cockpit 集成下使用 Cockpit 账号池）
export const cursorSwitchCockpitAccount = (accountId: string) => invoke<string>('inject_cursor_account', { accountId });

// ──────────────────────────── 通用 ────────────────────────────

export const nirvanaGetPlatform = () => invoke<string>('nirvana_get_platform');
export const nirvanaGetProxyDetection = () => invoke<Record<string, unknown>>('nirvana_get_proxy_detection');
export const nirvanaGetDeviceFingerprint = () => invoke<Record<string, unknown>>('nirvana_get_device_fingerprint');
export const nirvanaReadPreferences = () => invoke<Record<string, unknown>>('nirvana_read_preferences');
export const nirvanaGetPreference = (key: string) => invoke<unknown>('nirvana_get_preference', { key });
export const nirvanaSetPreference = (key: string, value: unknown) => invoke<void>('nirvana_set_preference', { key, value });
export const nirvanaExportSwitchLogs = () => invoke<string>('nirvana_export_switch_logs');

// ──────────────────────────── Cursor ────────────────────────────

export const cursorDetectInstallPath = () => invoke<Record<string, unknown>>('nirvana_cursor_detect_install_path');
export const cursorAccountsList = (filterType?: string) => invoke<unknown[]>('nirvana_cursor_accounts_list', { filterType: filterType ?? null });
export const cursorAccountsStats = () => invoke<Record<string, number>>('nirvana_cursor_accounts_stats');
export const cursorAccountsAdd = (email: string, password: string, refreshToken?: string) => invoke<Record<string, unknown>>('nirvana_cursor_accounts_add', { email, password, refreshToken: refreshToken ?? null });
export const cursorAccountsDelete = (email: string) => invoke<Record<string, unknown>>('nirvana_cursor_accounts_delete', { email });
export const cursorAccountsResetStatus = (emails: string[]) => invoke<Record<string, unknown>>('nirvana_cursor_accounts_reset_status', { emails });
export const cursorAccountsBatchVerify = (accounts: Record<string, unknown>[]) => invoke<Record<string, unknown>>('nirvana_cursor_accounts_batch_verify', { accounts });
export const cursorGetToken = (email: string, password: string) => invoke<Record<string, unknown>>('nirvana_cursor_get_token', { email, password });
export const cursorCleanerGetStatus = () => invoke<Record<string, unknown>>('nirvana_cursor_cleaner_get_status');
export const cursorCleanerRun = () => invoke<Record<string, unknown>>('nirvana_cursor_cleaner_run');
export const cursorRestoreOriginalMachineguid = () => invoke<Record<string, unknown>>('nirvana_cursor_restore_original_machineguid');
export const cursorGetMachineguidBackups = () => invoke<Record<string, unknown>>('nirvana_cursor_get_machineguid_backups');
export const cursorSeamlessCheckSetup = () => invoke<Record<string, unknown>>('nirvana_cursor_seamless_check_setup');
export const cursorSeamlessSetup = () => invoke<Record<string, unknown>>('nirvana_cursor_seamless_setup');
export const cursorSeamlessTeardown = () => invoke<Record<string, unknown>>('nirvana_cursor_seamless_teardown');
export const cursorSeamlessPing = () => invoke<Record<string, unknown>>('nirvana_cursor_seamless_ping');
export const cursorIsRunning = () => invoke<boolean>('nirvana_cursor_is_running');
export const cursorRestart = () => invoke<Record<string, unknown>>('nirvana_cursor_restart');
export const cursorGetLocalAccount = () => invoke<Record<string, unknown>>('nirvana_cursor_get_local_account');
export const cursorGetUsage = (email?: string) => invoke<Record<string, unknown>>('nirvana_cursor_get_usage', { email: email ?? null });
export const cursorBatchGetInfo = () => invoke<Record<string, unknown>>('nirvana_cursor_batch_get_info');
export const cursorBatchGetUsage = () => invoke<Record<string, unknown>>('nirvana_cursor_batch_get_usage');
export const cursorCloudPull = () => invoke<Record<string, unknown>>('nirvana_cursor_cloud_pull');
export const cursorOpenWebsite = (url?: string) => invoke<Record<string, unknown>>('nirvana_cursor_open_website', { url: url ?? null });

// ──────────────────────────── Kiro ────────────────────────────

export const kiroDetectInstallPath = () => invoke<Record<string, unknown>>('nirvana_kiro_detect_install_path');
export const kiroCheckInstallation = () => invoke<Record<string, unknown>>('nirvana_kiro_check_installation');
export const kiroGetLocalAccount = () => invoke<Record<string, unknown>>('nirvana_kiro_get_local_account');
export const kiroGetCachedAccount = () => invoke<Record<string, unknown>>('nirvana_kiro_get_cached_account');
export const kiroSwitchWithToken = (email: string, ssoToken: string, region?: string, accountType?: string) => invoke<Record<string, unknown>>('nirvana_kiro_switch_with_token', { email, ssoToken, region: region ?? null, accountType: accountType ?? null });
export const kiroBatchVerify = (accounts: Record<string, unknown>[]) => invoke<Record<string, unknown>>('nirvana_kiro_batch_verify', { accounts });
export const kiroExtractToken = () => invoke<Record<string, unknown>>('nirvana_kiro_extract_token');
export const kiroVerifyToken = (token?: string) => invoke<Record<string, unknown>>('nirvana_kiro_verify_token', { token: token ?? null });
export const kiroRefreshToken = (refreshToken?: string, clientId?: string, clientSecret?: string) => invoke<Record<string, unknown>>('nirvana_kiro_refresh_token', { refreshToken: refreshToken ?? null, clientId: clientId ?? null, clientSecret: clientSecret ?? null });
export const kiroGetUsage = (accessToken?: string, refreshToken?: string, clientId?: string, clientSecret?: string, region?: string) => invoke<Record<string, unknown>>('nirvana_kiro_get_usage', { accessToken: accessToken ?? null, refreshToken: refreshToken ?? null, clientId: clientId ?? null, clientSecret: clientSecret ?? null, region: region ?? null });
export const kiroCleanerRun = () => invoke<Record<string, unknown>>('nirvana_kiro_cleaner_run');
export const kiroRestoreOriginalMachineid = () => invoke<Record<string, unknown>>('nirvana_kiro_restore_original_machineid');
export const kiroPullAccount = (accountType?: string) => invoke<Record<string, unknown>>('nirvana_kiro_pull_account', { accountType: accountType ?? null });
export const kiroDebugConfigFiles = () => invoke<Record<string, unknown>>('nirvana_kiro_debug_config_files');
export const kiroRegistrationStart = (email: string) => invoke<Record<string, unknown>>('nirvana_kiro_registration_start', { email });
export const kiroRegistrationWaitCallback = () => invoke<Record<string, unknown>>('nirvana_kiro_registration_wait_callback');
export const kiroRegistrationCancel = () => invoke<Record<string, unknown>>('nirvana_kiro_registration_cancel');
export const kiroRegistrationStatus = () => invoke<Record<string, unknown>>('nirvana_kiro_registration_status');
export const kiroAccountsList = (filterType?: string) => invoke<unknown[]>('nirvana_kiro_accounts_list', { filterType: filterType ?? null });
export const kiroAccountsDelete = (email: string) => invoke<Record<string, unknown>>('nirvana_kiro_accounts_delete', { email });

// ──────────────────────────── Qoder ────────────────────────────

export const qoderDetectInstallPath = () => invoke<Record<string, unknown>>('nirvana_qoder_detect_install_path');
export const qoderGetLocalAccount = () => invoke<Record<string, unknown>>('nirvana_qoder_get_local_account');
export const qoderSwitch = (email: string, token: string) => invoke<Record<string, unknown>>('nirvana_qoder_switch', { email, token });
export const qoderGetUsage = () => invoke<Record<string, unknown>>('nirvana_qoder_get_usage');
export const qoderHealthCheck = () => invoke<Record<string, unknown>>('nirvana_qoder_health_check');
export const qoderIsRunning = () => invoke<boolean>('nirvana_qoder_is_running');
export const qoderCleanerRun = () => invoke<Record<string, unknown>>('nirvana_qoder_cleaner_run');
export const qoderGetPublicIp = () => invoke<Record<string, unknown>>('nirvana_qoder_get_public_ip');
export const qoderListNics = () => invoke<Record<string, unknown>>('nirvana_qoder_list_nics');
export const qoderGetCurrentFingerprint = () => invoke<Record<string, unknown>>('nirvana_qoder_get_current_fingerprint');
export const qoderCheckSideload = () => invoke<Record<string, unknown>>('nirvana_qoder_check_sideload');
export const qoderDeploySideload = () => invoke<Record<string, unknown>>('nirvana_qoder_deploy_sideload');
export const qoderRestoreOfficial = () => invoke<Record<string, unknown>>('nirvana_qoder_restore_official');
export const qoderHasConversationBackup = () => invoke<Record<string, unknown>>('nirvana_qoder_has_conversation_backup');
export const qoderAccountsList = (filterType?: string) => invoke<unknown[]>('nirvana_qoder_accounts_list', { filterType: filterType ?? null });
export const qoderAccountsDelete = (email: string) => invoke<Record<string, unknown>>('nirvana_qoder_accounts_delete', { email });

// ──────────────────────────── Trae ────────────────────────────

export const traeDetectInstallPath = () => invoke<Record<string, unknown>>('nirvana_trae_detect_install_path');
export const traeDetectEdition = () => invoke<Record<string, unknown>>('nirvana_trae_detect_edition');
export const traeGetLocalAccount = () => invoke<Record<string, unknown>>('nirvana_trae_get_local_account');
export const traeSwitchWithToken = (email: string, token: string) => invoke<Record<string, unknown>>('nirvana_trae_switch_with_token', { email, token });
export const traePullAccount = (accountType?: string, usePoints?: boolean) =>
  invoke<Record<string, unknown>>('nirvana_trae_pull_account', {
    accountType: accountType ?? null,
    // 默认订阅拉号：本机无忧积分常为 0；需要积分时由 UI 显式传 true
    usePoints: usePoints ?? false,
  });
export const traeBatchVerify = (accounts: Record<string, unknown>[]) => invoke<Record<string, unknown>>('nirvana_trae_batch_verify', { accounts });
export const traeQueryLocalQuota = () => invoke<Record<string, unknown>>('nirvana_trae_query_local_quota');
export const traeQueryQuota = (token?: string) => invoke<Record<string, unknown>>('nirvana_trae_query_quota', { token: token ?? null });
export const traeCacheGet = (key: string) => invoke<Record<string, unknown>>('nirvana_trae_cache_get', { key });
export const traeCacheSet = (key: string, value: string) => invoke<Record<string, unknown>>('nirvana_trae_cache_set', { key, value });
export const traeCacheDelete = (key: string) => invoke<Record<string, unknown>>('nirvana_trae_cache_delete', { key });
export const traeCacheList = () => invoke<Record<string, unknown>>('nirvana_trae_cache_list');

// ──────────────────────── TraePool 拉号源 ────────────────────────
// TraePool 桌面端的「拉号」= 向它的服务端 lease 一个已注册好的账号（毫秒级，不开浏览器）。
export const traepoolPullAccount = (region?: string, force = false) =>
  invoke<Record<string, unknown>>('traepool_trae_pull_account', { region: region ?? null, force });
// 真换号 = 官方「弃用并换号」：abandon 旧号 → lease 新号。
// force=true 表示用户已确认未达用量门槛仍要换；冷却/封禁期内后端会硬拦（服务端必判违规）。
// region 对齐官方「区域偏好」：不传=自动，或 'US' / 'SG'。
export const traepoolSwitchAccount = (force = false, region?: string) =>
  invoke<Record<string, unknown>>('traepool_trae_switch_account', { force, region: region ?? null });
export const traepoolStatus = () => invoke<Record<string, unknown>>('traepool_trae_status');
export const traepoolGetConfig = () => invoke<Record<string, unknown>>('traepool_trae_get_config');
export const traepoolSetConfig = (payload: { serverUrl?: string; code?: string; machineId?: string }) =>
  invoke<Record<string, unknown>>('traepool_trae_set_config', {
    serverUrl: payload.serverUrl ?? null,
    code: payload.code ?? null,
    machineId: payload.machineId ?? null,
  });
export const traeCleanerRun = () => invoke<Record<string, unknown>>('nirvana_trae_cleaner_run');
export const traeAccountsList = (filterType?: string) => invoke<unknown[]>('nirvana_trae_accounts_list', { filterType: filterType ?? null });
export const traeAccountsDelete = (email: string) => invoke<Record<string, unknown>>('nirvana_trae_accounts_delete', { email });

// ──────────────────────────── Warp ────────────────────────────

export const warpDetectInstallPath = () => invoke<Record<string, unknown>>('nirvana_warp_detect_install_path');
export const warpGetLocalAccount = () => invoke<Record<string, unknown>>('nirvana_warp_get_local_account');
export const warpSwitchAccount = (email: string, token: string) => invoke<Record<string, unknown>>('nirvana_warp_switch_account', { email, token });
export const warpBatchVerify = (accounts: Record<string, unknown>[]) => invoke<Record<string, unknown>>('nirvana_warp_batch_verify', { accounts });
export const warpVerifyToken = (token?: string) => invoke<Record<string, unknown>>('nirvana_warp_verify_token', { token: token ?? null });
export const warpSmartImportCheck = () => invoke<Record<string, unknown>>('nirvana_warp_smart_import_check');
export const warpForceClean = () => invoke<Record<string, unknown>>('nirvana_warp_force_clean');
export const warpRestoreMachineGuid = () => invoke<Record<string, unknown>>('nirvana_warp_restore_machine_guid');
export const warpAccountsList = (filterType?: string) => invoke<unknown[]>('nirvana_warp_accounts_list', { filterType: filterType ?? null });
export const warpAccountsDelete = (email: string) => invoke<Record<string, unknown>>('nirvana_warp_accounts_delete', { email });

// ──────────────────────────── Windsurf ────────────────────────────

export const windsurfDetectInstallPath = () => invoke<Record<string, unknown>>('nirvana_windsurf_detect_install_path');
export const windsurfGetLocalAccount = () => invoke<Record<string, unknown>>('nirvana_windsurf_get_local_account');
export const windsurfBatchVerify = (accounts: Record<string, unknown>[]) => invoke<Record<string, unknown>>('nirvana_windsurf_batch_verify', { accounts });
export const windsurfVerifyApikey = (apiKey?: string) => invoke<Record<string, unknown>>('nirvana_windsurf_verify_apikey', { apiKey: apiKey ?? null });
export const windsurfAbortVerify = () => invoke<Record<string, unknown>>('nirvana_windsurf_abort_verify');
export const windsurfAccountsList = (filterType?: string) => invoke<unknown[]>('nirvana_windsurf_accounts_list', { filterType: filterType ?? null });
export const windsurfAccountsDelete = (email: string) => invoke<Record<string, unknown>>('nirvana_windsurf_accounts_delete', { email });
export const windsurfCleanerRun = () => invoke<Record<string, unknown>>('nirvana_windsurf_cleaner_run');
export const windsurfRestoreMachineGuid = () => invoke<Record<string, unknown>>('nirvana_windsurf_restore_machine_guid');

// ──────────────────── Windsurf 高级切号 ────────────────────

export const windsurfSwitcherGetProxy = () => invoke<string | null>('nirvana_windsurf_switcher_get_proxy');
export const windsurfSwitcherVerifyAccount = (email: string, password: string) => invoke<Record<string, unknown>>('nirvana_windsurf_switcher_verify_account', { email, password });
export const windsurfSwitcherSilentLogin = (email: string, password: string) => invoke<Record<string, unknown>>('nirvana_windsurf_switcher_silent_login', { email, password });
export const windsurfSwitcherSilentLoginNoClose = (email: string, password: string) => invoke<Record<string, unknown>>('nirvana_windsurf_switcher_silent_login_no_close', { email, password });
export const windsurfSwitcherByApiKey = (email: string, apiKey: string) => invoke<Record<string, unknown>>('nirvana_windsurf_switcher_by_api_key', { email, apiKey });
export const windsurfSwitcherGetCredits = (email: string, password: string, apiKey?: string) => invoke<Record<string, unknown>>('nirvana_windsurf_switcher_get_credits', { email, password, apiKey: apiKey ?? null });
export const windsurfSwitcherBatchCredits = (pairs: Record<string, unknown>[]) => invoke<Record<string, unknown>>('nirvana_windsurf_switcher_batch_credits', { pairs });

// ──────────────────── Windsurf Firebase 登录 ────────────────────

export const windsurfFirebaseDetectProxy = () => invoke<Record<string, unknown>>('nirvana_windsurf_firebase_detect_proxy');
export const windsurfFirebaseSignIn = (email: string, password: string) => invoke<Record<string, unknown>>('nirvana_windsurf_firebase_sign_in', { email, password });
export const windsurfFirebaseGetApiKey = (idToken: string) => invoke<Record<string, unknown>>('nirvana_windsurf_firebase_get_api_key', { idToken });
export const windsurfFirebaseVerify = (email: string, password: string) => invoke<Record<string, unknown>>('nirvana_windsurf_firebase_verify', { email, password });
export const windsurfFirebaseSilentSwitch = (email: string, password: string) => invoke<Record<string, unknown>>('nirvana_windsurf_firebase_silent_switch', { email, password });
export const windsurfFirebaseGetPaths = () => invoke<string[]>('nirvana_windsurf_firebase_get_paths');
export const windsurfFirebaseFindPath = () => invoke<string | null>('nirvana_windsurf_firebase_find_path');

// ──────────────────── Windsurf Token 刷新 ────────────────────

export const windsurfTokenQuickRefresh = (auth1Token: string) => invoke<Record<string, unknown>>('nirvana_windsurf_token_quick_refresh', { auth1Token });
export const windsurfTokenQuickPostAuth = (auth1Token: string) => invoke<Record<string, unknown>>('nirvana_windsurf_token_quick_post_auth', { auth1Token });

// ──────────────────── MachineGuid 管理 ────────────────────

export const machineGuidRead = () => invoke<Record<string, unknown>>('nirvana_machine_guid_read');
export const machineGuidWrite = (guid: string) => invoke<Record<string, unknown>>('nirvana_machine_guid_write', { guid });
export const machineGuidBackup = () => invoke<Record<string, unknown>>('nirvana_machine_guid_backup');
export const machineGuidRestore = () => invoke<Record<string, unknown>>('nirvana_machine_guid_restore');
export const machineGuidGenerateUuid = () => invoke<string>('nirvana_machine_guid_generate_uuid');
export const machineGuidGenerateRandomSerial = () => invoke<string>('nirvana_machine_guid_generate_random_serial');
export const machineGuidGenerateRandomMac = () => invoke<string>('nirvana_machine_guid_generate_random_mac');

// ──────────────────── 账号健康检查 ────────────────────

export const accountCheckHealth = (account: Record<string, unknown>) => invoke<Record<string, unknown>>('nirvana_account_check_health', { account });
export const accountBatchCheckHealth = (accounts: Record<string, unknown>[], concurrency?: number) => invoke<Record<string, unknown>>('nirvana_account_batch_check_health', { accounts, concurrency: concurrency ?? null });
export const accountGetQuota = (account: Record<string, unknown>) => invoke<Record<string, unknown>>('nirvana_account_get_quota', { account });
export const accountFilter = (accounts: Record<string, unknown>[], provider?: string, emailPattern?: string, excludeBanned?: boolean, excludeExpired?: boolean) => invoke<Record<string, unknown>>('nirvana_account_filter', { accounts, provider: provider ?? null, emailPattern: emailPattern ?? null, excludeBanned: excludeBanned ?? null, excludeExpired: excludeExpired ?? null });
export const accountFindDuplicates = (accounts: Record<string, unknown>[]) => invoke<string[]>('nirvana_account_find_duplicates', { accounts });
export const accountDeduplicate = (accounts: Record<string, unknown>[]) => invoke<Record<string, unknown>>('nirvana_account_deduplicate', { accounts });
export const accountStatistics = (accounts: Record<string, unknown>[]) => invoke<Record<string, unknown>>('nirvana_account_statistics', { accounts });
export const accountValidateApiKey = (apiKey: string, provider: string) => invoke<Record<string, unknown>>('nirvana_account_validate_api_key', { apiKey, provider });
export const accountValidateEmail = (email: string) => invoke<Record<string, unknown>>('nirvana_account_validate_email', { email });
export const accountExportReportMarkdown = (report: Record<string, unknown>) => invoke<string>('nirvana_account_export_report_markdown', { report });
export const accountExportReportJson = (report: Record<string, unknown>) => invoke<Record<string, unknown>>('nirvana_account_export_report_json', { report });
export const accountExportReportCsv = (report: Record<string, unknown>) => invoke<string>('nirvana_account_export_report_csv', { report });

// ──────────────────── 环境清理 ────────────────────

export const envClean = (basePath: string, options?: Record<string, unknown>) => invoke<Record<string, unknown>>('nirvana_env_clean', { basePath, options: options ?? null });
export const envScanCleanable = (basePath: string) => invoke<Record<string, unknown>>('nirvana_env_scan_cleanable', { basePath });
export const envFormatReport = (basePath: string) => invoke<string>('nirvana_env_format_report', { basePath });

// ──────────────────── 剪贴板管理 ────────────────────

export const clipboardCopy = (text: string) => invoke<Record<string, unknown>>('nirvana_clipboard_copy', { text });
export const clipboardPaste = () => invoke<Record<string, unknown>>('nirvana_clipboard_paste');
export const clipboardSerializeAccounts = (accounts: Record<string, unknown>[], format: string) => invoke<string>('nirvana_clipboard_serialize_accounts', { accounts, format });
export const clipboardParseAccounts = () => invoke<Record<string, unknown>>('nirvana_clipboard_parse_accounts');
export const clipboardCopyAccounts = (accounts: Record<string, unknown>[]) => invoke<Record<string, unknown>>('nirvana_clipboard_copy_accounts', { accounts });
export const clipboardComputeSummary = (accounts: Record<string, unknown>[]) => invoke<Record<string, unknown>>('nirvana_clipboard_compute_summary', { accounts });
export const clipboardBatchValidate = (accounts: Record<string, unknown>[]) => invoke<Record<string, unknown>>('nirvana_clipboard_batch_validate', { accounts });

// ──────────────────── Cursor Patch ────────────────────

export const cursorPatchMachineId = () => invoke<Record<string, unknown>>('nirvana_cursor_patch_machine_id');
export const cursorRestoreMainJs = () => invoke<Record<string, unknown>>('nirvana_cursor_restore_main_js');
export const cursorPatchWorkbenchV6 = () => invoke<Record<string, unknown>>('nirvana_cursor_patch_workbench_v6');
export const cursorPatchWorkbenchV7 = () => invoke<Record<string, unknown>>('nirvana_cursor_patch_workbench_v7');
export const cursorPatchCheckSeamless = () => invoke<Record<string, unknown>>('nirvana_cursor_patch_check_seamless');
export const cursorPatchSetupSeamless = () => invoke<Record<string, unknown>>('nirvana_cursor_patch_setup_seamless');
export const cursorPatchTeardownSeamless = () => invoke<Record<string, unknown>>('nirvana_cursor_patch_teardown_seamless');
export const cursorPatchGuidBackupInfo = () => invoke<Record<string, unknown>>('nirvana_cursor_patch_guid_backup_info');
export const cursorPatchRestoreGuid = () => invoke<Record<string, unknown>>('nirvana_cursor_patch_restore_guid');

// ──────────────────── IDE 进程管理 ────────────────────

export const ideIsRunning = (ideType: string) => invoke<boolean>('nirvana_ide_is_running', { ideType });
export const ideShutdown = (ideType: string) => invoke<Record<string, unknown>>('nirvana_ide_shutdown', { ideType });
export const ideLaunch = (ideType: string) => invoke<Record<string, unknown>>('nirvana_ide_launch', { ideType });
export const ideRestart = (ideType: string) => invoke<Record<string, unknown>>('nirvana_ide_restart', { ideType });
export const ideAllStatus = () => invoke<Record<string, unknown>[]>('nirvana_ide_all_status');
export const ideGetVersion = (ideType: string) => invoke<Record<string, unknown>>('nirvana_ide_get_version', { ideType });
export const ideDetectPath = (ideType: string) => invoke<Record<string, unknown>>('nirvana_ide_detect_path', { ideType });
export const ideEnsureStopped = (ideType: string) => invoke<boolean>('nirvana_ide_ensure_stopped', { ideType });

// ──────────────────── 导入/导出 ────────────────────

export const importQuickParse = (text: string, ideType: string) => invoke<Record<string, unknown>[]>('nirvana_import_quick_parse', { text, ideType });
export const importQuickFromFile = (path: string, ideType: string) => invoke<Record<string, unknown>>('nirvana_import_quick_from_file', { path, ideType });
export const exportQuickJson = (accounts: Record<string, unknown>[]) => invoke<string>('nirvana_export_quick_json', { accounts });
export const exportQuickCsv = (accounts: Record<string, unknown>[]) => invoke<string>('nirvana_export_quick_csv', { accounts });
export const exportQuickText = (accounts: Record<string, unknown>[], separator: string) => invoke<string>('nirvana_export_quick_text', { accounts, separator });
export const importSmartDetect = (content: string, ideType: string) => invoke<Record<string, unknown>>('nirvana_import_smart_detect', { content, ideType });
export const importIsValidEmail = (email: string) => invoke<boolean>('nirvana_import_is_valid_email', { email });
export const importIsValidApiKey = (key: string) => invoke<boolean>('nirvana_import_is_valid_api_key', { key });
export const importMaskApiKey = (key: string) => invoke<string>('nirvana_import_mask_api_key', { key });

// ──────────────────── 无感换号 ────────────────────

export const seamlessCheck = () => invoke<Record<string, unknown>>('nirvana_seamless_check');
export const seamlessPatchV7 = () => invoke<Record<string, unknown>>('nirvana_seamless_patch_v7');
export const seamlessTeardown = () => invoke<Record<string, unknown>>('nirvana_seamless_teardown');

// ──────────────────── Nirvana Proxy 桥（Qoder 无感组合） ────────────────────

export type ProxyComboStatus = {
  found: boolean;
  path?: string | null;
  running: boolean;
  settingsPath?: string | null;
  proxyPort?: number;
  proxyPortListening?: boolean;
  qoderSwitchEnabled?: boolean;
  qoderPath?: string | null;
  qoderPathExists?: boolean;
  loggedIn?: boolean;
  clashEnabled?: boolean;
  clashApiUrl?: string | null;
  clashApiReachable: boolean;
  qoderProxyReady: boolean;
  clashIpRotateReady: boolean;
  qoderLocalPoolCount?: number;
  accountsDbPath?: string | null;
  notes: string[];
};

export const proxyDetect = () => invoke<Record<string, unknown>>('nirvana_proxy_detect');
export const proxyLaunch = () => invoke<Record<string, unknown>>('nirvana_proxy_launch');
export const proxyComboStatus = () => invoke<ProxyComboStatus>('nirvana_proxy_combo_status');
export const proxyPrepareQoder = () => invoke<Record<string, unknown>>('nirvana_proxy_prepare_qoder');
export const qoderPullAccount = (accountType?: string, usePoints?: boolean) =>
  invoke<Record<string, unknown>>('nirvana_qoder_pull_account', {
    accountType: accountType ?? null,
    usePoints: usePoints ?? null,
  });
export const proxyFeedWuyouQoder = (accountType?: string, usePoints?: boolean) =>
  invoke<Record<string, unknown>>('nirvana_proxy_feed_wuyou_qoder', {
    accountType: accountType ?? null,
    usePoints: usePoints ?? null,
  });

// ──────────────────── Cursor IPC 高级 ────────────────────

export const cursorIpcAccountsList = (filterType?: string) => invoke<Record<string, unknown>>('nirvana_cursor_ipc_accounts_list', { filterType: filterType ?? null });
export const cursorIpcAccountsStats = () => invoke<Record<string, unknown>>('nirvana_cursor_ipc_accounts_stats');
export const cursorIpcAccountsAdd = (email: string, password: string, options?: Record<string, unknown>) => invoke<Record<string, unknown>>('nirvana_cursor_ipc_accounts_add', { email, password, options: options ?? null });
export const cursorIpcAccountsDelete = (email: string) => invoke<Record<string, unknown>>('nirvana_cursor_ipc_accounts_delete', { email });
export const cursorIpcCloudPull = () => invoke<Record<string, unknown>>('nirvana_cursor_ipc_cloud_pull');
export const cursorIpcImportWithToken = (email: string, password: string) => invoke<Record<string, unknown>>('nirvana_cursor_ipc_import_with_token', { email, password });
export const cursorIpcAccountsSwitch = (email: string) => invoke<Record<string, unknown>>('nirvana_cursor_ipc_accounts_switch', { email });
export const cursorIpcSwitchWithToken = (email: string, accessToken: string, refreshToken: string) => invoke<Record<string, unknown>>('nirvana_cursor_ipc_switch_with_token', { email, accessToken, refreshToken });
export const cursorIpcBatchVerify = (accounts: Record<string, unknown>[]) => invoke<Record<string, unknown>>('nirvana_cursor_ipc_batch_verify', { accounts });
export const cursorIpcGetUsage = (sessionToken: string) => invoke<Record<string, unknown>>('nirvana_cursor_ipc_get_usage', { sessionToken });
export const cursorIpcBatchGetUsage = (accounts: Record<string, unknown>[]) => invoke<Record<string, unknown>>('nirvana_cursor_ipc_batch_get_usage', { accounts });
export const cursorIpcBatchGetInfo = (accounts: Record<string, unknown>[]) => invoke<Record<string, unknown>>('nirvana_cursor_ipc_batch_get_info', { accounts });
export const cursorIpcResetStatus = (emails: string[]) => invoke<Record<string, unknown>>('nirvana_cursor_ipc_reset_status', { emails });
export const cursorIpcCleanerStatus = () => invoke<Record<string, unknown>>('nirvana_cursor_ipc_cleaner_status');
