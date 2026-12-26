import { useCallback, useEffect, useRef, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { listen, type UnlistenFn } from '@tauri-apps/api/event';
import { confirm as confirmDialog } from '@tauri-apps/plugin-dialog';
import {
  ArrowLeftRight,
  CloudDownload,
  FolderOpen,
  KeyRound,
  LogOut,
  RotateCcw,
  Send,
  Shield,
  Syringe,
  Trash2,
  UserRound,
} from 'lucide-react';
import * as cursorService from '../services/cursorService';
import type { RenewalProgramStatus } from '../services/cursorService';

export type RenewalProgram = 'assistant' | 'xubei';

export type RenewalConsoleMessage = {
  tone: 'success' | 'error' | 'info';
  text: string;
};

type CursorRenewalConsoleProps = {
  onMessage: (message: RenewalConsoleMessage | null) => void;
  onTagFilter?: (tags: string[]) => void;
  onAccountsChanged?: () => Promise<void>;
  /**
   * WP-7 / F3：keep-alive 下本页是否当前可见（父级 `hidden` 与之同步）。
   * 不可见时不跑定时刷新 —— 隐藏页每 3s 打一次后端是纯浪费（F3 明确要求
   * 定时刷新不引起明显 CPU/IO 上升）。可见性恢复时立即补一次。
   */
  pageActive?: boolean;
};

type ProgramActionState = {
  pulling: boolean;
  seamless: boolean;
};

/**
 * WP-6 / E1：非主路径操作的结果模态。
 *
 * 只有调用 `showResult()` 的路径会弹（成功与失败都弹），并在 JSX 末尾
 * `resultModal` 块里真实渲染 —— 不是只写 state 不渲染的死代码。
 * 无感换号主路径成功（E2）不调用 `showResult()`，只走 `onMessage` 轻反馈。
 */
type ResultModal = {
  tone: 'success' | 'error' | 'info';
  title: string;
  text: string;
};

/**
 * WP-7 / F2：定时刷新周期（毫秒）。
 *
 * 取 3000ms 而不是原版 7s：本组件的定时刷新只 invoke `get_renewal_console_status`，
 * 该命令在 `renewal_console_status.rs:71` 有 1000ms TTL 缓存、进程扫描有 1500ms TTL，
 * 所以一个周期里**至多**触发一次真实采集，其余命中缓存直接返回。
 * 缓存未命中时真实采集仍会发生 —— 因此本定时器是「廉价轮询」，
 * **不是**事件驱动，也不得宣称「零成本」。F1 的「一个周期内自动反映」
 * 主要靠 `accounts:refresh` / `accounts:changed` 事件即时触发，定时器只是兜底。
 */
const CONSOLE_STATUS_POLL_MS = 3000;

const PROGRAM_META: Record<
  RenewalProgram,
  { label: string; icon: typeof Shield; tagPull: string; tagSeamless: string }
> = {
  assistant: {
    label: '续杯助手',
    icon: KeyRound,
    tagPull: '续杯助手拉号',
    tagSeamless: '续杯助手无感换号',
  },
  xubei: {
    label: '续杯管家',
    icon: Shield,
    tagPull: '续杯拉号',
    tagSeamless: '续杯无感换号',
  },
};

function ToggleRow({
  label,
  checked,
  onChange,
  disabled,
  actionId,
}: {
  label: string;
  checked: boolean;
  onChange: (next: boolean) => void;
  disabled?: boolean;
  actionId?: string;
}) {
  return (
    <label className={`renewal-toggle-row${disabled ? ' is-disabled' : ''}`}>
      <span>{label}</span>
      <span className="renewal-toggle">
        <input
          type="checkbox"
          checked={checked}
          disabled={disabled}
          data-action-id={actionId}
          aria-label={label}
          onChange={(e) => onChange(e.target.checked)}
        />
        <span className="renewal-toggle-slider" aria-hidden="true" />
      </span>
    </label>
  );
}

export function CursorRenewalConsole({
  onMessage,
  onTagFilter,
  onAccountsChanged,
  pageActive = true,
}: CursorRenewalConsoleProps) {
  const { t } = useTranslation();
  const [program, setProgram] = useState<RenewalProgram>('xubei');
  const [actionState, setActionState] = useState<Record<RenewalProgram, ProgramActionState>>({
    assistant: { pulling: false, seamless: false },
    xubei: { pulling: false, seamless: false },
  });

  const [xubeiToggles, setXubeiToggles] = useState({
    seamlessActive: false,
    autoEnableAutoSwitch: false,
    autoSwitch: false,
    autoMachineId: true,
    autoContinue: true,
    scheduledPullEnabled: false,
  });
  const [getTokenStatus, setGetTokenStatus] = useState<string | null>(null);
  const [programStatus, setProgramStatus] = useState<RenewalProgramStatus | null>(null);
  const [defaultCursorEmail, setDefaultCursorEmail] = useState<string | null>(null);
  const [renewalSyncHint, setRenewalSyncHint] = useState<string | null>(null);
  const [cardKeyInput, setCardKeyInput] = useState('');
  const [cardKeyStatus, setCardKeyStatus] = useState<string | null>(null);
  const [cardKeyLoading, setCardKeyLoading] = useState(false);
  const [showChangePasswordModal, setShowChangePasswordModal] = useState(false);
  const [showLogoutConfirmModal, setShowLogoutConfirmModal] = useState(false);
  const [showRecommendedVersionModal, setShowRecommendedVersionModal] = useState(false);
  const [showSendSettingsModal, setShowSendSettingsModal] = useState(false);
  const [sendAutoText, setSendAutoText] = useState('');
  const [sendManualText, setSendManualText] = useState('');
  const [sendDelaySec, setSendDelaySec] = useState(0);
  const [sendSettingsSubmitting, setSendSettingsSubmitting] = useState(false);
  /** 打开对话框后异步取数期间的加载态：此时禁用保存按钮。 */
  const [sendSettingsLoading, setSendSettingsLoading] = useState(false);
  const [resultModal, setResultModal] = useState<ResultModal | null>(null);
  const [localAction, setLocalAction] = useState<string | null>(null);
  const [changePasswordSubmitting, setChangePasswordSubmitting] = useState(false);
  const [logoutSubmitting, setLogoutSubmitting] = useState(false);
  /** WP-7 / F1：跨页联动状态行。三种来源（定时 / accounts:refresh / accounts:changed）
   *  都会写它，并在 JSX 里真实渲染（`data-action-id="cursor-renewal-sync-status"`）。 */
  const [syncState, setSyncState] = useState<{ at: number; source: string } | null>(null);
  const [oldPassword, setOldPassword] = useState('');
  const [newPassword, setNewPassword] = useState('');
  const [confirmNewPassword, setConfirmNewPassword] = useState('');

  const closePasswordModal = useCallback(() => {
    setShowChangePasswordModal(false);
    setOldPassword('');
    setNewPassword('');
    setConfirmNewPassword('');
  }, []);

  const closeLogoutModal = useCallback(() => {
    setShowLogoutConfirmModal(false);
  }, []);

  const closeRecommendedVersionModal = useCallback(() => {
    setShowRecommendedVersionModal(false);
  }, []);

  const closeSendSettingsModal = useCallback(() => {
    setShowSendSettingsModal(false);
  }, []);

  /**
   * WP-6 / E1：结果模态 + 轻提示同源。
   *
   * 每次弹结果时**同时**仍会写一条 `onMessage`（上层 message-bar），
   * 因此本 tab 被 `hidden` 隐藏 / 切走页面时不会丢信息；
   * 模态在本文件末尾的 `resultModal` 块渲染，需要用户点「确定」才关闭。
   */
  const showResult = useCallback(
    (tone: ResultModal['tone'], text: string, opts?: { modal?: boolean }) => {
      onMessage({ tone, text });
      if (opts?.modal !== false) {
        setResultModal({
          tone,
          title:
            tone === 'error'
              ? t('cursor.renewalConsole.resultTitleError', '操作失败')
              : tone === 'success'
                ? t('cursor.renewalConsole.resultTitleSuccess', '操作成功')
                : t('cursor.renewalConsole.resultTitleInfo', '提示'),
          text,
        });
      }
    },
    [onMessage, t],
  );

  const closeResultModal = useCallback(() => {
    setResultModal(null);
  }, []);

  /**
   * 打开「自动发送设置」对话框：**先弹窗**（进入加载态），再异步取数填入。
   *
   * 本项目用 `data-action-id` 做应用内自动化：点按钮后对话框必须出现才算操作成功，
   * 所以这里不能「取数成功才 setShow…」——取数失败时对话框要保留，
   * 用 `onMessage` 显示错误、字段留空值，让用户可重试或关闭。
   */
  const openSendSettingsModal = useCallback(async () => {
    // 先清为默认/空值并弹窗（避免上次残留值误导），取数成功后再覆盖。
    setSendAutoText('');
    setSendManualText('');
    setSendDelaySec(0);
    setShowSendSettingsModal(true);
    setSendSettingsLoading(true);
    try {
      const settings = await cursorService.getXubeiSendSettings();
      setSendAutoText(settings.autoText);
      setSendManualText(settings.manualText);
      setSendDelaySec(settings.delaySec);
    } catch (error) {
      onMessage({ tone: 'error', text: String(error) });
    } finally {
      setSendSettingsLoading(false);
    }
  }, [onMessage]);

  const submitSendSettings = useCallback(async () => {
    setSendSettingsSubmitting(true);
    try {
      await cursorService.saveXubeiSendSettings(sendAutoText, sendManualText, sendDelaySec);
      onMessage({ tone: 'success', text: '自动发送设置已保存' });
      setShowSendSettingsModal(false);
    } catch (error) {
      // 后端对越界延迟返回错误字符串，原样透出（含 0–600 区间说明）。
      onMessage({ tone: 'error', text: String(error) });
    } finally {
      setSendSettingsSubmitting(false);
    }
  }, [sendAutoText, sendManualText, sendDelaySec, onMessage]);

  const refreshConsoleStatus = useCallback(async () => {
    try {
      const status = await cursorService.getRenewalConsoleStatus();
      setDefaultCursorEmail(status.defaultCursorCachedEmail);
      const forProgram = status.programs.find((p) => p.program === program) ?? null;
      setProgramStatus(forProgram);
      if (program === 'xubei' && forProgram) {
        // WP-5 / D2：只在 prefsReadable 时才把后端值当作事实写进开关。
        // 读失败时保持既有值并让开关禁用（prefsReadable=false），不伪造 false。
        if (forProgram.prefsReadable !== false) {
          setXubeiToggles({
            seamlessActive: forProgram.seamlessEnabled,
            autoEnableAutoSwitch: forProgram.autoEnableAutoSwitch ?? false,
            autoSwitch: forProgram.autoSwitch,
            autoMachineId: forProgram.autoResetMachine ?? true,
            autoContinue: forProgram.autoSendContinue ?? true,
            scheduledPullEnabled: forProgram.scheduledPullEnabled ?? false,
          });
        }
        // WP-4 / C3：get-token 已含在 collect 结果里，不再二次 invoke
        setGetTokenStatus(
          forProgram.getTokenEmail
            ? `get-token 就绪 · 邮箱 ${forProgram.getTokenEmail}`
            : 'get-token 未就绪',
        );
      }
    } catch {
      setProgramStatus(null);
    }
  }, [program]);

  /**
   * WP-7 / F2：refreshConsoleStatus 的最新引用。
   * 事件回调与定时器都不该因为 `program` 变化而重建监听，否则每次切程序都会
   * 重新 unlisten/listen，事件可能在空窗期丢失。用 ref 持有最新函数即可。
   */
  const refreshConsoleStatusRef = useRef(refreshConsoleStatus);
  useEffect(() => {
    refreshConsoleStatusRef.current = refreshConsoleStatus;
  }, [refreshConsoleStatus]);

  useEffect(() => {
    let cancelled = false;
    // WP-4 / C4：进页先异步补齐状态；外部 sync 并行，不串进首屏等待链
    void (async () => {
      if (!cancelled) {
        await refreshConsoleStatus();
      }
    })();
    void (async () => {
      try {
        const sync = await cursorService.syncRenewalAppsAutoUpdate(false);
        if (cancelled) return;
        const pickVer = (raw: Record<string, unknown> | null) =>
          (typeof raw?.localVersion === 'string' && raw.localVersion) ||
          (typeof raw?.local_version === 'string' && raw.local_version) ||
          null;
        const xubeiVer = pickVer((sync.report?.xubei ?? null) as Record<string, unknown> | null);
        const assistantVer = pickVer((sync.report?.assistant ?? null) as Record<string, unknown> | null);
        const parts: string[] = [];
        if (xubeiVer) parts.push(`管家 ${xubeiVer}`);
        if (assistantVer) parts.push(`助手 ${assistantVer}`);
        if (parts.length) {
          setRenewalSyncHint(`续费程序已同步 · ${parts.join(' · ')}`);
        } else if (sync.error) {
          setRenewalSyncHint(`自动更新: ${sync.error}`);
        }
      } catch {
        if (!cancelled) setRenewalSyncHint(null);
      }
    })();
    return () => {
      cancelled = true;
    };
  }, [refreshConsoleStatus]);

  /**
   * WP-7 / F1：事件驱动的跨页联动刷新。
   *
   * - `accounts:refresh`（`websocket.rs:382` 广播，`xubei_auto_switch_driver.rs:496` 换号后 emit）
   * - `accounts:changed`（`commands/cursor.rs:7-16` 只在 Cursor 平台写盘后 emit，带 platformId）
   *
   * 两条都是**真实事件链路**：后端 emit → 本组件 listen → 立即重拉状态 → 渲染。
   * 定时器（下方 F2）只是事件缺失时的兜底，不冒充事件驱动。
   */
  useEffect(() => {
    let cancelled = false;
    let unlistenRefresh: UnlistenFn | undefined;
    let unlistenChanged: UnlistenFn | undefined;

    const applyRefresh = (source: string, notifyParent: boolean) => {
      if (cancelled) return;
      setSyncState({ at: Date.now(), source });
      void refreshConsoleStatusRef.current();
      // accounts:changed 父级（useProviderAccountsPage.ts:1230）已自行重拉全表，
      // 这里不再重复触发，避免一次事件打两轮 ~4000 账号的重扫。
      if (notifyParent) {
        void onAccountsChanged?.();
      }
    };

    void listen<string | Record<string, unknown>>('accounts:refresh', (event) => {
      const raw = event.payload;
      const source =
        typeof raw === 'string'
          ? raw
          : typeof (raw as Record<string, unknown>)?.source === 'string'
            ? String((raw as Record<string, unknown>).source)
            : 'accounts:refresh';
      applyRefresh(source, true);
    }).then((fn) => {
      if (cancelled) fn();
      else unlistenRefresh = fn;
    });

    void listen<{ platformId?: string } | null>('accounts:changed', (event) => {
      // 只吃 Cursor 平台的变更；事件本身带 platformId（commands/cursor.rs:7-16）
      if (event.payload?.platformId !== 'cursor') return;
      applyRefresh('accounts:changed', false);
    }).then((fn) => {
      if (cancelled) fn();
      else unlistenChanged = fn;
    });

    return () => {
      cancelled = true;
      unlistenRefresh?.();
      unlistenChanged?.();
    };
  }, [onAccountsChanged]);

  /**
   * WP-7 / F2：定时刷新（廉价轮询，非事件替代）。
   *
   * 只 invoke `get_renewal_console_status`，后端 1000ms TTL 会吃掉同周期内的重复采集。
   * 页面不可见（keep-alive 隐藏）时不跑 —— F3 要求不引起无谓 CPU/IO。
   */
  useEffect(() => {
    if (!pageActive) return;
    const timer = window.setInterval(() => {
      setSyncState({ at: Date.now(), source: '定时刷新' });
      void refreshConsoleStatusRef.current();
    }, CONSOLE_STATUS_POLL_MS);
    return () => {
      window.clearInterval(timer);
    };
  }, [pageActive]);

  /**
   * WP-7 / F2：从隐藏切回可见时立即补一次，避免「隐藏期间落后、切回来要等一个周期」。
   */
  const wasPageActiveRef = useRef(pageActive);
  useEffect(() => {
    const becameVisible = pageActive && !wasPageActiveRef.current;
    wasPageActiveRef.current = pageActive;
    if (!becameVisible) return;
    setSyncState({ at: Date.now(), source: '切回本页' });
    void refreshConsoleStatusRef.current();
  }, [pageActive]);

  const setProgramAction = useCallback(
    (target: RenewalProgram, key: keyof ProgramActionState, value: boolean) => {
      setActionState((prev) => ({
        ...prev,
        [target]: { ...prev[target], [key]: value },
      }));
    },
    [],
  );

  /**
   * WP-5 / D1：非 xubei 程序没有可接的后端时，**禁用按钮并说明原因**。
   * 旧实现弹「{{name}} 功能解包复刻中，即将接入」——那是拿提示冒充可用，已移除。
   */
  const handleUnsupported = useCallback(
    (programKey: RenewalProgram, action: string) => {
      showResult(
        'error',
        `${PROGRAM_META[programKey].label} 的「${action}」当前无可用后端，按钮已禁用：Cockpit 未实现该程序的云端协议（详见续杯状态 backendReady / note）。`,
      );
    },
    [showResult],
  );

  const handlePull = useCallback(
    async (target: RenewalProgram) => {
      if (target !== 'xubei') {
        handleUnsupported(target, t('cursor.renewalConsole.pull', '拉号'));
        return;
      }
      setProgramAction('xubei', 'pulling', true);
      setLocalAction(t('cursor.renewalConsole.statusLinePulling', '正在云端拉号（只进账号池，不写入当前 Cursor）…'));
      onMessage({
        tone: 'info',
        text: t(
          'cursor.xubeiPull.pending',
          '续杯云端拉号中，通常需 1–3 分钟；只进账号池，不会写入当前 Cursor',
        ),
      });
      try {
        const account = await cursorService.pullCursorAccountFromXubei();
        onTagFilter?.([PROGRAM_META.xubei.tagPull]);
        onMessage({
          tone: 'success',
          text: t('cursor.xubeiPull.success', '拉号成功：{{email}}（已进账号池，未写入 Cursor）', {
            email: account.email,
          }),
        });
        await onAccountsChanged?.();
      } catch (error) {
        // WP-6 / E1：失败态必须是模态（对齐原版 showerror），不是一闪而过的轻提示。
        showResult('error', String(error));
      } finally {
        setProgramAction('xubei', 'pulling', false);
        setLocalAction(null);
      }
    },
    [handleUnsupported, onAccountsChanged, onMessage, onTagFilter, setProgramAction, showResult, t],
  );

  const handleXubeiToggle = useCallback(
    async (
      uiKey:
        | 'seamlessActive'
        | 'autoEnableAutoSwitch'
        | 'autoSwitch'
        | 'autoMachineId'
        | 'autoContinue'
        | 'scheduledPullEnabled',
      next: boolean,
    ) => {
      const prefKey: cursorService.XubeiRenewalPrefKey = (
        {
          seamlessActive: 'seamlessEnabled',
          autoEnableAutoSwitch: 'auto_enable_auto_switch',
          autoSwitch: 'autoSwitch',
          autoMachineId: 'autoResetMachine',
          autoContinue: 'autoSendContinue',
          scheduledPullEnabled: 'scheduledPullEnabled',
        } as const
      )[uiKey];
      const previous = xubeiToggles;
      setXubeiToggles((s) => ({ ...s, [uiKey]: next }));
      try {
        const prefs = await cursorService.setXubeiRenewalPref(prefKey, next);
        setXubeiToggles({
          seamlessActive: prefs.seamlessEnabled,
          autoEnableAutoSwitch: prefs.autoEnableAutoSwitch,
          autoSwitch: prefs.autoSwitch,
          autoMachineId: prefs.autoResetMachine,
          autoContinue: prefs.autoSendContinue,
          scheduledPullEnabled: prefs.scheduledPullEnabled,
        });
        // 0041：云端定时拉号已停用。拉号只能由用户明确点击“拉号”按钮触发。
        // 启用无感换号时实际启动本地 wuxian HTTP 服务；关闭时停止
        if (uiKey === 'seamlessActive') {
          if (next) {
            const res = await cursorService.startWuxianSeamlessServer();
            onMessage({
              tone: 'success',
              text: `无感服务已启动 (端口 ${res.port ?? '?'})`,
            });
          } else {
            await cursorService.stopWuxianSeamlessServer();
            onMessage({
              tone: 'info',
              text: '无感服务已停止',
            });
          }
        } else {
          onMessage({
            tone: 'success',
            text: t('cursor.renewalConsole.prefSaved', '续杯开关已写入本机配置'),
          });
        }
        await refreshConsoleStatus();
      } catch (error) {
        setXubeiToggles(previous);
        onMessage({ tone: 'error', text: String(error) });
      }
    },
    [onMessage, refreshConsoleStatus, t, xubeiToggles, handlePull],
  );

  const handleSeamless = useCallback(
    async (target: RenewalProgram) => {
      if (target !== 'xubei') {
        handleUnsupported(target, t('cursor.renewalConsole.seamless', '无感换号'));
        return;
      }
      // 对齐管家原版 gui.py:897（on_seamless）：换号前 askyesno 确认，取消则不动。
      const confirmed = await confirmDialog(
        t(
          'cursor.xubeiSeamlessSwitch.confirm',
          '云端拉号并热替换 Token（不关闭 Cursor）？',
        ),
        {
          title: t('cursor.renewalConsole.seamless', '无感换号'),
          kind: 'info',
        },
      );
      if (!confirmed) return;
      setProgramAction('xubei', 'seamless', true);
      onMessage({
        tone: 'info',
        text: t(
          'cursor.xubeiSeamlessSwitch.pending',
          '续杯无感换号中：云端拉号 + 热替换写入当前 Cursor，通常需 1–3 分钟',
        ),
      });
      try {
        const account = await cursorService.switchCursorAccountFromXubeiSeamless();
        onTagFilter?.([PROGRAM_META.xubei.tagSeamless]);
        // WP-6 / E2：无感换号**主路径成功**保持轻反馈 —— 只更新账号文案 + 状态行，
        // 不弹成功模态、不强制用户再点一次「确定」（对齐原版该路径无每步确认框）。
        onMessage({
          tone: 'success',
          text: t('cursor.xubeiSeamlessSwitch.success', '无感换号成功：{{email}} 已写入当前 Cursor', {
            email: account.email,
          }),
        });
        await onAccountsChanged?.();
        await refreshConsoleStatus();
      } catch (error) {
        // WP-6 / E1：主路径**失败**仍恢复模态（原版失败态是 showerror，不是静默改状态行）。
        showResult('error', String(error));
      } finally {
        setProgramAction('xubei', 'seamless', false);
      }
    },
    [
      handleUnsupported,
      onAccountsChanged,
      onMessage,
      onTagFilter,
      refreshConsoleStatus,
      setProgramAction,
      showResult,
      t,
    ],
  );

  const handlePickCursorPath = useCallback(async () => {
    try {
      const path = await cursorService.pickCursorPath();
      // WP-5 / D3：写完之后必须重新读回来确认「写了且生效」，不能只报「已指定」。
      // 旧实现只弹一句成功提示，而 cursor_path.json 历史上全仓无读取方（写了不读）。
      await refreshConsoleStatus();
      // WP-6 / E1：指定路径是非主路径操作，成功也弹模态（对齐原版 showinfo）。
      showResult(
        'success',
        `已指定 Cursor 路径: ${path}（已回读确认，见下方「指定 Cursor 路径」行）`,
      );
    } catch (error) {
      showResult('error', String(error));
    }
  }, [refreshConsoleStatus, showResult]);

  const [continuing, setContinuing] = useState(false);
  const [resettingMachine, setResettingMachine] = useState(false);
  const [injecting, setInjecting] = useState(false);
  const [restoring, setRestoring] = useState(false);

  const handleManualContinue = useCallback(async () => {
    setContinuing(true);
    try {
      const msg = await cursorService.manualSendContinue();
      onMessage({ tone: 'success', text: msg });
    } catch (error) {
      onMessage({ tone: 'error', text: String(error) });
    } finally {
      setContinuing(false);
    }
  }, [onMessage]);

  const handleResetMachineId = useCallback(async () => {
    setResettingMachine(true);
    try {
      const msg = await cursorService.resetCursorMachineId();
      onMessage({ tone: 'success', text: msg });
    } catch (error) {
      onMessage({ tone: 'error', text: String(error) });
    } finally {
      setResettingMachine(false);
    }
  }, [onMessage]);

  const handleInject = useCallback(async () => {
    setInjecting(true);
    try {
      // 续杯 alone：走 Basic 注入，禁止误接默认 Play 自动换号链
      const msg = await cursorService.injectXubeiBasic(false);
      onMessage({ tone: 'success', text: `注入成功: ${msg}` });
      await refreshConsoleStatus();
    } catch (error) {
      onMessage({ tone: 'error', text: String(error) });
    } finally {
      setInjecting(false);
    }
  }, [onMessage, refreshConsoleStatus]);

  const handleRestore = useCallback(async () => {
    setRestoring(true);
    try {
      const msg = await cursorService.restoreCursorInjection();
      onMessage({ tone: 'success', text: `还原成功: ${msg}` });
      await refreshConsoleStatus();
    } catch (error) {
      onMessage({ tone: 'error', text: String(error) });
    } finally {
      setRestoring(false);
    }
  }, [onMessage, refreshConsoleStatus]);

  // ───────── 对话备份 / 网络设置（管家 other_features.py） ─────────
  const [backupStatus, setBackupStatus] = useState<cursorService.XubeiBackupStatus | null>(null);
  const [backingUp, setBackingUp] = useState(false);
  const [importingChat, setImportingChat] = useState(false);
  const [networkSettings, setNetworkSettings] = useState<Record<string, unknown>>({});
  const [resettingNetwork, setResettingNetwork] = useState(false);
  const [restoringNetwork, setRestoringNetwork] = useState(false);

  const refreshBackupStatus = useCallback(async () => {
    try {
      setBackupStatus(await cursorService.getXubeiBackupStatus());
    } catch (error) {
      onMessage({ tone: 'error', text: String(error) });
    }
  }, [onMessage]);

  const refreshNetworkSettings = useCallback(async () => {
    try {
      setNetworkSettings(await cursorService.getXubeiNetworkSettings());
    } catch (error) {
      onMessage({ tone: 'error', text: String(error) });
    }
  }, [onMessage]);

  const handleBackupAllChats = useCallback(async () => {
    setBackingUp(true);
    setLocalAction('正在备份全部对话（只读，耗时较长）…');
    try {
      const outcome = await cursorService.backupXubeiAllChats(false, 30);
      // 后端提示原样透出：失败时连同 skip_reason 一起显示，不吞错。
      if (outcome.ok) {
        onMessage({ tone: 'success', text: outcome.message });
      } else {
        showResult('error', outcome.skip_reason ?? outcome.message);
      }
      await refreshBackupStatus();
    } catch (error) {
      showResult('error', String(error));
    } finally {
      setBackingUp(false);
      setLocalAction(null);
    }
  }, [onMessage, refreshBackupStatus, setLocalAction, showResult]);

  const handleImportLatestChat = useCallback(async () => {
    setImportingChat(true);
    setLocalAction('正在导入最新对话备份…');
    try {
      const outcome = await cursorService.importXubeiLatestChat(null);
      if (outcome.ok) {
        onMessage({ tone: 'success', text: outcome.message });
      } else {
        showResult('error', outcome.message);
      }
      await refreshBackupStatus();
    } catch (error) {
      showResult('error', String(error));
    } finally {
      setImportingChat(false);
      setLocalAction(null);
    }
  }, [onMessage, refreshBackupStatus, setLocalAction, showResult]);

  const handleResetSessionNetwork = useCallback(async () => {
    setResettingNetwork(true);
    try {
      const result = await cursorService.resetXubeiSessionNetwork();
      const message = typeof result.message === 'string' ? result.message : '';
      if (result.ok === false) {
        showResult('error', message || '重置会话网络设置失败');
      } else {
        onMessage({ tone: 'success', text: message || '已重置 Cursor 会话配置' });
      }
      await refreshNetworkSettings();
      await refreshBackupStatus();
    } catch (error) {
      showResult('error', String(error));
    } finally {
      setResettingNetwork(false);
    }
  }, [onMessage, refreshBackupStatus, refreshNetworkSettings, showResult]);

  const handleRestoreSessionNetwork = useCallback(async () => {
    setRestoringNetwork(true);
    try {
      const result = await cursorService.restoreXubeiSessionNetwork();
      if (result.ok === false) {
        // 后端在「没有可恢复备份」等场景返回 ok=false + error，原样透出原因。
        const reason = typeof result.error === 'string' ? result.error : '';
        showResult('error', reason || '恢复会话网络设置失败');
      } else {
        const message = typeof result.message === 'string' ? result.message : '';
        onMessage({ tone: 'success', text: message || '已恢复会话网络设置' });
      }
      await refreshNetworkSettings();
      await refreshBackupStatus();
    } catch (error) {
      showResult('error', String(error));
    } finally {
      setRestoringNetwork(false);
    }
  }, [onMessage, refreshBackupStatus, refreshNetworkSettings, showResult]);

  // 进入本页/切回可见时采集一次备份与网络设置概况（后端命令无副作用）。
  useEffect(() => {
    if (program !== 'xubei' || !pageActive) return;
    void refreshBackupStatus();
    void refreshNetworkSettings();
  }, [program, pageActive, refreshBackupStatus, refreshNetworkSettings]);

  const handleActivateCardKey = useCallback(async () => {
    if (!cardKeyInput.trim()) {
      onMessage({ tone: 'error', text: '请输入卡密' });
      return;
    }
    setCardKeyLoading(true);
    try {
      const result = await cursorService.activateCardKey(cardKeyInput.trim());
      const msg = (result as Record<string, unknown>)?.message ?? '卡密激活成功';
      setCardKeyStatus(String(msg));
      onMessage({ tone: 'success', text: `卡密激活成功: ${msg}` });
    } catch (error) {
      onMessage({ tone: 'error', text: String(error) });
    } finally {
      setCardKeyLoading(false);
    }
  }, [cardKeyInput, onMessage]);

  const openChangePassword = useCallback(() => {
    setOldPassword('');
    setNewPassword('');
    setConfirmNewPassword('');
    setShowChangePasswordModal(true);
  }, []);

  const submitChangePassword = useCallback(async () => {
    if (!oldPassword || !newPassword || !confirmNewPassword) {
      onMessage({ tone: 'error', text: '请填写全部三项密码' });
      return;
    }
    if (newPassword !== confirmNewPassword) {
      onMessage({ tone: 'error', text: '两次输入的新密码不一致' });
      return;
    }
    if (newPassword.length < 6) {
      onMessage({ tone: 'error', text: '新密码至少 6 位' });
      return;
    }
    setChangePasswordSubmitting(true);
    try {
      const result = await cursorService.changeXubeiPassword(oldPassword, newPassword);
      const msg = (result as Record<string, unknown>)?.message ?? '密码修改成功';
      onMessage({ tone: 'success', text: `修改密码成功: ${msg}` });
      closePasswordModal();
    } catch (error) {
      onMessage({ tone: 'error', text: String(error) });
    } finally {
      setChangePasswordSubmitting(false);
    }
  }, [oldPassword, newPassword, confirmNewPassword, onMessage, closePasswordModal]);

  const openLogoutConfirm = useCallback(() => {
    setShowLogoutConfirmModal(true);
  }, []);

  const submitLogout = useCallback(async () => {
    setLogoutSubmitting(true);
    try {
      const result = await cursorService.logoutXubei();
      const msg = (result as Record<string, unknown>)?.message ?? '已退出登录';
      onMessage({ tone: 'success', text: `退出登录成功: ${msg}` });
      setCardKeyStatus('未登录 · 请先激活卡密');
      closeLogoutModal();
      await refreshConsoleStatus();
    } catch (error) {
      onMessage({ tone: 'error', text: String(error) });
    } finally {
      setLogoutSubmitting(false);
    }
  }, [closeLogoutModal, onMessage, refreshConsoleStatus]);

  const openRecommendedVersion = useCallback(() => {
    setShowRecommendedVersionModal(true);
  }, []);

  useEffect(() => {
    if (program !== 'xubei') return;
    cursorService.verifyCardKey().then((result) => {
      const activated = (result as Record<string, unknown>)?.activated;
      const msg = (result as Record<string, unknown>)?.message;
      if (activated) {
        setCardKeyStatus('卡密已激活');
      } else if (msg) {
        setCardKeyStatus(String(msg));
      }
    }).catch(() => {});
  }, [program]);

  const current = actionState[program];
  const meta = PROGRAM_META[program];
  const ProgramIcon = meta.icon;
  /** WP-5 / D1：三个主按钮是否真有后端可用。状态未取到时按不可用处理，不假装可用。 */
  const renewalBackendReady = programStatus?.backendReady === true;
  /** WP-5 / D2：偏好读不到时开关不得可点——避免「显示关」被用户当成事实去改。 */
  const prefsReadable = programStatus?.prefsReadable === true;

  return (
    <div className="cursor-renewal-console">
      <div className="renewal-program-chips" role="tablist" aria-label={t('cursor.renewalConsole.programs', '续费程序')}>
        {(Object.keys(PROGRAM_META) as RenewalProgram[]).map((key) => {
          const chipMeta = PROGRAM_META[key];
          const ChipIcon = chipMeta.icon;
          return (
            <button
              key={key}
              type="button"
              role="tab"
              aria-selected={program === key}
              className={`renewal-program-chip${program === key ? ' active' : ''}`}
              onClick={() => setProgram(key)}
              data-action-id={`cursor-renewal-program-${key}`}
            >
              <ChipIcon size={16} />
              <span>{chipMeta.label}</span>
            </button>
          );
        })}
      </div>
      <p className="renewal-program-hint">
        {t('cursor.renewalConsole.hint', '与 Cockpit 账号池联动 · 三程序分链互不混用')}
        {defaultCursorEmail ? ` · 默认 Cursor 当前 ${defaultCursorEmail}` : ''}
      </p>
      {renewalSyncHint ? <p className="renewal-program-sync-hint">{renewalSyncHint}</p> : null}

      {/* WP-7 / F1–F2：跨页联动状态行。事件（accounts:refresh / accounts:changed）
          与定时器都会刷新这里的时间与来源，肉眼可判「信息是否滞后」。
          未收到过任何刷新时显示待命文案，不假装已同步。 */}
      <div
        className="renewal-sync-status"
        data-action-id="cursor-renewal-sync-status"
      >
        {syncState
          ? `已同步 · 来源 ${syncState.source} · ${new Date(syncState.at).toLocaleTimeString()}`
          : t('cursor.renewalConsole.syncStatusIdle', '待命 · 尚未收到刷新（进页首次采集完成后更新）')}
      </div>

      <div className="renewal-panel" role="tabpanel">
        <div className="renewal-panel-head">
          <div className="renewal-panel-title">
            <span className="renewal-panel-avatar">
              <ProgramIcon size={18} />
            </span>
            <div>
              <h3>{meta.label}</h3>
              <p>{t('cursor.renewalConsole.panelSubtitle', '解包同级复刻 · 完整功能面板')}</p>
            </div>
          </div>
          {program === 'xubei' && (
            <div className="renewal-panel-user">
              <UserRound size={16} />
              <span>{programStatus?.loginUsername ?? (programStatus?.loggedIn ? '已登录' : '未登录')}</span>
              <button
                type="button"
                className="renewal-link-btn"
                style={{ cursor: 'pointer', opacity: 1 }}
                data-action-id="cursor-renewal-xubei-change-password"
                onClick={() => {
                  void openChangePassword();
                }}
              >
                {t('cursor.renewalConsole.changePassword', '修改密码')}
              </button>
              <button
                type="button"
                className="renewal-link-btn"
                style={{ cursor: 'pointer', opacity: 1 }}
                data-action-id="cursor-renewal-xubei-logout"
                onClick={() => {
                  void openLogoutConfirm();
                }}
              >
                <LogOut size={14} />
                {t('cursor.renewalConsole.logout', '退出登录')}
              </button>
            </div>
          )}
        </div>

        {program === 'xubei' && (
          <>
            <div className="renewal-subcard renewal-version-row">
              <div>
                <span className="renewal-label">{t('cursor.renewalConsole.cursorVersion', '当前 Cursor 版本')}</span>
                <strong>{programStatus?.cursorVersion ?? '—'}</strong>
              </div>
              <div className="renewal-version-actions">
                <button
                  type="button"
                  className="btn btn-primary"
                  disabled={injecting}
                  data-action-id="cursor-renewal-xubei-inject"
                  onClick={() => void handleInject()}
                >
                  <Syringe size={14} />
                  {injecting ? '注入中…' : t('cursor.renewalConsole.inject', '注入')}
                </button>
                <button
                  type="button"
                  className="btn btn-secondary danger-outline"
                  disabled={restoring}
                  data-action-id="cursor-renewal-xubei-restore"
                  onClick={() => void handleRestore()}
                >
                  <RotateCcw size={14} />
                  {restoring ? '还原中…' : t('cursor.renewalConsole.restore', '还原')}
                </button>
                <span className="renewal-status-ok">
                  <span className={`renewal-dot ${programStatus?.injectReady ? 'ok' : ''}`} />
                  {programStatus?.injectReady
                    ? t('cursor.renewalConsole.injectReady', '无感注入已就绪')
                    : t('cursor.renewalConsole.injectPending', '无感注入未就绪')}
                </span>
              </div>
            </div>

            <div className="renewal-quota-row">
              {/* WP-8 / G1–G4：删无条件「无限额度」。仅套餐证据才显示无限；None → 核实中。 */}
              <span
                className={`renewal-badge ${
                  programStatus?.quotaUnlimited === true
                    ? 'success'
                    : typeof programStatus?.usagePercent === 'number'
                      ? 'success'
                      : ''
                }`}
                data-action-id="cursor-renewal-quota-badge"
              >
                {programStatus?.quotaUnlimited === true
                  ? t('cursor.renewalConsole.unlimitedQuota', '无限额度')
                  : typeof programStatus?.usagePercent === 'number'
                    ? t(
                        'cursor.renewalConsole.remainingQuotaPercent',
                        '剩余额度 {{percent}}%',
                        { percent: programStatus.usagePercent },
                      )
                    : t('cursor.renewalConsole.quotaChecking', '额度核实中')}
              </span>
              {programStatus?.expiryHint && (
                <span className="renewal-muted">{programStatus.expiryHint}</span>
              )}
              {programStatus?.quotaSource && (
                <span className="renewal-muted">额度账号来源 {programStatus.quotaSource}</span>
              )}
              {typeof programStatus?.providerDailyLimit === 'number' && (
                <span className="renewal-muted" data-action-id="cursor-renewal-provider-quota">
                  本机卡密快照：{programStatus.providerDailyUsed ?? '—'} / {programStatus.providerDailyLimit}
                  （剩余 {programStatus.providerDailyRemaining ?? '—'}）· {programStatus.providerQuotaSource ?? '本机来源未知'}
                </span>
              )}
              <span className="renewal-muted" data-action-id="cursor-renewal-provider-ledger">
                提供方后台逐笔拉号记录：本应用未接入（未知，以提供方后台为准）
              </span>
              {programStatus?.processRunning && (
                <span className="renewal-muted">续杯管家进程运行中</span>
              )}
            </div>

            <div className="renewal-toggle-grid">
              <ToggleRow
                label={t('cursor.renewalConsole.toggleSeamless', '启用无感换号')}
                checked={xubeiToggles.seamlessActive}
                disabled={!prefsReadable}
                actionId="cursor-renewal-xubei-toggle-seamless"
                onChange={(v) => void handleXubeiToggle('seamlessActive', v)}
              />
              <div>
                <ToggleRow
                  label="自动开启自动换号"
                  checked={xubeiToggles.autoEnableAutoSwitch}
                  disabled={!prefsReadable}
                  actionId="cursor-renewal-xubei-toggle-auto-enable-auto-switch"
                  onChange={(v) => void handleXubeiToggle('autoEnableAutoSwitch', v)}
                />
                {xubeiToggles.seamlessActive === false && (
                  <span
                    className="renewal-muted"
                    data-action-id="cursor-renewal-xubei-auto-enable-hint"
                  >
                    请先开启 激活无感换号
                  </span>
                )}
              </div>
              <ToggleRow
                label={t('cursor.renewalConsole.toggleAutoSwitch', '自动换号（续杯）')}
                checked={xubeiToggles.autoSwitch}
                disabled={!prefsReadable}
                actionId="cursor-renewal-xubei-toggle-auto-switch"
                onChange={(v) => void handleXubeiToggle('autoSwitch', v)}
              />
              <ToggleRow
                label={t('cursor.renewalConsole.toggleMachineId', '自动重置机器码')}
                checked={xubeiToggles.autoMachineId}
                disabled={!prefsReadable}
                actionId="cursor-renewal-xubei-toggle-machine-id"
                onChange={(v) => void handleXubeiToggle('autoMachineId', v)}
              />
              <div className="renewal-cursor-path-row">
                <ToggleRow
                  label={t('cursor.renewalConsole.toggleContinue', '换号后自动发送继续')}
                  checked={xubeiToggles.autoContinue}
                  disabled={!prefsReadable}
                  actionId="cursor-renewal-xubei-toggle-continue"
                  onChange={(v) => void handleXubeiToggle('autoContinue', v)}
                />
                <button
                  type="button"
                  className="btn btn-secondary"
                  data-action-id="cursor-renewal-xubei-send-settings-open"
                  onClick={() => void openSendSettingsModal()}
                >
                  设置
                </button>
              </div>
              <ToggleRow
                label={t(
                  'cursor.renewalConsole.toggleScheduledPull',
                  '定时拉号（已停用，仅手动拉号）',
                )}
                checked={false}
                disabled
                actionId="cursor-renewal-xubei-toggle-scheduled-pull"
                onChange={(v) => void handleXubeiToggle('scheduledPullEnabled', v)}
              />
            </div>

            <div className="renewal-cursor-path-row" data-action-id="cursor-renewal-cursor-path-status">
              <span className="renewal-label">指定 Cursor 路径</span>
              <code>{programStatus?.cursorPathConfigured ?? '未指定'}</code>
              {programStatus?.cursorPathSource && (
                <span className="renewal-muted">来源 {programStatus.cursorPathSource}</span>
              )}
              <span className="renewal-muted">
                {programStatus?.cursorPathActive === true
                  ? '生效中（后续注入/启动解析使用该路径）'
                  : programStatus?.cursorPathConfigured
                    ? '已指定但未生效（目标文件不存在，当前仍回落全局路径）'
                    : '未生效（未指定）'}
              </span>
            </div>

            <div className="renewal-toggle-source" data-action-id="cursor-renewal-toggle-sources">
              <span className="renewal-label">开关取值来源（磁盘实时值）</span>
              <code>
                {programStatus?.prefsReadable === false
                  ? '读取失败 · 状态未知（不显示为关）'
                  : `自动换号=${programStatus?.autoSwitchSource ?? '未知'} · 重置机器码=${
                      programStatus?.autoResetMachineSource ?? '未知'
                    } · 发送继续=${programStatus?.autoSendContinueSource ?? '未知'} · 自动开启自动换号=${
                      programStatus?.autoEnableAutoSwitchSource ?? '未知'
                    }`}
              </code>
            </div>

            <div className="renewal-current-account">
              <span className="renewal-label">{t('cursor.renewalConsole.currentAccount', '当前账号')}</span>
              <code>
                {programStatus?.cursorCurrentEmail ?? '未从默认 Cursor profile 读到'}
              </code>
              {programStatus?.cursorCurrentSource && (
                <span className="renewal-muted">来源 {programStatus.cursorCurrentSource}</span>
              )}
              <span className="renewal-muted">
                最近租到/管家 get-token：{programStatus?.getTokenEmail ?? programStatus?.seamlessEmail ?? '—'}；这不代表当前 Cursor 正在使用。
              </span>
            </div>

            {xubeiToggles.scheduledPullEnabled && (
              <div
                className="renewal-scheduled-pull-result"
                data-action-id="cursor-renewal-scheduled-pull-last-result"
              >
                <span className="renewal-label">
                  {t('cursor.renewalConsole.scheduledPullLastResult', '定时拉号最近结果')}
                </span>
                <code>{programStatus?.scheduledPullLastResult ?? '—'}</code>
              </div>
            )}

            <div className="renewal-scheduled-pull-result" data-action-id="cursor-renewal-pull-stage-status">
              <span className="renewal-label">拉号落点与额度口径</span>
              <code>
                {programStatus?.pullSource ?? '未检测到外部拉号状态'}
                {' · 服务端租约='}{programStatus?.pullServerLease ?? '—'}
                {' · 明文快照='}{programStatus?.pullLocalSnapshot ?? '—'}
                {' · 加密副本='}{programStatus?.pullEncryptedCopy ?? '—'}
                {' · Cockpit 账号池='}{programStatus?.pullCockpitPool ?? '—'}
              </code>
              <span className="renewal-muted">
                最近事件：{programStatus?.pullLastResult ?? '—'}。服务端租约成功不等于当前 Cursor 正在使用；上方数值是本机卡密文件快照，不是提供方后台逐笔记录。
              </span>
            </div>

            <div className="renewal-driver-status" data-action-id="cursor-renewal-xubei-auto-switch-status">
              <span className="renewal-label">
                {t('cursor.renewalConsole.autoSwitchDriverStatus', '续杯自动换号状态')}
              </span>
              <code>
                {programStatus?.autoSwitchPhase ?? '—'}
                {' · '}
                {typeof programStatus?.usagePercent === 'number'
                  ? `${programStatus.usagePercent}%`
                  : t('cursor.renewalConsole.quotaChecking', '额度核实中')}
                {' · '}
                {programStatus?.autoSwitchLastResult
                  ?? t('cursor.renewalConsole.autoSwitchNoResultYet', '尚无结果')}
              </code>
              {programStatus?.autoSwitchLastError && (
                <span className="renewal-muted">错误 {programStatus.autoSwitchLastError}</span>
              )}
              <span className="renewal-muted">
                {programStatus?.autoSwitchScopeNote ??
                  t(
                    'cursor.renewalConsole.autoSwitchScopeNote',
                    '本开关仅管续杯链，与默认页自动换号分账、互不覆盖',
                  )}
              </span>
            </div>

            {/* 对话备份：管家 other_features.py 的备份/导入，Cursor 运行中需先关闭 */}
            <div className="renewal-subcard" data-action-id="cursor-renewal-xubei-backup-section">
              <span className="renewal-label">对话备份</span>
              <div className="renewal-quota-row">
                <span className="renewal-badge" data-action-id="cursor-renewal-xubei-backup-count">
                  备份数量 {backupStatus?.count ?? '—'}
                </span>
                <span className="renewal-muted" data-action-id="cursor-renewal-xubei-backup-latest">
                  最新备份 {backupStatus?.latest ?? '暂无备份'}
                </span>
                <span className="renewal-muted" data-action-id="cursor-renewal-xubei-backup-network-exists">
                  {backupStatus?.hasNetworkBackup ? '存在网络设置备份' : '无网络设置备份'}
                </span>
              </div>
              <div className="renewal-version-actions">
                <span
                  className="renewal-status-ok"
                  data-action-id="cursor-renewal-xubei-backup-cursor-running"
                >
                  <span className={`renewal-dot ${backupStatus?.cursorRunning ? '' : 'ok'}`} />
                  {backupStatus?.cursorRunning
                    ? 'Cursor 正在运行（请先完全退出 Cursor 再备份/导入）'
                    : 'Cursor 未运行'}
                </span>
              </div>
              <div className="renewal-version-actions">
                <button
                  type="button"
                  className="btn btn-primary"
                  disabled={backingUp}
                  data-action-id="cursor-renewal-xubei-backup-run"
                  onClick={() => void handleBackupAllChats()}
                >
                  {backingUp ? '备份中…' : '立即备份全部对话'}
                </button>
                <button
                  type="button"
                  className="btn btn-secondary"
                  disabled={importingChat}
                  data-action-id="cursor-renewal-xubei-backup-import"
                  onClick={() => void handleImportLatestChat()}
                >
                  {importingChat ? '导入中…' : '导入最新对话备份'}
                </button>
              </div>
            </div>

            {/* 网络设置：管家 other_features.py 的会话网络重置/恢复 */}
            <div className="renewal-subcard" data-action-id="cursor-renewal-xubei-network-section">
              <span className="renewal-label">网络设置</span>
              <div className="renewal-version-actions">
                <button
                  type="button"
                  className="btn btn-secondary"
                  disabled={resettingNetwork}
                  data-action-id="cursor-renewal-xubei-network-reset"
                  onClick={() => void handleResetSessionNetwork()}
                >
                  {resettingNetwork ? '重置中…' : '重置会话网络设置'}
                </button>
                <button
                  type="button"
                  className="btn btn-secondary"
                  disabled={restoringNetwork}
                  data-action-id="cursor-renewal-xubei-network-restore"
                  onClick={() => void handleRestoreSessionNetwork()}
                >
                  {restoringNetwork ? '恢复中…' : '恢复会话网络设置'}
                </button>
              </div>
              <span className="renewal-label">当前网络设置</span>
              <code data-action-id="cursor-renewal-xubei-network-values">
                {Object.keys(networkSettings).length === 0
                  ? '无'
                  : Object.entries(networkSettings)
                      .map(([k, v]) => `${k}=${typeof v === 'string' ? v : JSON.stringify(v)}`)
                      .join(' · ')}
              </code>
            </div>

            {/* WP-6 / E4：本地操作状态行 —— 进程中的操作在此持续刷新文案，
                操作结束（finally）清空为常态文案。 */}
            <div
              className="renewal-status-bar renewal-local-action"
              data-action-id="cursor-renewal-local-action-status"
            >
              {localAction ?? t('cursor.renewalConsole.statusLineIdle', '空闲 · 无进行中的操作')}
            </div>
          </>
        )}

        {program === 'assistant' && (
          <div className="renewal-subcard renewal-placeholder-note">
            <p>
              {programStatus?.note ??
                t('cursor.renewalConsole.programNote', '{{name}} 面板按解包 UI 复刻中；拉号/换号/无感换号按钮已就位，后端接入后与管家同级。', {
                  name: meta.label,
                })}
            </p>
            {programStatus?.activeTokenHint && (
              <p className="renewal-muted">active_token {programStatus.activeTokenHint}</p>
            )}
            {programStatus?.processRunning && (
              <p className="renewal-muted">{meta.label} 进程运行中</p>
            )}
          </div>
        )}

        <div className="renewal-primary-actions">
          <button
            type="button"
            className="btn btn-primary renewal-action-btn"
            data-action-id={`cursor-renewal-${program}-pull`}
            disabled={current.pulling || !renewalBackendReady}
            title={renewalBackendReady ? undefined : programStatus?.note ?? undefined}
            onClick={() => void handlePull(program)}
          >
            <CloudDownload size={16} className={current.pulling ? 'loading-spinner' : ''} />
            {t('cursor.renewalConsole.pull', '拉号')}
          </button>
          <button
            type="button"
            className="btn btn-primary renewal-action-btn emphasis"
            data-action-id={`cursor-renewal-${program}-seamless`}
            disabled={current.seamless || !renewalBackendReady}
            title={renewalBackendReady ? undefined : programStatus?.note ?? undefined}
            onClick={() => void handleSeamless(program)}
          >
            <ArrowLeftRight size={16} className={current.seamless ? 'loading-spinner' : ''} />
            {t('cursor.renewalConsole.seamless', '无感换号')}
          </button>
        </div>
        {!renewalBackendReady && (
          <p className="renewal-muted renewal-unsupported-note">
            {programStatus?.note ??
              '当前程序后端未就绪，拉号/无感换号已禁用（不做假提示）。'}
          </p>
        )}

        {program === 'xubei' && (
          <div className="renewal-secondary-actions">
            <button type="button" className="btn btn-secondary" data-action-id="cursor-renewal-pick-path" onClick={() => void handlePickCursorPath()}>
              <FolderOpen size={14} />
              {t('cursor.renewalConsole.cursorPath', '指定Cursor路径')}
            </button>
            <button
              type="button"
              className="btn btn-secondary"
              data-action-id="cursor-renewal-recommended-version"
              onClick={() => {
                void openRecommendedVersion();
              }}
            >
              {t('cursor.renewalConsole.recommendedVersion', '推荐Cursor版本')}
            </button>
            <button
              type="button"
              className="btn btn-secondary"
              data-action-id="cursor-renewal-manual-continue"
              disabled={continuing}
              onClick={() => void handleManualContinue()}
            >
              <Send size={14} />
              {continuing
                ? t('cursor.renewalConsole.manualContinueBusy', '发送中…')
                : t('cursor.renewalConsole.manualContinue', '手动发送继续')}
            </button>
            <button
              type="button"
              className="btn btn-secondary danger-outline"
              data-action-id="cursor-renewal-reset-machine"
              disabled={resettingMachine}
              onClick={() => void handleResetMachineId()}
            >
              <Trash2 size={14} />
              {t('cursor.renewalConsole.resetMachineId', '重置机器码')}
            </button>
          </div>
        )}

        {program === 'xubei' && (
          <div className="renewal-card-key-section">
            <div className="renewal-card-key-row">
              <input
                type="text"
                className="renewal-card-key-input"
                placeholder={t('cursor.renewalConsole.cardKeyPlaceholder', '请输入卡密')}
                value={cardKeyInput}
                onChange={(e) => setCardKeyInput(e.target.value)}
                data-action-id="cursor-renewal-card-key-input"
              />
              <button
                type="button"
                className="btn btn-primary"
                disabled={cardKeyLoading || !cardKeyInput.trim()}
                onClick={() => void handleActivateCardKey()}
                data-action-id="cursor-renewal-activate-card-key"
              >
                {cardKeyLoading ? '…' : t('cursor.renewalConsole.activateCardKey', '激活卡密')}
              </button>
            </div>
            {cardKeyStatus && (
              <span className="renewal-muted renewal-card-key-status">{cardKeyStatus}</span>
            )}
          </div>
        )}

        {program === 'xubei' && getTokenStatus && (
          <div className="renewal-status-bar success">{getTokenStatus}</div>
        )}
      </div>

      {showChangePasswordModal && (
        <div
          className="renewal-modal-overlay"
          role="dialog"
          aria-modal="true"
          aria-label="修改续杯管家密码"
          onClick={(e) => {
            if (e.target === e.currentTarget) closePasswordModal();
          }}
        >
          <div className="renewal-modal-dialog">
            <div className="renewal-modal-header">
              <h4>{t('cursor.renewalConsole.changePassword', '修改密码')}</h4>
              <button
                type="button"
                className="renewal-modal-close"
                aria-label="关闭"
                onClick={() => closePasswordModal()}
              >
                ×
              </button>
            </div>
            <div className="renewal-modal-body">
              <div className="renewal-modal-input-row">
                <label htmlFor="xubei-old-password">当前密码</label>
                <input
                  id="xubei-old-password"
                  type="password"
                  autoComplete="off"
                  value={oldPassword}
                  onChange={(e) => setOldPassword(e.target.value)}
                  placeholder="请输入当前密码"
                />
              </div>
              <div className="renewal-modal-input-row">
                <label htmlFor="xubei-new-password">新密码</label>
                <input
                  id="xubei-new-password"
                  type="password"
                  autoComplete="off"
                  value={newPassword}
                  onChange={(e) => setNewPassword(e.target.value)}
                  placeholder="至少 6 位"
                />
              </div>
              <div className="renewal-modal-input-row">
                <label htmlFor="xubei-confirm-new-password">确认新密码</label>
                <input
                  id="xubei-confirm-new-password"
                  type="password"
                  autoComplete="off"
                  value={confirmNewPassword}
                  onChange={(e) => setConfirmNewPassword(e.target.value)}
                  placeholder="再次输入新密码"
                  onKeyDown={(e) => {
                    if (e.key === 'Enter' && !changePasswordSubmitting) {
                      void submitChangePassword();
                    }
                  }}
                />
              </div>
            </div>
            <div className="renewal-modal-footer">
              <button type="button" className="btn btn-secondary" onClick={() => closePasswordModal()}>
                取消
              </button>
              <button
                type="button"
                className="btn btn-primary"
                disabled={changePasswordSubmitting}
                onClick={() => {
                  void submitChangePassword();
                }}
              >
                {changePasswordSubmitting ? '提交中…' : '确认修改'}
              </button>
            </div>
          </div>
        </div>
      )}

      {showLogoutConfirmModal && (
        <div
          className="renewal-modal-overlay"
          role="alertdialog"
          aria-modal="true"
          aria-label="退出续杯管家登录"
          onClick={(e) => {
            if (e.target === e.currentTarget) closeLogoutModal();
          }}
        >
          <div className="renewal-modal-dialog">
            <div className="renewal-modal-header">
              <h4>{t('cursor.renewalConsole.logout', '退出登录')}</h4>
              <button
                type="button"
                className="renewal-modal-close"
                aria-label="关闭"
                onClick={() => closeLogoutModal()}
              >
                ×
              </button>
            </div>
            <div className="renewal-modal-body">
              <p>
                退出登录会删除本地 <code>auth.json</code>（并备份为 <code>auth.json.bak</code>），
                下次需要重新激活卡密或重新登录。是否继续？
              </p>
            </div>
            <div className="renewal-modal-footer">
              <button type="button" className="btn btn-secondary" onClick={() => closeLogoutModal()}>
                取消
              </button>
              <button
                type="button"
                className="btn btn-primary"
                disabled={logoutSubmitting}
                onClick={() => {
                  void submitLogout();
                }}
                style={{
                  background: logoutSubmitting
                    ? undefined
                    : 'linear-gradient(135deg,#dc2626,#b91c1c)',
                }}
              >
                {logoutSubmitting ? '处理中…' : '确认退出'}
              </button>
            </div>
          </div>
        </div>
      )}

      {showRecommendedVersionModal && (
        <div
          className="renewal-modal-overlay"
          role="dialog"
          aria-modal="true"
          aria-label="推荐 Cursor 版本"
          onClick={(e) => {
            if (e.target === e.currentTarget) closeRecommendedVersionModal();
          }}
        >
          <div className="renewal-modal-dialog">
            <div className="renewal-modal-header">
              <h4>{t('cursor.renewalConsole.recommendedVersion', '推荐Cursor版本')}</h4>
              <button
                type="button"
                className="renewal-modal-close"
                aria-label="关闭"
                onClick={() => closeRecommendedVersionModal()}
              >
                ×
              </button>
            </div>
            <div className="renewal-modal-body">
              <p>
                续杯管家协议签名头中约定的校验版本号，与当前云端 / 本地无感服务校验规则一致即可。
              </p>
              <div className="renewal-modal-version-display">
                <span>推荐版本</span>
                <strong>
                  {programStatus?.recommendedVersion ?? '—'}
                </strong>
              </div>
              <p className="renewal-muted" style={{ fontSize: 12, margin: 0 }}>
                来源：{programStatus?.recommendedVersionSource ?? '未知（后端未提供来源）'}
              </p>
            </div>
            <div className="renewal-modal-footer">
              <button
                type="button"
                className="btn btn-primary"
                onClick={() => closeRecommendedVersionModal()}
              >
                知道了
              </button>
            </div>
          </div>
        </div>
      )}

      {/* 自动发送设置：照抄上方「修改密码」模态结构（overlay/dialog/header/body/footer），
          不新增样式类；两个多行文本用 textarea 内联补齐与既有 input 一致的观感。 */}
      {showSendSettingsModal && (
        <div
          className="renewal-modal-overlay"
          role="dialog"
          aria-modal="true"
          aria-label="自动发送设置"
          data-action-id="cursor-renewal-xubei-send-settings-modal"
          onClick={(e) => {
            if (e.target === e.currentTarget) closeSendSettingsModal();
          }}
        >
          <div className="renewal-modal-dialog">
            <div className="renewal-modal-header">
              <h4>自动发送设置</h4>
              <button
                type="button"
                className="renewal-modal-close"
                aria-label="关闭"
                data-action-id="cursor-renewal-xubei-send-settings-close"
                onClick={() => closeSendSettingsModal()}
              >
                ×
              </button>
            </div>
            <div className="renewal-modal-body">
              <div className="renewal-modal-input-row">
                <label htmlFor="xubei-send-auto-text">自动发送内容</label>
                <textarea
                  id="xubei-send-auto-text"
                  data-action-id="cursor-renewal-xubei-send-settings-auto-text"
                  value={sendAutoText}
                  onChange={(e) => setSendAutoText(e.target.value)}
                  style={{
                    padding: '9px 12px',
                    border: '1px solid #d1d5db',
                    borderRadius: 9,
                    fontSize: 13,
                    background: '#fff',
                    outline: 'none',
                    minHeight: 72,
                    resize: 'vertical',
                  }}
                />
              </div>
              <div className="renewal-modal-input-row">
                <label htmlFor="xubei-send-manual-text">手动发送内容</label>
                <textarea
                  id="xubei-send-manual-text"
                  data-action-id="cursor-renewal-xubei-send-settings-manual-text"
                  value={sendManualText}
                  onChange={(e) => setSendManualText(e.target.value)}
                  style={{
                    padding: '9px 12px',
                    border: '1px solid #d1d5db',
                    borderRadius: 9,
                    fontSize: 13,
                    background: '#fff',
                    outline: 'none',
                    minHeight: 72,
                    resize: 'vertical',
                  }}
                />
              </div>
              <div className="renewal-modal-input-row">
                <label htmlFor="xubei-send-delay">自动发送延迟</label>
                <input
                  id="xubei-send-delay"
                  type="number"
                  min={0}
                  max={600}
                  data-action-id="cursor-renewal-xubei-send-settings-delay"
                  value={sendDelaySec}
                  onChange={(e) => setSendDelaySec(Number(e.target.value))}
                />
                <span className="renewal-muted">秒</span>
              </div>
            </div>
            <div className="renewal-modal-footer">
              <button
                type="button"
                className="btn btn-secondary"
                data-action-id="cursor-renewal-xubei-send-settings-cancel"
                onClick={() => closeSendSettingsModal()}
              >
                取消
              </button>
              <button
                type="button"
                className="btn btn-primary"
                disabled={sendSettingsSubmitting || sendSettingsLoading}
                data-action-id="cursor-renewal-xubei-send-settings-save"
                onClick={() => {
                  void submitSendSettings();
                }}
              >
                {sendSettingsSubmitting ? '保存中…' : '保存'}
              </button>
            </div>
          </div>
        </div>
      )}

      {/* WP-6 / E1：非主路径操作（拉号/换号/无感换号失败、指定路径成功或失败、
          不支持后端）的结果模态。无感换号主路径成功（E2）不弹，只走 onMessage 轻反馈。 */}
      {resultModal && (
        <div
          className="renewal-modal-overlay"
          role={resultModal.tone === 'error' ? 'alertdialog' : 'dialog'}
          aria-modal="true"
          aria-label={resultModal.title}
          data-action-id="cursor-renewal-result-modal"
          onClick={(e) => {
            if (e.target === e.currentTarget) closeResultModal();
          }}
        >
          <div className="renewal-modal-dialog">
            <div className="renewal-modal-header">
              <h4>{resultModal.title}</h4>
              <button
                type="button"
                className="renewal-modal-close"
                aria-label="关闭"
                onClick={() => closeResultModal()}
              >
                ×
              </button>
            </div>
            <div className="renewal-modal-body">
              <p>{resultModal.text}</p>
            </div>
            <div className="renewal-modal-footer">
              <button
                type="button"
                className="btn btn-primary"
                data-action-id="cursor-renewal-result-modal-ok"
                onClick={() => closeResultModal()}
              >
                {t('cursor.renewalConsole.resultOk', '确定')}
              </button>
            </div>
          </div>
        </div>
      )}
    </div>
  );
}
