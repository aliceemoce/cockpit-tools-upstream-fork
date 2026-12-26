/**
 * 无忧小助手 (Nirvana) 面板。
 *
 * 对齐原版首页：品牌区 + 产品卡片网格（Devin/Cursor/Trae/Kiro/Qoder/Codex/Nirvana Proxy）。
 * 点进各 IDE 后为切号页：云端拉号 + 我的账号 + 当前账号。
 */

import { useCallback, useEffect, useRef, useState, type ReactNode } from 'react';
import { invoke } from '@tauri-apps/api/core';
import {
  RefreshCw, Trash2, Shield, Users, Download, CheckCircle, XCircle, AlertCircle,
  Loader2, Copy, Cloud, FolderOpen, Search, X,
  ArrowRightLeft, TrendingUp, ShieldCheck, ArrowLeft, ChevronRight,
} from 'lucide-react';
import * as nirvanaService from '../../services/nirvanaService';
import * as cursorService from '../../services/cursorService';
import * as traeService from '../../services/traeService';
import type { WuyouNativeStatus } from '../../services/cursorService';
import { open as openFileDialog } from '@tauri-apps/plugin-dialog';
import cursorSvg from '../../assets/icons/cursor.svg';
import qoderPng from '../../assets/icons/qoder.png';
import kiroSvg from '../../assets/icons/kiro-ghost3.svg';
import windsurfSvg from '../../assets/icons/windsurf.svg';
import traePng from '../../assets/icons/trae.png';

// ──────────────────────────── 类型 ────────────────────────────

type NirvanaIde = 'cursor' | 'kiro' | 'qoder' | 'trae' | 'warp' | 'windsurf';
type HomeProductId = NirvanaIde | 'codex' | 'nirvana_proxy';
type NirvanaView = 'home' | 'product';
type NirvanaMessage = { tone: 'success' | 'error' | 'info'; text: string };
type NirvanaConsoleProps = { onMessage: (msg: NirvanaMessage | null) => void };

type HomeProduct = {
  id: HomeProductId;
  title: string;
  ide?: NirvanaIde;
  badge: string;
  badgeKind: 'model' | 'available';
  icon: string;
  iconBg: string;
};

type AccountType = 'FREE' | 'PRO_TRIAL' | 'TRIAL' | 'TEAM' | 'ENTERPRISE';

type NirvanaAccount = {
  id: number | string;
  email: string;
  password?: string;
  accessToken?: string;
  refreshToken?: string;
  accountType?: string;
  status?: string;
  apiKey?: string;
  codeiumApiKey?: string;
  authOneToken?: string;
  usageCount?: number;
  usageLimit?: number;
  autoPercentUsed?: number;
  dailyQuotaPct?: number | null;
  weeklyQuotaPct?: number | null;
  expiresAt?: string;
  planType?: string;
  lastRefreshedAt?: string;
  refreshError?: string;
  isDisabled?: boolean;
};

// ──────────────────────────── IDE 配置 ────────────────────────────

const IDE_META: Record<NirvanaIde, { label: string; icon: string; iconSrc?: string; color: string; accountTypes: AccountType[]; pullLabels: Record<string, string> }> = {
  cursor: {
    label: 'Cursor', icon: '▣', iconSrc: cursorSvg, color: '#191C22',
    accountTypes: ['FREE', 'PRO_TRIAL'],
    pullLabels: { FREE: 'FREE PLAN', PRO_TRIAL: 'Pro Trial' },
  },
  kiro: {
    label: 'Kiro', icon: '◈', iconSrc: kiroSvg, color: '#f97316',
    accountTypes: ['FREE', 'TRIAL', 'TEAM', 'ENTERPRISE'],
    pullLabels: { FREE: 'FREE', TRIAL: 'TRIAL', TEAM: 'TEAM', ENTERPRISE: 'ENTERPRISE' },
  },
  qoder: {
    label: 'Qoder', icon: '◎', iconSrc: qoderPng, color: '#a855f7',
    accountTypes: ['FREE', 'PRO_TRIAL'],
    pullLabels: { FREE: 'Free', PRO_TRIAL: 'Pro Trial' },
  },
  trae: {
    label: 'Trae', icon: '◉', iconSrc: traePng, color: '#22c55e',
    accountTypes: ['FREE', 'TRIAL', 'TEAM', 'ENTERPRISE'],
    pullLabels: { FREE: 'FREE', TRIAL: 'TRIAL', TEAM: 'TEAM', ENTERPRISE: 'ENTERPRISE' },
  },
  warp: {
    label: 'Warp', icon: '🔴', color: '#ef4444',
    accountTypes: ['FREE', 'TRIAL', 'TEAM', 'ENTERPRISE'],
    pullLabels: { FREE: 'FREE', TRIAL: 'TRIAL', TEAM: 'TEAM', ENTERPRISE: 'ENTERPRISE' },
  },
  windsurf: {
    label: 'Devin', icon: '⬡', iconSrc: windsurfSvg, color: '#111827',
    accountTypes: ['FREE', 'TRIAL', 'TEAM', 'ENTERPRISE'],
    pullLabels: { FREE: 'FREE', TRIAL: 'TRIAL', TEAM: 'TEAM', ENTERPRISE: 'ENTERPRISE' },
  },
};

/** 渲染 IDE 图标：优先使用 Cockpit 的 SVG/PNG 图标，回退到 emoji */
function renderIdeIcon(ide: NirvanaIde | undefined, size = 22): ReactNode {
  if (!ide) return null;
  const src = IDE_META[ide]?.iconSrc;
  if (src) {
    return <img src={src} alt="" width={size} height={size} style={{ objectFit: 'contain' }} />;
  }
  return <span style={{ fontSize: size }}>{IDE_META[ide]?.icon ?? '⬡'}</span>;
}

/** 原版首页产品卡片顺序（对照 _nirvana_py.png / 无忧 v2.8.6） */
const HOME_PRODUCTS: HomeProduct[] = [
  { id: 'windsurf', title: 'Devin', ide: 'windsurf', badge: 'SWE 1.6 slow', badgeKind: 'model', icon: '⬡', iconBg: '#111827' },
  { id: 'cursor', title: 'Cursor', ide: 'cursor', badge: 'Composer 2.5 Fast', badgeKind: 'model', icon: '▣', iconBg: '#191C22' },
  { id: 'trae', title: 'Trae', ide: 'trae', badge: 'GPT-5.4', badgeKind: 'model', icon: '◉', iconBg: '#16a34a' },
  { id: 'kiro', title: 'Kiro', ide: 'kiro', badge: 'Claude Sonnet 4.5', badgeKind: 'model', icon: '◈', iconBg: '#7c3aed' },
  { id: 'qoder', title: 'Qoder', ide: 'qoder', badge: '极致模型 = claude opus 模型', badgeKind: 'model', icon: '◎', iconBg: '#0f172a' },
  { id: 'codex', title: 'Codex', badge: '可用', badgeKind: 'available', icon: '☁', iconBg: '#4f46e5' },
  { id: 'nirvana_proxy', title: 'Nirvana Proxy', badge: '可用', badgeKind: 'available', icon: '⬡', iconBg: '#38bdf8' },
];

// ──────────────────────────── 工具函数 ────────────────────────────

function maskEmail(email: string): string {
  const at = email.indexOf('@');
  if (at <= 0) return email;
  const local = email.substring(0, at);
  const domain = email.substring(at);
  if (local.length <= 2) return local[0] + '***' + domain;
  if (local.length <= 5) return local[0] + '***' + local[local.length - 1] + domain;
  return local.substring(0, 3) + '***' + local.substring(local.length - 2) + domain;
}

function formatExpiry(dateStr?: string): string {
  if (!dateStr) return '-';
  try {
    const d = new Date(dateStr);
    return `${d.getMonth() + 1}月${d.getDate()}日`;
  } catch { return '-'; }
}

function daysUntil(dateStr?: string): number | null {
  if (!dateStr) return null;
  try {
    const target = new Date(dateStr).getTime();
    const diff = Math.ceil((target - Date.now()) / 86400000);
    return diff > 0 ? diff : 0;
  } catch { return null; }
}

function quotaColor(pct: number | null | undefined): { text: string; bar: string } {
  if (pct == null) return { text: 'text-slate-400', bar: 'bg-slate-300' };
  if (pct >= 50) return { text: 'text-emerald-600', bar: 'bg-emerald-500' };
  if (pct >= 20) return { text: 'text-amber-600', bar: 'bg-amber-500' };
  return { text: 'text-red-600', bar: 'bg-red-500' };
}

function planBadge(plan?: string | null): { label: string; color: string } {
  if (!plan) return { label: '-', color: 'bg-slate-100 text-slate-400' };
  const p = plan.toLowerCase();
  if (p.includes('enterprise')) return { label: 'Enterprise', color: 'bg-amber-100 text-amber-700' };
  if (p.includes('team')) return { label: 'Team', color: 'bg-emerald-100 text-emerald-700' };
  if (p.includes('trial') || p === 'pro_trial') return { label: 'Pro Trial', color: 'bg-purple-100 text-purple-700' };
  if (p.includes('pro+') || p === 'pro_plus') return { label: 'Pro+', color: 'bg-indigo-100 text-indigo-700' };
  if (p.includes('pro')) return { label: 'Pro', color: 'bg-blue-100 text-blue-700' };
  if (p.includes('ultra')) return { label: 'Ultra', color: 'bg-amber-100 text-amber-700' };
  return { label: 'Free', color: 'bg-slate-100 text-slate-600' };
}

// ──────────────────────────── 主组件 ────────────────────────────

export function NirvanaConsole({ onMessage }: NirvanaConsoleProps) {
  const [view, setView] = useState<NirvanaView>('home');
  const [activeProduct, setActiveProduct] = useState<HomeProductId | null>(null);
  const [activeIde, setActiveIde] = useState<NirvanaIde>('cursor');
  const [accounts, setAccounts] = useState<NirvanaAccount[]>([]);
  const [localAccount, setLocalAccount] = useState<Record<string, unknown> | null>(null);
  const [points, setPoints] = useState<{ points_normal: number; points_trial: number } | null>(null);
  const [stock, setStock] = useState<Record<string, number>>({});
  const [homeStock, setHomeStock] = useState<Record<string, number>>({});
  const [selectedType, setSelectedType] = useState<AccountType>('FREE');
  // Trae 拉号来源：traepool=TraePool 卡密领取（用户要求 traepool 为默认），cloud=jzzcg 云端号池
  // 实际值以磁盘配置 trae_switch_source 为准，挂载后读一次覆盖，切换时写回。
  const [traePullSource, setTraePullSource] = useState<'cloud' | 'traepool'>('traepool');
  const [traepoolCfg, setTraepoolCfg] = useState<{ serverUrl: string; codeMasked: string; hasCode: boolean; machineId: string } | null>(null);
  const [traepoolCodeInput, setTraepoolCodeInput] = useState('');
  const [traepoolBusy, setTraepoolBusy] = useState(false);
  const [loading, setLoading] = useState(false);
  const [loadingAccounts, setLoadingAccounts] = useState(false);
  const [result, setResult] = useState<{ success: boolean; email?: string; message: string } | null>(null);
  const [installPath, setInstallPath] = useState('');
  const [filter, setFilter] = useState<'ALL' | AccountType>('ALL');
  const [switchingId, setSwitchingId] = useState<string | number | null>(null);
  const [showCleanConfirm, setShowCleanConfirm] = useState(false);
  const [showFaq, setShowFaq] = useState(false);
  const [showSwitchResult, setShowSwitchResult] = useState({ isOpen: false, success: false, email: '', message: '' });
  const [wuyouStatus, setWuyouStatus] = useState<WuyouNativeStatus | null>(null);
  const [cursorPoolTotal, setCursorPoolTotal] = useState(0);
  const [proxyCombo, setProxyCombo] = useState<nirvanaService.ProxyComboStatus | null>(null);
  const [proxyBusy, setProxyBusy] = useState(false);
  const refreshTimerRef = useRef<ReturnType<typeof setInterval> | null>(null);

  const notify = useCallback((tone: 'success' | 'error' | 'info', text: string) => {
    onMessage({ tone, text });
  }, [onMessage]);

  const refreshProxyCombo = useCallback(async () => {
    try {
      const st = await nirvanaService.proxyComboStatus();
      setProxyCombo(st);
      return st;
    } catch (e) {
      notify('error', `Proxy 状态读取失败: ${e}`);
      return null;
    }
  }, [notify]);

  useEffect(() => {
    if (view !== 'product' || activeProduct !== 'nirvana_proxy') return;
    void refreshProxyCombo();
  }, [view, activeProduct, refreshProxyCombo]);

  // 拉号来源以磁盘配置为准（默认 TraePool）；读不到时保持默认值，不覆盖用户已选。
  // 仅显式 cloud/traepool 才覆盖，其余（含空值）保持默认 traepool。
  useEffect(() => {
    let cancelled = false;
    void (async () => {
      try {
        const cfg = await invoke<{ trae_switch_source?: string }>('get_general_config');
        if (cancelled) return;
        const raw = (cfg?.trae_switch_source || '').trim();
        if (raw === 'cloud' || raw === 'traepool') setTraePullSource(raw);
      } catch {
        // 读不到就用默认 TraePool，不阻断面板
      }
    })();
    return () => {
      cancelled = true;
    };
  }, []);

  const meta = IDE_META[activeIde];
  const activeHomeProduct = HOME_PRODUCTS.find(p => p.id === activeProduct) ?? null;

  const openProduct = useCallback((product: HomeProduct) => {
    setActiveProduct(product.id);
    if (product.ide) {
      setActiveIde(product.ide);
      setSelectedType(IDE_META[product.ide].accountTypes[0]);
      setFilter('ALL');
      setResult(null);
    }
    setView('product');
  }, []);

  const backToHome = useCallback(() => {
    setView('home');
    setActiveProduct(null);
  }, []);

  // ── 加载当前账号 ──
  const loadLocalAccount = useCallback(async () => {
    try {
      let r: Record<string, unknown> | null = null;
      switch (activeIde) {
        case 'cursor': r = await nirvanaService.cursorGetLocalAccount(); break;
        case 'kiro': r = await nirvanaService.kiroGetLocalAccount(); break;
        case 'qoder': r = await nirvanaService.qoderGetLocalAccount(); break;
        case 'trae': r = await nirvanaService.traeGetLocalAccount(); break;
        case 'warp': r = await nirvanaService.warpGetLocalAccount(); break;
        case 'windsurf': r = await nirvanaService.windsurfGetLocalAccount(); break;
      }
      setLocalAccount(r);
    } catch { setLocalAccount(null); }
  }, [activeIde]);

  // ── 加载积分 ──
  const loadPoints = useCallback(async () => {
    // 积分来自后端 preferences 或 API，暂时从 preferences 读取
    try {
      const prefs = await nirvanaService.nirvanaReadPreferences();
      setPoints({
        points_normal: (prefs.points_normal as number) ?? 0,
        points_trial: (prefs.points_trial as number) ?? 0,
      });
    } catch { /* ignore */ }
  }, []);

  const loadWuyouStatus = useCallback(async () => {
    try {
      setWuyouStatus(await cursorService.getWuyouNativeStatus());
    } catch {
      setWuyouStatus(null);
    }
  }, []);

  // ── 加载库存（Cursor=Cockpit 池；其他 IDE=无忧本地库；云端库存未接入时不写死假数）──
  const loadStock = useCallback(async () => {
    try {
      const counts: Record<string, number> = {};
      meta.accountTypes.forEach(t => { counts[t] = 0; });
      if (activeIde === 'cursor') {
        const list = await cursorService.listCursorAccountsPage(0, 200);
        setCursorPoolTotal(list.total);
        list.accounts.forEach(a => {
          const raw = (a.membership_type || a.plan_type || 'FREE').toUpperCase();
          const at = raw.includes('TRIAL') ? 'PRO_TRIAL' : raw.includes('PRO') ? 'PRO_TRIAL' : 'FREE';
          if (counts[at] !== undefined) counts[at]++;
          else counts.FREE = (counts.FREE ?? 0) + 1;
        });
      } else {
        let list: unknown[] = [];
        switch (activeIde) {
          case 'kiro': list = await nirvanaService.kiroAccountsList(); break;
          case 'qoder': list = await nirvanaService.qoderAccountsList(); break;
          case 'trae': list = await nirvanaService.traeAccountsList(); break;
          case 'warp': list = await nirvanaService.warpAccountsList(); break;
          case 'windsurf': list = await nirvanaService.windsurfAccountsList(); break;
        }
        (list as Record<string, unknown>[]).forEach(a => {
          const at = ((a.account_type as string) || (a.accountType as string) || 'FREE').toUpperCase();
          if (counts[at] !== undefined) counts[at]++;
        });
      }
      setStock(counts);
    } catch {
      const defaults: Record<string, number> = {};
      meta.accountTypes.forEach(t => { defaults[t] = 0; });
      setStock(defaults);
    }
  }, [activeIde, meta.accountTypes]);

  // ── 加载安装路径 ──
  const loadInstallPath = useCallback(async () => {
    try {
      let r: Record<string, unknown> | null = null;
      switch (activeIde) {
        case 'cursor': r = await nirvanaService.cursorDetectInstallPath(); break;
        case 'kiro': r = await nirvanaService.kiroDetectInstallPath(); break;
        case 'qoder': r = await nirvanaService.qoderDetectInstallPath(); break;
        case 'trae': r = await nirvanaService.traeDetectInstallPath(); break;
        case 'warp': r = await nirvanaService.warpDetectInstallPath(); break;
        case 'windsurf': r = await nirvanaService.windsurfDetectInstallPath(); break;
      }
      setInstallPath((r?.path as string) || '');
    } catch { setInstallPath(''); }
  }, [activeIde]);

  // ── 加载账号列表（Cursor 必须用 Cockpit 池 id，才能 inject_cursor_account / wuyou_traditional_switch）──
  const loadAccounts = useCallback(async () => {
    setLoadingAccounts(true);
    try {
      if (activeIde === 'cursor') {
        const page = await cursorService.listCursorAccountsPage(0, 200);
        setCursorPoolTotal(page.total);
        const converted: NirvanaAccount[] = page.accounts.map((a) => {
          const raw = (a.membership_type || a.plan_type || 'FREE').toUpperCase();
          const accountType = raw.includes('TRIAL') || raw.includes('PRO') ? 'PRO_TRIAL' : 'FREE';
          return {
            id: a.id,
            email: a.email || '',
            accessToken: a.access_token || '',
            refreshToken: a.refresh_token || '',
            accountType,
            status: a.status || 'active',
            autoPercentUsed: a.quota?.hourly_percentage,
            planType: a.plan_type || a.membership_type || undefined,
          };
        });
        setAccounts(converted);
      } else {
        let list: unknown[] = [];
        switch (activeIde) {
          case 'kiro': list = await nirvanaService.kiroAccountsList(); break;
          case 'qoder': list = await nirvanaService.qoderAccountsList(); break;
          case 'trae': list = await nirvanaService.traeAccountsList(); break;
          case 'warp': list = await nirvanaService.warpAccountsList(); break;
          case 'windsurf': list = await nirvanaService.windsurfAccountsList(); break;
        }
        const converted: NirvanaAccount[] = (list as Record<string, unknown>[]).map((a, i) => ({
          id: (a.id as number) ?? i,
          email: (a.email as string) || '',
          password: (a.password as string) || '',
          accessToken: (a.access_token as string) || (a.accessToken as string) || '',
          refreshToken: (a.refresh_token as string) || (a.refreshToken as string) || '',
          accountType: (a.account_type as string) || (a.accountType as string) || (a.membership_type as string) || 'FREE',
          status: (a.status as string) || 'active',
          apiKey: (a.api_key as string) || (a.apiKey as string) || '',
          codeiumApiKey: (a.codeium_api_key as string) || '',
          authOneToken: (a.auth_one_token as string) || '',
          usageCount: (a.usage_count as number) ?? 0,
          usageLimit: (a.usage_limit as number) ?? 0,
          autoPercentUsed: (a.auto_percent_used as number) ?? undefined,
          expiresAt: (a.expires_at as string) || undefined,
        }));
        setAccounts(converted);
      }
    } catch {
      setAccounts([]);
    } finally {
      setLoadingAccounts(false);
    }
  }, [activeIde]);

  useEffect(() => {
    void loadWuyouStatus();
  }, [loadWuyouStatus]);

  // 切号页：按当前 IDE 加载；首页不抢着重拉
  useEffect(() => {
    if (view !== 'product' || !activeHomeProduct?.ide) return;
    setSelectedType(meta.accountTypes[0] || 'FREE');
    setResult(null);
    void loadLocalAccount();
    void loadPoints();
    void loadStock();
    void loadInstallPath();
    void loadAccounts();
    void loadWuyouStatus();
  }, [activeIde, view]); // eslint-disable-line react-hooks/exhaustive-deps

  // ─ 自动刷新定时器（每 60 秒刷新当前账号和账号列表）──
  useEffect(() => {
    if (view !== 'product' || !activeHomeProduct?.ide) return;
    refreshTimerRef.current = setInterval(() => {
      void loadLocalAccount();
      void loadAccounts();
    }, 60000);
    return () => {
      if (refreshTimerRef.current) clearInterval(refreshTimerRef.current);
    };
  }, [view, activeIde, loadLocalAccount, loadAccounts, activeHomeProduct?.ide]);

  // 首页库存角标：进首页时拉各 IDE「我的账号」数量（云端库存未通时不写死假数）
  useEffect(() => {
    if (view !== 'home') return;
    let cancelled = false;
    const loaders: Array<[HomeProductId, () => Promise<number>]> = [
      ['windsurf', async () => (await nirvanaService.windsurfAccountsList()).length],
      ['cursor', async () => (await cursorService.listCursorAccountsPage(0, 1)).total],
      ['trae', async () => (await nirvanaService.traeAccountsList()).length],
      ['kiro', async () => (await nirvanaService.kiroAccountsList()).length],
      ['qoder', async () => (await nirvanaService.qoderAccountsList()).length],
    ];
    void (async () => {
      const next: Record<string, number> = {};
      await Promise.all(loaders.map(async ([id, count]) => {
        try {
          next[id] = await count();
        } catch {
          next[id] = 0;
        }
      }));
      if (!cancelled) setHomeStock(prev => ({ ...prev, ...next }));
    })();
    return () => { cancelled = true; };
  }, [view]);

  // 切号页返回首页前：把当前 IDE 账号数写回角标
  useEffect(() => {
    if (view !== 'product' || !activeHomeProduct?.ide) return;
    setHomeStock(prev => ({ ...prev, [activeHomeProduct.ide!]: accounts.length }));
  }, [accounts.length, view, activeHomeProduct?.ide]);

  // ── TraePool 拉号源配置 ──
  const loadTraepoolConfig = useCallback(async () => {
    try {
      const cfg = await nirvanaService.traepoolGetConfig();
      setTraepoolCfg(cfg as { serverUrl: string; codeMasked: string; hasCode: boolean; machineId: string });
    } catch {
      setTraepoolCfg(null);
    }
  }, []);

  useEffect(() => {
    if (view === 'product' && activeIde === 'trae') void loadTraepoolConfig();
  }, [view, activeIde, loadTraepoolConfig]);

  const saveTraepoolCode = useCallback(async () => {
    const code = traepoolCodeInput.trim();
    if (!code) return;
    setTraepoolBusy(true);
    try {
      const res = await nirvanaService.traepoolSetConfig({ code });
      if (res?.success) {
        notify('success', 'TraePool 卡密已保存');
        setTraepoolCodeInput('');
        await loadTraepoolConfig();
      } else {
        notify('error', (res?.message as string) || '保存失败');
      }
    } catch (err) {
      notify('error', `保存失败: ${err}`);
    } finally {
      setTraepoolBusy(false);
    }
  }, [traepoolCodeInput, notify, loadTraepoolConfig]);

  // ── 云端拉号 ──
  const handlePull = useCallback(async (pullOnly: boolean) => {
    if (loading) return;
    setLoading(true);
    setResult(null);
    try {
      if (activeIde === 'cursor') {
        const msg = wuyouStatus?.cloudPullAvailable
          ? '云端拉号暂不可用'
          : 'Cursor 云端号池即将开放（原版未交付）；请从下方 Cockpit 账号池切号';
        setResult({ success: false, message: msg });
        notify('info', msg);
        return;
      }
      // 调用后端 cloud pull
      let pullResult: Record<string, unknown> | null = null;
      switch (activeIde) {
        case 'kiro':
          pullResult = await nirvanaService.kiroPullAccount(selectedType);
          break;
        case 'trae': {
          if (traePullSource === 'traepool') {
            // 「一键换号」走真换号（abandon+lease）；「仅拉号」只 lease/复用。
            let raw: Record<string, unknown>;
            if (!pullOnly) {
              raw = await nirvanaService.traepoolSwitchAccount();
            } else {
              raw = await nirvanaService.traepoolPullAccount();
            }
            if (raw?.success && raw.email) {
              pullResult = raw;
            } else {
              pullResult = { email: '', message: (raw?.message as string) || 'TraePool 换号失败' };
            }
            break;
          }
          // 本机积分=0 时走订阅拉号（usePoints=false）；与原版 points/subscription 切换一致
          const raw = await nirvanaService.traePullAccount(selectedType, false);
          if (raw?.success && raw.email) {
            pullResult = raw;
          } else {
            pullResult = { email: '', message: (raw?.message as string) || 'Trae 云端拉号失败' };
          }
          break;
        }
        // 其他 IDE 暂不支持云端拉号
        default:
          pullResult = { email: '', message: `${meta.label} 云端拉号暂未开放` };
          break;
      }
      if (!pullResult?.email) {
        const msg = (pullResult?.message as string) || '云端拉号暂不可用';
        setResult({ success: false, message: msg });
        notify('error', msg);
        return;
      }
      const email = pullResult.email as string;
      const accountId = pullResult.id as string | undefined;
      if (pullOnly) {
        setResult({ success: true, email, message: '拉号成功（已写入 Cockpit 账号池）' });
        notify('success', `拉号成功：${maskEmail(email)}`);
        await loadAccounts();
        await loadPoints();
        return;
      }
      setResult({ success: true, email, message: '拉号成功，正在自动切换...' });
      if (activeIde === 'trae') {
        if (accountId) {
          await traeService.injectTraeAccount(accountId);
        } else {
          throw new Error('拉号成功但缺少 Cockpit account id，无法注入 Trae');
        }
      }
      setShowSwitchResult({ isOpen: true, success: true, email, message: `${meta.label} 换号成功！` });
      await loadLocalAccount();
      await loadAccounts();
      await loadPoints();
    } catch (err) {
      const msg = err instanceof Error ? err.message : '网络错误，请检查连接';
      setResult({ success: false, message: msg });
    } finally {
      setLoading(false);
    }
  }, [activeIde, loading, selectedType, traePullSource, meta.label, notify, loadLocalAccount, loadAccounts, loadPoints, wuyouStatus?.cloudPullAvailable]);

  // ── 清理 ──
  const handleClean = useCallback(async () => {
    setShowCleanConfirm(false);
    setLoading(true);
    try {
      switch (activeIde) {
        case 'cursor': await nirvanaService.cursorCleanerRun(); break;
        case 'kiro': await nirvanaService.kiroCleanerRun(); break;
        case 'qoder': await nirvanaService.qoderCleanerRun(); break;
        case 'trae': await nirvanaService.traeCleanerRun(); break;
        case 'warp': await nirvanaService.warpForceClean(); break;
        case 'windsurf': await nirvanaService.windsurfCleanerRun(); break;
      }
      setResult({ success: true, message: '环境清理完成' });
      notify('success', '环境清理完成');
    } catch (err) {
      setResult({ success: false, message: `清理失败: ${err}` });
    } finally {
      setLoading(false);
    }
  }, [activeIde, notify]);

  // ── 还原机器码 (Cursor / Kiro / Warp) ──
  const handleRestoreMachineGuid = useCallback(async () => {
    if (activeIde !== 'cursor' && activeIde !== 'kiro' && activeIde !== 'warp') return;
    setLoading(true);
    try {
      switch (activeIde) {
        case 'cursor': await nirvanaService.cursorRestoreOriginalMachineguid(); break;
        case 'kiro': await nirvanaService.kiroRestoreOriginalMachineid(); break;
        case 'warp': await nirvanaService.warpRestoreMachineGuid(); break;
      }
      setResult({ success: true, message: '原始机器码恢复成功' });
      notify('success', '原始机器码恢复成功');
    } catch (err) {
      setResult({ success: false, message: `恢复失败: ${err}` });
    } finally {
      setLoading(false);
    }
  }, [activeIde, notify]);

  // ── 账号列表操作 ──
  const handleSwitchAccount = useCallback(async (account: NirvanaAccount) => {
    setSwitchingId(account.id);
    setResult(null);
    try {
      let switchResult: Record<string, unknown> | null = null;
      const token = account.accessToken || account.authOneToken || account.apiKey || account.codeiumApiKey || '';
      // Cursor：走 Cockpit 账号池 id → inject_cursor_account（真切号）；不依赖前端带回的 token
      if (
        activeIde !== 'cursor'
        && !token
        && !(activeIde === 'windsurf' && account.password)
      ) {
        notify('error', '此账号缺少 Token 信息，无法切换');
        setSwitchingId(null);
        return;
      }
      if (activeIde === 'cursor' && (account.id === undefined || account.id === null || String(account.id).trim() === '')) {
        notify('error', '此账号缺少 Cockpit 账号编号，无法切换');
        setSwitchingId(null);
        return;
      }
      notify('info', `正在切换到 ${maskEmail(account.email)}...`);
      switch (activeIde) {
        case 'cursor': {
          // 指纹 fail-closed 后走无忧传统切号（内部仍写默认 Cursor profile）
          const injectMsg = await cursorService.wuyouTraditionalSwitch(String(account.id));
          switchResult = { success: true, email: account.email, message: injectMsg };
          break;
        }
        case 'kiro':
          switchResult = await nirvanaService.kiroSwitchWithToken(account.email, token);
          break;
        case 'qoder':
          switchResult = await nirvanaService.qoderSwitch(account.email, token);
          break;
        case 'trae':
          switchResult = await nirvanaService.traeSwitchWithToken(account.email, token);
          break;
        case 'warp':
          switchResult = await nirvanaService.warpSwitchAccount(account.email, token);
          break;
        case 'windsurf':
          if (account.apiKey) {
            switchResult = await nirvanaService.windsurfSwitcherByApiKey(account.email, account.apiKey);
          } else if (account.password) {
            switchResult = await nirvanaService.windsurfSwitcherSilentLogin(account.email, account.password);
          } else {
            switchResult = { success: false, message: 'Windsurf 账号缺少 API Key 或密码' };
          }
          break;
      }
      if (switchResult?.success) {
        const okMsg = (switchResult.message as string)
          || `${meta.label} 换号成功！已切换到新账号`;
        setShowSwitchResult({ isOpen: true, success: true, email: account.email, message: okMsg });
      } else {
        const msg = (switchResult?.message as string) || '切换失败';
        setResult({ success: false, message: msg, email: account.email });
      }
      await loadLocalAccount();
    } catch (err) {
      const msg = `切换失败: ${err}`;
      setResult({ success: false, message: msg, email: account.email });
    } finally {
      setSwitchingId(null);
    }
  }, [activeIde, meta.label, notify, loadLocalAccount]);

  const handleDeleteAccount = useCallback(async (id: string | number) => {
    try {
      const acc = accounts.find(a => a.id === id);
      if (!acc) return;
      switch (activeIde) {
        case 'cursor': await cursorService.deleteCursorAccount(String(acc.id)); break;
        case 'kiro': await nirvanaService.kiroAccountsDelete(acc.email); break;
        case 'qoder': await nirvanaService.qoderAccountsDelete(acc.email); break;
        case 'trae': await nirvanaService.traeAccountsDelete(acc.email); break;
        case 'warp': await nirvanaService.warpAccountsDelete(acc.email); break;
        case 'windsurf': await nirvanaService.windsurfAccountsDelete(acc.email); break;
      }
      setAccounts(prev => prev.filter(a => a.id !== id));
      notify('success', '账号已删除');
    } catch (err) {
      notify('error', `删除失败: ${err}`);
    }
  }, [activeIde, accounts, notify]);

  const handleCopyAll = useCallback(async () => {
    if (accounts.length === 0) return;
    try {
      const text = accounts.map(a => {
        const parts = [a.email];
        if (a.password) parts.push(a.password);
        if (a.accessToken) parts.push(a.accessToken);
        if (a.refreshToken) parts.push(a.refreshToken);
        return parts.join('----');
      }).filter(Boolean).join('\n');
      await navigator.clipboard.writeText(text);
      notify('success', `已复制 ${accounts.length} 个账号信息`);
    } catch {
      notify('error', '复制失败');
    }
  }, [accounts, notify]);

  // ── 过滤后的账号 ──
  const filteredAccounts = filter === 'ALL' ? accounts : accounts.filter(a => a.accountType === filter);

  // ── 当前账号信息 ──
  const currentEmail = (localAccount?.email as string) || null;
  const currentPlan = planBadge(
    (localAccount?.plan_type as string) ||
    (localAccount?.planType as string) ||
    (localAccount?.membershipType as string) ||
    (localAccount?.membership_type as string)
  );
  const currentUsage = localAccount?.usage as Record<string, unknown> | undefined;
  const autoPercent = (currentUsage?.autoPercentUsed as number) ?? null;
  const dailyPct = (currentUsage?.dailyQuotaPct as number) ?? null;
  const weeklyPct = (currentUsage?.weeklyQuotaPct as number) ?? null;
  const billingEnd = (currentUsage?.billingCycleEnd as string) ?? undefined;
  const planExpiry = (currentUsage?.planExpiry as string) ?? undefined;
  const remainingDays = daysUntil(billingEnd || planExpiry);

  // ── 首页：原版产品卡片网格 ──
  if (view === 'home') {
    return (
      <div className="nirvana-console nirvana-home ghcp-accounts-page">
        <div className="nirvana-brand">
          <div className="nirvana-brand-mark">无忧</div>
          <h2>无忧小助手</h2>
          <p className="nirvana-sub">NIRVANA · V2.8.6 · Cockpit</p>
          {wuyouStatus && (
            <p className={`nirvana-status-note ${wuyouStatus.backendReady ? 'ok' : 'warn'}`}>
              {wuyouStatus.note}
            </p>
          )}
        </div>

        <div className="nirvana-home-grid">
          {HOME_PRODUCTS.map(product => {
            const stockCount = homeStock[product.id];
            return (
              <button
                key={product.id}
                type="button"
                className="nirvana-home-card"
                data-action-id={`nirvana-home-${product.id}`}
                onClick={() => openProduct(product)}
              >
                <div className="nirvana-home-card-icon" style={{ background: product.iconBg }}>
                  {product.ide ? renderIdeIcon(product.ide, 24) : product.icon}
                </div>
                <div style={{ flex: 1, minWidth: 0 }}>
                  <div className="nirvana-home-card-title">{product.title}</div>
                  <div style={{ display: 'flex', flexWrap: 'wrap', gap: 6, marginTop: 6 }}>
                    <span className="nirvana-chip ok">{product.badge}</span>
                    {product.badgeKind === 'model' && (
                      <span className="nirvana-chip info">
                        库存: {stockCount != null ? stockCount : '—'}
                      </span>
                    )}
                  </div>
                </div>
                <ChevronRight size={16} style={{ color: 'var(--text-secondary)', flexShrink: 0 }} />
              </button>
            );
          })}
        </div>

        <div style={{ textAlign: 'center', marginTop: 24, fontSize: 11, color: 'var(--text-secondary, #94a3b8)' }}>
          Windows - v2.8.6
        </div>
      </div>
    );
  }

  // ── Codex / Nirvana Proxy：原版「可用」页（非切号双栏） ──
  if (activeProduct === 'codex' || activeProduct === 'nirvana_proxy') {
    const title = activeHomeProduct?.title ?? activeProduct;
    const isProxy = activeProduct === 'nirvana_proxy';
    const combo = proxyCombo;
    return (
      <div className="nirvana-console ghcp-accounts-page">
        <div className="nirvana-product-head">
          <button type="button" className="nirvana-chip info" data-action-id="nirvana-back-home" onClick={backToHome}>
            <ArrowLeft size={12} /> 首页
          </button>
          <h3>{title}</h3>
          <span className={`nirvana-chip ${isProxy && combo?.qoderProxyReady ? 'ok' : 'info'}`}>
            {isProxy ? (combo?.qoderProxyReady ? 'Qoder 组合就绪' : '待启动 Proxy') : '可用'}
          </span>
        </div>
        <div className="nirvana-panel nirvana-proxy-panel">
          <div
            className="nirvana-proxy-icon"
            style={{ background: activeHomeProduct?.iconBg ?? 'var(--bg-secondary)' }}
          >
            {activeHomeProduct?.icon ?? '☁'}
          </div>
          <div className="nirvana-proxy-title">{title}</div>
          <p className="nirvana-proxy-desc">
            {isProxy
              ? '号源=无忧 qoder-pool；换号=Proxy MITM。点「无忧拉号写入 Proxy」把账号写入本地 qoder_accounts，再启动/重启 Proxy。'
              : 'Codex 通道可用。切号与拉号请从首页进入对应产品。'}
          </p>
          {isProxy && (
            <>
              <div className="nirvana-proxy-status" style={{ textAlign: 'left', maxWidth: 560, margin: '0 auto 12px', fontSize: 12, lineHeight: 1.55 }}>
                <div>安装：{combo?.found ? (combo.path || '已找到') : '未找到 nirvana-proxy.exe'}</div>
                <div>进程：{combo?.running ? '运行中' : '未运行'}{combo?.proxyPort != null ? ` · MITM :${combo.proxyPort}${combo.proxyPortListening ? ' 已监听' : ''}` : ''}</div>
                <div>登录态：{combo?.loggedIn ? 'auth.json 有 token' : '未登录 Proxy 账号'}</div>
                <div>Qoder 开关：{combo?.qoderSwitchEnabled ? '已开' : '关闭'} · 路径 {combo?.qoderPathExists ? (combo.qoderPath || 'OK') : (combo?.qoderPath || '未配置/不存在')}</div>
                <div>Qoder 组合：{combo?.qoderProxyReady ? '就绪（已启动 Proxy + qoderSwitch）' : '未就绪 — 点「启动 Nirvana Proxy」'}</div>
                <div>本地号池 qoder_accounts：{combo?.qoderLocalPoolCount ?? 0}{combo?.accountsDbPath ? ` · ${combo.accountsDbPath}` : ''}</div>
                <div>Clash：{combo?.clashEnabled ? 'settings 已启用' : 'settings 未启用'} · {combo?.clashIpRotateReady ? 'API 可达' : '出口轮换未就绪'}</div>
                {(combo?.notes ?? []).map((n, i) => (
                  <div key={i} className="nirvana-muted" style={{ marginTop: 4 }}>{n}</div>
                ))}
              </div>
              <div className="nirvana-proxy-actions">
                <button
                  type="button"
                  className="nirvana-btn primary"
                  data-action-id="nirvana-proxy-combo-refresh"
                  disabled={proxyBusy}
                  onClick={async () => {
                    setProxyBusy(true);
                    try {
                      const st = await refreshProxyCombo();
                      if (st?.qoderProxyReady) notify('success', 'Proxy 组合就绪');
                      else if (st?.found) notify('info', '已找到 Proxy，可启动');
                      else notify('error', '未找到 Nirvana Proxy');
                    } finally {
                      setProxyBusy(false);
                    }
                  }}
                >
                  {proxyBusy ? <Loader2 size={14} className="loading-spinner" /> : <RefreshCw size={14} />} 刷新组合状态
                </button>
                <button
                  type="button"
                  className="nirvana-btn success"
                  data-action-id="nirvana-proxy-prepare-qoder"
                  disabled={proxyBusy}
                  onClick={async () => {
                    setProxyBusy(true);
                    try {
                      const r = await nirvanaService.proxyPrepareQoder() as { success?: boolean; message?: string };
                      if (r.success) {
                        notify('success', r.message || '已打开 Qoder 无感开关');
                        setResult({ success: true, message: r.message || '已打开 Qoder 无感开关' });
                      } else {
                        notify('error', r.message || '写入 settings 失败');
                        setResult({ success: false, message: r.message || '写入 settings 失败' });
                      }
                      await refreshProxyCombo();
                    } catch (e) {
                      notify('error', `打开 Qoder 开关失败: ${e}`);
                    } finally {
                      setProxyBusy(false);
                    }
                  }}
                >
                  <ShieldCheck size={14} /> 打开 Qoder 无感开关
                </button>
                <button
                  type="button"
                  className="nirvana-btn primary"
                  data-action-id="nirvana-proxy-feed-wuyou-qoder"
                  disabled={proxyBusy}
                  onClick={async () => {
                    setProxyBusy(true);
                    try {
                      const r = await nirvanaService.proxyFeedWuyouQoder('FREE', false) as {
                        success?: boolean;
                        message?: string;
                        email?: string;
                        qoderLocalPoolCount?: number;
                      };
                      if (r.success) {
                        notify('success', r.message || `已写入 Proxy 本地号池 ${r.email || ''}`.trim());
                        setResult({ success: true, message: r.message || '无忧号已写入 Proxy' });
                      } else {
                        notify('error', r.message || '无忧拉号写入 Proxy 失败');
                        setResult({ success: false, message: r.message || '无忧拉号写入 Proxy 失败' });
                      }
                      await refreshProxyCombo();
                    } catch (e) {
                      notify('error', `无忧拉号写入 Proxy 失败: ${e}`);
                    } finally {
                      setProxyBusy(false);
                    }
                  }}
                >
                  <ShieldCheck size={14} /> 无忧拉号写入 Proxy
                </button>
                <button
                  type="button"
                  className="nirvana-btn success"
                  data-action-id="nirvana-proxy-launch"
                  disabled={proxyBusy}
                  onClick={async () => {
                    setProxyBusy(true);
                    try {
                      const r = await nirvanaService.proxyLaunch() as { success?: boolean; message?: string; alreadyRunning?: boolean };
                      if (r.success) {
                        notify('success', r.message || '已启动 Nirvana Proxy');
                        setResult({ success: true, message: r.message || '已启动 Nirvana Proxy' });
                      } else {
                        notify('error', r.message || '启动失败');
                        setResult({ success: false, message: r.message || '启动失败' });
                      }
                      await new Promise((x) => setTimeout(x, 800));
                      await refreshProxyCombo();
                    } catch (e) {
                      notify('error', `启动失败: ${e}`);
                    } finally {
                      setProxyBusy(false);
                    }
                  }}
                >
                  <Download size={14} /> 启动 Nirvana Proxy
                </button>
              </div>
              <div style={{ marginTop: 18, paddingTop: 14, borderTop: '1px solid var(--border-color)', maxWidth: 560, marginLeft: 'auto', marginRight: 'auto' }}>
                <div className="nirvana-muted" style={{ marginBottom: 8 }}>以下为 Cursor workbench 无感（与 Qoder 无关，仅保留旁路）</div>
                <div className="nirvana-proxy-actions">
                  <button
                    type="button"
                    className="nirvana-btn"
                    data-action-id="nirvana-proxy-cursor-seamless-check"
                    onClick={async () => {
                      try {
                        const r = await nirvanaService.seamlessCheck();
                        if (r.setup) notify('success', 'Cursor 无感环境已配置');
                        else notify('info', 'Cursor 无感环境未配置');
                      } catch (e) {
                        notify('error', `检查失败: ${e}`);
                      }
                    }}
                  >
                    <ShieldCheck size={14} /> Cursor 无感检查
                  </button>
                  <button
                    type="button"
                    className="nirvana-btn"
                    data-action-id="nirvana-proxy-cursor-seamless-setup"
                    onClick={async () => {
                      try {
                        const r = await nirvanaService.seamlessPatchV7();
                        if (r.success) notify('success', 'Cursor 无感配置成功');
                        else notify('error', `配置失败: ${r.message}`);
                      } catch (e) {
                        notify('error', `配置失败: ${e}`);
                      }
                    }}
                  >
                    <Download size={14} /> 配置 Cursor 无感
                  </button>
                  <button
                    type="button"
                    className="nirvana-btn danger"
                    data-action-id="nirvana-proxy-cursor-seamless-teardown"
                    onClick={async () => {
                      try {
                        const r = await nirvanaService.seamlessTeardown();
                        if (r.success) notify('success', 'Cursor 无感已拆除');
                        else notify('error', `拆除失败: ${r.message}`);
                      } catch (e) {
                        notify('error', `拆除失败: ${e}`);
                      }
                    }}
                  >
                    <X size={14} /> 拆除 Cursor 无感
                  </button>
                </div>
              </div>
            </>
          )}
        </div>
      </div>
    );
  }

  return (
    <div className="nirvana-console ghcp-accounts-page">
      {/* ── 返回首页 + 标题 ── */}
      <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', marginBottom: 8 }}>
        <div style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
          <button type="button" data-action-id="nirvana-back-home" onClick={backToHome} style={smallBtnStyle}>
            <ArrowLeft size={12} /> 首页
          </button>
          <span style={{ fontSize: 20 }}>{meta.icon}</span>
          <div>
            <h3 style={{ fontSize: 14, fontWeight: 700, margin: 0 }}>{meta.label} 切号</h3>
            <p style={{ fontSize: 11, color: 'var(--text-secondary, #94a3b8)', margin: 0 }}>云端拉号 · 一键换号 · 账号管理</p>
          </div>
        </div>
        <div style={{ display: 'flex', gap: 6 }}>
          <button type="button" onClick={() => setShowFaq(true)} style={smallBtnStyle}>
            <AlertCircle size={12} /> FAQ
          </button>
        </div>
      </div>

      {/* ── 主网格：5 列（3 列拉号 + 2 列账号列表） ── */}
      <div style={{ display: 'grid', gridTemplateColumns: '3fr 2fr', gap: 10 }}>
        {/* ── 左列：云端拉号面板 ── */}
        <div style={panelStyle}>
          {/* 头部：拉号标题 + 积分 */}
          <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', marginBottom: 8 }}>
            <div style={{ display: 'flex', alignItems: 'center', gap: 6 }}>
              <Cloud size={16} style={{ color: '#0ea5e9' }} />
              <h3 style={{ fontSize: 13, fontWeight: 700, margin: 0 }}>云端拉号</h3>
            </div>
            {points && (
              <div style={{ textAlign: 'right' }}>
                <div style={{ fontSize: 10, color: 'var(--text-secondary, #94a3b8)', textTransform: 'uppercase' }}>当前积分</div>
                <div style={{ fontSize: 20, fontWeight: 900 }}>{points.points_normal}</div>
                {points.points_trial > 0 && (
                  <div style={{ fontSize: 10, fontWeight: 700, color: '#0ea5e9' }}>+ {points.points_trial} 试用积分</div>
                )}
              </div>
            )}
          </div>

          {/* Trae 拉号来源：云端号池 / TraePool 卡密领取 */}
          {activeIde === 'trae' && (
            <div style={{ marginBottom: 8 }}>
              <div style={{ fontSize: 10, fontWeight: 700, color: 'var(--text-secondary, #94a3b8)', textTransform: 'uppercase', marginBottom: 4 }}>拉号来源</div>
              <div style={{ display: 'grid', gridTemplateColumns: '1fr 1fr', gap: 6 }}>
                {([
                  { id: 'cloud', label: '云端号池' },
                  { id: 'traepool', label: 'TraePool' },
                ] as const).map(item => {
                  const active = traePullSource === item.id;
                  return (
                    <button
                      key={item.id}
                      type="button"
                      onClick={() => {
                        setTraePullSource(item.id);
                        void invoke('patch_general_config', {
                          updates: { trae_switch_source: item.id },
                        }).catch(() => {});
                      }}
                      disabled={loading}
                      style={{
                        padding: '6px 8px', borderRadius: 6, border: '1px solid', fontSize: 12, fontWeight: 700,
                        borderColor: active ? `${meta.color}80` : 'var(--border-color, #e2e8f0)',
                        background: active ? `${meta.color}10` : 'transparent',
                        color: active ? meta.color : 'inherit',
                        cursor: 'pointer',
                      }}
                    >
                      {item.label}
                    </button>
                  );
                })}
              </div>
              {traePullSource === 'traepool' && (
                <div style={{ marginTop: 6, padding: '6px 8px', borderRadius: 6, border: '1px dashed var(--border-color, #e2e8f0)', fontSize: 11 }}>
                  <div style={{ display: 'flex', gap: 6 }}>
                    <input
                      value={traepoolCodeInput}
                      onChange={e => setTraepoolCodeInput(e.target.value)}
                      placeholder={traepoolCfg?.hasCode ? `已存 ${traepoolCfg.codeMasked}` : '粘贴 TraePool 卡密'}
                      style={{ flex: 1, minWidth: 0, padding: '4px 6px', borderRadius: 4, border: '1px solid var(--border-color, #e2e8f0)', background: 'transparent', fontSize: 11, color: 'inherit' }}
                    />
                    <button
                      type="button"
                      onClick={saveTraepoolCode}
                      disabled={traepoolBusy || !traepoolCodeInput.trim()}
                      style={{ padding: '4px 8px', borderRadius: 4, border: 'none', background: meta.color, color: '#fff', fontSize: 11, fontWeight: 700, cursor: 'pointer' }}
                    >
                      保存
                    </button>
                  </div>
                  <div style={{ marginTop: 4, color: 'var(--text-secondary, #94a3b8)' }}>
                    机器码 {traepoolCfg?.machineId ? `${traepoolCfg.machineId.slice(0, 12)}…` : '未找到'}
                    {' · '}服务 {traepoolCfg?.serverUrl || 'https://t0ym.xyz'}
                  </div>
                  {!traepoolCfg?.hasCode && (
                    <div style={{ marginTop: 2, color: '#f59e0b' }}>未配置卡密，拉号会失败</div>
                  )}
                </div>
              )}
            </div>
          )}

          {/* 账号类型选择 */}
          <div style={{ display: 'flex', flexDirection: 'column', gap: 4, marginBottom: 8 }}>
            {meta.accountTypes.map(type => {
              const isSelected = selectedType === type;
              const stockCount = stock[type] ?? 0;
              const isSoldOut = stockCount <= 0;
              return (
                <button
                  key={type}
                  type="button"
                  onClick={() => !isSoldOut && setSelectedType(type)}
                  disabled={loading || isSoldOut}
                  style={{
                    display: 'flex', alignItems: 'center', justifyContent: 'space-between',
                    padding: '6px 10px', borderRadius: 6, border: '1px solid',
                    borderColor: isSelected ? `${meta.color}80` : 'var(--border-color, #e2e8f0)',
                    background: isSelected ? `${meta.color}08` : 'transparent',
                    opacity: isSoldOut ? 0.5 : 1,
                    cursor: isSoldOut ? 'not-allowed' : 'pointer',
                    transition: 'all 0.15s',
                  }}
                >
                  <div style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
                    <div style={{
                      width: 16, height: 16, borderRadius: '50%', border: '2px solid',
                      borderColor: isSelected ? meta.color : '#cbd5e1',
                      background: isSelected ? meta.color : 'transparent',
                      display: 'flex', alignItems: 'center', justifyContent: 'center',
                    }}>
                      {isSelected && <div style={{ width: 6, height: 6, borderRadius: '50%', background: '#fff' }} />}
                    </div>
                    <span style={{ fontSize: 12, fontWeight: 700 }}>{meta.pullLabels[type] || type}</span>
                  </div>
                  <div style={{ display: 'flex', gap: 16, fontSize: 10 }}>
                    <div style={{ textAlign: 'right', color: stockCount > 0 ? 'var(--text-secondary)' : '#cbd5e1' }}>
                      <div style={{ fontWeight: 500, textTransform: 'uppercase' }}>库存</div>
                      <div style={{ fontWeight: 700, fontFamily: 'monospace' }}>{stockCount}</div>
                    </div>
                  </div>
                </button>
              );
            })}
          </div>

                    {/* pull buttons: disable Cursor cloud pull */}
          <div style={{ display: 'grid', gridTemplateColumns: '1fr 1fr', gap: 8, marginBottom: 8 }}>
            <button
              type="button"
              onClick={() => handlePull(false)}
              disabled={loading || !installPath || (activeIde === 'cursor' && !wuyouStatus?.cloudPullAvailable)}
              title={activeIde === 'cursor' ? 'Cursor cloud pull unavailable; switch from account list' : undefined}
              style={{ ...primaryBtnStyle, background: meta.color, color: '#fff', opacity: (activeIde === 'cursor' && !wuyouStatus?.cloudPullAvailable) ? 0.45 : 1 }}
            >
              {loading ? <Loader2 size={14} className="loading-spinner" /> : <ArrowRightLeft size={14} />}
              一键换号
            </button>
            <button
              type="button"
              onClick={() => handlePull(true)}
              disabled={loading || !installPath || (activeIde === 'cursor' && !wuyouStatus?.cloudPullAvailable)}
              title={activeIde === 'cursor' ? 'Cursor cloud pull unavailable' : undefined}
              style={{ ...secondaryBtnStyle, borderColor: meta.color, color: meta.color, opacity: (activeIde === 'cursor' && !wuyouStatus?.cloudPullAvailable) ? 0.45 : 1 }}
            >
              {loading ? <Loader2 size={14} className="loading-spinner" /> : <Download size={14} />}
              仅拉号
            </button>
          </div>
          {activeIde === 'cursor' && (
            <p style={{ margin: '0 0 8px', fontSize: 11, color: 'var(--text-secondary, #64748b)' }}>
              Cursor uses Cockpit account pool
              {cursorPoolTotal > 0 ? (" (total " + cursorPoolTotal + ", showing up to 200)") : ""}
              ; click a row to switch.
              {wuyouStatus && !wuyouStatus.backendReady ? (" Status: " + wuyouStatus.note) : ""}
            </p>
          )}

{/* 工具按钮行 */}
          <div style={{ display: 'flex', gap: 8, marginBottom: 8 }}>
            <button type="button" onClick={() => setShowCleanConfirm(true)} disabled={loading} style={toolBtnStyle}>
              <Trash2 size={12} /> 清理
            </button>
            {(activeIde === 'cursor' || activeIde === 'kiro' || activeIde === 'warp') && (
              <button type="button" onClick={handleRestoreMachineGuid} disabled={loading} style={toolBtnStyle}>
                <Shield size={12} /> 还原机器码
              </button>
            )}
          </div>

          {/* 路径选择 */}
          <div style={{ display: 'flex', alignItems: 'center', gap: 6, padding: '4px 6px', borderRadius: 6, border: '1px dashed var(--border-color, #e2e8f0)', background: 'var(--bg-secondary, #f8fafc)' }}>
            <button type="button" onClick={async () => {
              try {
                const selected = await openFileDialog({
                  directory: true,
                  multiple: false,
                  title: `选择 ${meta.label} 安装路径`,
                });
                if (selected) {
                  const path = Array.isArray(selected) ? selected[0] : selected;
                  setInstallPath(path);
                  notify('success', `路径已设置: ${path}`);
                }
              } catch {
                notify('error', '路径选择失败');
              }
            }} style={{ ...smallBtnStyle, flexShrink: 0 }}>
              <FolderOpen size={12} /> Path
            </button>
            <input
              type="text" value={installPath}
              onChange={e => setInstallPath(e.target.value)}
              placeholder="自动检测安装路径..."
              style={{ flex: 1, border: 'none', background: 'transparent', fontSize: 11, outline: 'none', color: 'inherit' }}
            />
          </div>

          {/* 加载状态 */}
          {loading && (
            <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'center', gap: 8, padding: 8, marginTop: 8, borderRadius: 6, background: `${meta.color}08` }}>
              <Loader2 size={16} className="loading-spinner" />
              <span style={{ fontSize: 12, fontWeight: 700 }}>正在获取账号...</span>
            </div>
          )}

          {/* 结果信息 */}
          {result && !loading && (
            <div style={{
              marginTop: 8, padding: 10, borderRadius: 6,
              border: `1px solid ${result.success ? '#86efac' : '#fca5a5'}`,
              background: result.success ? '#f0fdf4' : '#fef2f2',
              color: result.success ? '#166534' : '#991b1b',
            }}>
              <div style={{ fontSize: 13, fontWeight: 700 }}>
                {result.success ? '操作成功' : '操作失败'}
              </div>
              {result.email && (
                <div style={{ fontSize: 11, fontFamily: 'monospace', marginTop: 4, padding: '2px 6px', background: 'rgba(255,255,255,0.5)', borderRadius: 4, display: 'inline-block' }}>
                  {maskEmail(result.email)}
                </div>
              )}
              <div style={{ fontSize: 11, marginTop: 4, opacity: 0.8 }}>{result.message}</div>
              {!result.success && (
                <button type="button" onClick={async () => {
                  try {
                    const path = await nirvanaService.nirvanaExportSwitchLogs();
                    notify('success', `日志已导出: ${path}`);
                  } catch { notify('error', '导出日志失败'); }
                }} style={{ marginTop: 8, padding: '4px 12px', borderRadius: 6, background: '#fecaca', color: '#991b1b', fontSize: 11, border: 'none', cursor: 'pointer' }}>
                  导出日志
                </button>
              )}
            </div>
          )}
        </div>

        {/* ── 右列：账号列表 ── */}
        <div style={{ ...panelStyle, display: 'flex', flexDirection: 'column', minHeight: 0, overflow: 'hidden' }}>
          {/* 列表头部 */}
          <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', paddingBottom: 8, borderBottom: '1px solid var(--border-color, #e2e8f0)' }}>
            <div style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
              <h3 style={{ fontSize: 14, fontWeight: 700, margin: 0 }}>我的账号</h3>
              <span style={{ fontSize: 11, padding: '1px 8px', borderRadius: 10, background: 'var(--bg-secondary, #f1f5f9)', fontWeight: 700 }}>{accounts.length}</span>
            </div>
            <div style={{ display: 'flex', gap: 6, alignItems: 'center' }}>
              {/* 过滤器 */}
              <div style={{ display: 'flex', borderRadius: 6, background: 'var(--bg-secondary, #f1f5f9)', padding: 2 }}>
                {(['ALL', ...meta.accountTypes.slice(0, 2)] as const).map(f => (
                  <button key={f} type="button" onClick={() => setFilter(f as typeof filter)}
                    style={{
                      padding: '2px 8px', borderRadius: 4, fontSize: 11, fontWeight: 600, border: 'none', cursor: 'pointer',
                      background: filter === f ? '#fff' : 'transparent',
                      color: filter === f ? 'inherit' : 'var(--text-secondary)',
                      boxShadow: filter === f ? '0 1px 2px rgba(0,0,0,0.05)' : 'none',
                    }}
                  >{f === 'ALL' ? '全部' : f}</button>
                ))}
              </div>
              <button type="button" onClick={handleCopyAll} disabled={accounts.length === 0} style={smallBtnStyle} title="复制全部">
                <Copy size={12} />
              </button>
              <button type="button" onClick={loadAccounts} disabled={loadingAccounts} style={smallBtnStyle} title="刷新状态">
                {loadingAccounts ? <Loader2 size={12} className="loading-spinner" /> : <RefreshCw size={12} />}
              </button>
            </div>
          </div>

          {/* 账号列表 */}
          <div style={{ flex: 1, overflowY: 'auto', minHeight: 200, maxHeight: 500 }}>
            {loadingAccounts && accounts.length === 0 ? (
              <div style={{ display: 'flex', flexDirection: 'column', alignItems: 'center', justifyContent: 'center', padding: 40, color: 'var(--text-secondary)' }}>
                <Loader2 size={24} className="loading-spinner" />
                <span style={{ fontSize: 12, marginTop: 8 }}>加载账号数据...</span>
              </div>
            ) : filteredAccounts.length === 0 ? (
              <div style={{ display: 'flex', flexDirection: 'column', alignItems: 'center', justifyContent: 'center', padding: 40, color: 'var(--text-secondary)' }}>
                <Search size={24} style={{ opacity: 0.3 }} />
                <span style={{ fontSize: 12, fontWeight: 700, marginTop: 8 }}>暂无数据</span>
                <span style={{ fontSize: 11, marginTop: 4 }}>点击"一键换号"从云端获取账号</span>
              </div>
            ) : (
              filteredAccounts.map(acc => {
                const pb = planBadge(acc.accountType);
                const usagePct = acc.usageLimit ? Math.min((acc.usageCount ?? 0) / acc.usageLimit * 100, 100) : 0;
                const qc = quotaColor(100 - usagePct);
                const isSwitching = switchingId === acc.id;
                return (
                  <div key={acc.id} style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', padding: '8px 0', borderBottom: '1px solid var(--border-color, #f1f5f9)' }}>
                    <div style={{ flex: 1, minWidth: 0 }}>
                      <div style={{ display: 'flex', alignItems: 'center', gap: 6 }}>
                        <span style={{ fontSize: 12, fontWeight: 700, fontFamily: 'monospace', overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}>
                          {acc.email}
                        </span>
                        <span style={{ fontSize: 10, padding: '1px 6px', borderRadius: 4, fontWeight: 600, ...({ background: pb.color.includes('blue') ? '#dbeafe' : pb.color.includes('purple') ? '#f3e8ff' : pb.color.includes('emerald') ? '#d1fae5' : pb.color.includes('amber') ? '#fef3c7' : '#f1f5f9', color: pb.color.includes('blue') ? '#1d4ed8' : pb.color.includes('purple') ? '#7c3aed' : pb.color.includes('emerald') ? '#059669' : pb.color.includes('amber') ? '#d97706' : '#64748b' } as React.CSSProperties) }}>
                          {pb.label}
                        </span>
                        {acc.status && acc.status !== 'active' && (
                          <span style={{ fontSize: 10, padding: '1px 4px', borderRadius: 4, background: '#fef2f2', color: '#dc2626', border: '1px solid #fecaca' }}>失效</span>
                        )}
                      </div>
                      <div style={{ display: 'flex', alignItems: 'center', gap: 8, marginTop: 4, fontSize: 11, color: 'var(--text-secondary)' }}>
                        {/* 用量条 */}
                        {activeIde === 'cursor' && acc.autoPercentUsed != null ? (
                          <div style={{ display: 'flex', alignItems: 'center', gap: 4 }}>
                            <span style={{ fontSize: 10, color: 'var(--text-secondary)' }}>Auto</span>
                            <div style={{ width: 48, height: 6, borderRadius: 3, background: 'var(--bg-secondary, #e2e8f0)', overflow: 'hidden' }}>
                              <div style={{ height: '100%', borderRadius: 3, background: qc.bar, width: `${Math.min(acc.autoPercentUsed, 100)}%`, transition: 'width 0.3s' }} />
                            </div>
                            <span style={{ fontSize: 10, fontWeight: 700, ...({ color: qc.text.includes('emerald') ? '#059669' : qc.text.includes('amber') ? '#d97706' : qc.text.includes('red') ? '#dc2626' : '#94a3b8' } as React.CSSProperties) }}>
                              {Math.round(acc.autoPercentUsed)}%
                            </span>
                          </div>
                        ) : (activeIde === 'windsurf' || activeIde === 'kiro') ? (
                          <div style={{ display: 'flex', alignItems: 'center', gap: 6 }}>
                            <span style={{ fontSize: 10 }}>用量 {acc.usageCount ?? 0}/{acc.usageLimit || '∞'}</span>
                          </div>
                        ) : (
                          <span style={{ fontSize: 10 }}>用量 {acc.usageCount ?? 0}/{acc.usageLimit || '∞'}</span>
                        )}
                        {acc.expiresAt && (
                          <span style={{ fontSize: 10, opacity: 0.7 }}>
                            到期 {formatExpiry(acc.expiresAt)}
                            {daysUntil(acc.expiresAt) != null && ` (${daysUntil(acc.expiresAt)}天)`}
                          </span>
                        )}
                      </div>
                    </div>
                    {/* 操作按钮 */}
                    <div style={{ display: 'flex', gap: 4, alignItems: 'center', opacity: 0.6, transition: 'opacity 0.15s' }}
                      onMouseEnter={e => { (e.currentTarget as HTMLElement).style.opacity = '1'; }}
                      onMouseLeave={e => { (e.currentTarget as HTMLElement).style.opacity = '0.6'; }}
                    >
                      <button
                        type="button"
                        data-action-id={activeIde === 'cursor' ? `nirvana-cursor-switch-${acc.id}` : `nirvana-${activeIde}-switch-${acc.id}`}
                        onClick={() => handleSwitchAccount(acc)}
                        disabled={!!switchingId}
                        style={{
                        padding: '4px 12px', borderRadius: 6, fontSize: 11, fontWeight: 700, border: 'none', cursor: switchingId ? 'wait' : 'pointer',
                        background: isSwitching ? meta.color : '#1e293b', color: '#fff',
                        opacity: switchingId && !isSwitching ? 0.4 : 1,
                      }}>
                        {isSwitching ? '切换中...' : '切换'}
                      </button>
                      <button type="button" onClick={() => {
                        navigator.clipboard.writeText(acc.email).then(() => notify('success', '已复制')).catch(() => {});
                      }} style={{ padding: 4, borderRadius: 4, border: 'none', background: 'transparent', cursor: 'pointer', color: 'var(--text-secondary)' }}>
                        <Copy size={12} />
                      </button>
                      <button type="button" onClick={() => handleDeleteAccount(acc.id)} style={{ padding: 4, borderRadius: 4, border: 'none', background: 'transparent', cursor: 'pointer', color: '#ef4444' }}>
                        <Trash2 size={12} />
                      </button>
                    </div>
                  </div>
                );
              })
            )}
          </div>

          {/* 列表底部统计 */}
          {filteredAccounts.length > 0 && (
            <div style={{ borderTop: '1px solid var(--border-color, #e2e8f0)', padding: '6px 0', fontSize: 11, color: 'var(--text-secondary)', display: 'flex', justifyContent: 'space-between' }}>
              <span>共 {filteredAccounts.length} 个</span>
            </div>
          )}
        </div>
      </div>

      {/* ── 当前账号卡片 ── */}
      <div style={{ ...panelStyle, marginTop: 10 }}>
        <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', paddingBottom: 6, borderBottom: '1px solid var(--border-color, #e2e8f0)' }}>
          <div style={{ display: 'flex', alignItems: 'center', gap: 6 }}>
            <ShieldCheck size={16} style={{ color: '#0d9488' }} />
            <span style={{ fontSize: 12, fontWeight: 700 }}>当前账号</span>
            <span style={{ fontSize: 10, color: 'var(--text-secondary)' }}>60 秒自动刷新</span>
          </div>
          <button type="button" onClick={loadLocalAccount} disabled={loading} style={smallBtnStyle}>
            {loading ? <Loader2 size={12} className="loading-spinner" /> : <RefreshCw size={12} />}
            刷新
          </button>
        </div>
        <div style={{ padding: '8px 0' }}>
          {currentEmail ? (
            <div style={{ display: 'flex', flexDirection: 'column', gap: 8 }}>
              {/* 邮箱 + Plan */}
              <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', padding: '4px 8px', borderRadius: 6, background: 'var(--bg-secondary, #f8fafc)' }}>
                <div>
                  <div style={{ fontSize: 12, fontWeight: 700, fontFamily: 'monospace' }}>{maskEmail(currentEmail)}</div>
                  <div style={{ display: 'flex', alignItems: 'center', gap: 4, marginTop: 2 }}>
                    <div style={{ width: 6, height: 6, borderRadius: '50%', background: '#34d399', boxShadow: '0 0 8px rgba(52,211,153,0.5)' }} />
                    <span style={{ fontSize: 10, color: 'var(--text-secondary)' }}>在线</span>
                  </div>
                </div>
                <span style={{ fontSize: 11, padding: '2px 8px', borderRadius: 6, fontWeight: 700, ...({ background: currentPlan.color.includes('blue') ? '#dbeafe' : currentPlan.color.includes('purple') ? '#f3e8ff' : currentPlan.color.includes('amber') ? '#fef3c7' : '#f1f5f9', color: currentPlan.color.includes('blue') ? '#1d4ed8' : currentPlan.color.includes('purple') ? '#7c3aed' : currentPlan.color.includes('amber') ? '#d97706' : '#64748b' } as React.CSSProperties) }}>
                  {currentPlan.label}
                </span>
              </div>
              {/* 用量条 */}
              {activeIde === 'cursor' && autoPercent != null && (
                <div>
                  <div style={{ display: 'flex', justifyContent: 'space-between', fontSize: 11, marginBottom: 4 }}>
                    <span style={{ fontWeight: 600, color: 'var(--text-secondary)' }}>Auto 已使用</span>
                    <span style={{ fontWeight: 700, color: autoPercent >= 100 ? '#dc2626' : autoPercent >= 80 ? '#d97706' : 'inherit' }}>{Math.round(autoPercent)}%</span>
                  </div>
                  <div style={{ height: 6, borderRadius: 3, background: 'var(--bg-secondary, #e2e8f0)', overflow: 'hidden' }}>
                    <div style={{ height: '100%', borderRadius: 3, background: autoPercent >= 100 ? '#ef4444' : autoPercent >= 80 ? '#f59e0b' : '#10b981', width: `${Math.min(autoPercent, 100)}%`, transition: 'width 0.3s' }} />
                  </div>
                  {autoPercent >= 100 && (
                    <div style={{ display: 'flex', alignItems: 'center', gap: 6, marginTop: 6, padding: '4px 8px', borderRadius: 6, background: '#fef2f2', border: '1px solid #fecaca', fontSize: 11, color: '#dc2626' }}>
                      <AlertCircle size={14} /> Auto 额度已用完
                    </div>
                  )}
                </div>
              )}
              {(activeIde === 'windsurf' || activeIde === 'kiro') && (dailyPct != null || weeklyPct != null) && (
                <div style={{ display: 'grid', gridTemplateColumns: '1fr 1fr', gap: 8 }}>
                  {dailyPct != null && (
                    <div style={{ padding: '4px 8px', borderRadius: 6, background: 'var(--bg-secondary, #f8fafc)' }}>
                      <div style={{ display: 'flex', justifyContent: 'space-between', fontSize: 11, marginBottom: 4 }}>
                        <span style={{ color: 'var(--text-secondary)' }}>日用量</span>
                        <span style={{ fontWeight: 700, ...({ color: quotaColor(dailyPct).text.includes('emerald') ? '#059669' : quotaColor(dailyPct).text.includes('amber') ? '#d97706' : '#dc2626' } as React.CSSProperties) }}>{dailyPct}%</span>
                      </div>
                      <div style={{ height: 6, borderRadius: 3, background: 'var(--bg-secondary, #e2e8f0)', overflow: 'hidden' }}>
                        <div style={{ height: '100%', borderRadius: 3, background: quotaColor(dailyPct).bar, width: `${dailyPct}%` }} />
                      </div>
                    </div>
                  )}
                  {weeklyPct != null && (
                    <div style={{ padding: '4px 8px', borderRadius: 6, background: 'var(--bg-secondary, #f8fafc)' }}>
                      <div style={{ display: 'flex', justifyContent: 'space-between', fontSize: 11, marginBottom: 4 }}>
                        <span style={{ color: 'var(--text-secondary)' }}>周用量</span>
                        <span style={{ fontWeight: 700 }}>{weeklyPct}%</span>
                      </div>
                      <div style={{ height: 6, borderRadius: 3, background: 'var(--bg-secondary, #e2e8f0)', overflow: 'hidden' }}>
                        <div style={{ height: '100%', borderRadius: 3, background: quotaColor(weeklyPct).bar, width: `${weeklyPct}%` }} />
                      </div>
                    </div>
                  )}
                </div>
              )}
              {/* 底部信息条 */}
              <div style={{ display: 'flex', alignItems: 'center', gap: 8, padding: '4px 8px', borderRadius: 6, background: '#f0fdfa', border: '1px solid #99f6e4', fontSize: 11, color: '#0d9488' }}>
                <TrendingUp size={14} />
                <span>
                  {remainingDays != null ? `剩余 ${remainingDays} 天` : '-'}
                  {billingEnd ? ` · 到期 ${formatExpiry(billingEnd)}` : ''}
                </span>
              </div>
            </div>
          ) : (
            <div style={{ textAlign: 'center', padding: 16, color: 'var(--text-secondary)' }}>
              <Users size={24} style={{ opacity: 0.3, margin: '0 auto 8px' }} />
              <div style={{ fontSize: 12 }}>未检测到本地登录账号</div>
            </div>
          )}
        </div>
      </div>

      {/* ── 清理确认弹窗 ── */}
      {showCleanConfirm && (
        <div style={modalOverlayStyle} onClick={() => setShowCleanConfirm(false)}>
          <div style={modalStyle} onClick={e => e.stopPropagation()}>
            <div style={{ display: 'flex', alignItems: 'flex-start', gap: 12 }}>
              <div style={{ width: 40, height: 40, borderRadius: 10, background: '#ffedd5', display: 'flex', alignItems: 'center', justifyContent: 'center', flexShrink: 0 }}>
                <AlertCircle size={20} style={{ color: '#ea580c' }} />
              </div>
              <div>
                <h3 style={{ fontSize: 16, fontWeight: 700, margin: 0 }}>清理确认</h3>
                <p style={{ fontSize: 13, color: 'var(--text-secondary)', marginTop: 8 }}>
                  清理将关闭 {meta.label}、清除缓存数据并重启。确定继续？
                </p>
              </div>
            </div>
            <div style={{ display: 'flex', justifyContent: 'flex-end', gap: 8, marginTop: 20 }}>
              <button type="button" onClick={() => setShowCleanConfirm(false)} style={{ padding: '8px 16px', borderRadius: 8, border: '1px solid var(--border-color)', background: 'transparent', fontSize: 13, cursor: 'pointer' }}>取消</button>
              <button type="button" onClick={handleClean} style={{ padding: '8px 16px', borderRadius: 8, border: 'none', background: '#f97316', color: '#fff', fontSize: 13, fontWeight: 700, cursor: 'pointer' }}>确认清理</button>
            </div>
          </div>
        </div>
      )}

      {/* ── 切换结果弹窗 ── */}
      {showSwitchResult.isOpen && (
        <div style={modalOverlayStyle} onClick={() => setShowSwitchResult(p => ({ ...p, isOpen: false }))}>
          <div style={modalStyle} onClick={e => e.stopPropagation()}>
            <div style={{ display: 'flex', alignItems: 'center', gap: 12 }}>
              {showSwitchResult.success ? (
                <CheckCircle size={24} style={{ color: '#10b981' }} />
              ) : (
                <XCircle size={24} style={{ color: '#ef4444' }} />
              )}
              <div>
                <h3 style={{ fontSize: 14, fontWeight: 700, margin: 0 }}>
                  {showSwitchResult.success ? '切换成功' : '切换失败'}
                </h3>
                {showSwitchResult.email && (
                  <div style={{ fontSize: 11, fontFamily: 'monospace', marginTop: 4, padding: '2px 6px', background: 'var(--bg-secondary)', borderRadius: 4, display: 'inline-block' }}>
                    {maskEmail(showSwitchResult.email)}
                  </div>
                )}
                <p style={{ fontSize: 12, color: 'var(--text-secondary)', marginTop: 4 }}>{showSwitchResult.message}</p>
              </div>
            </div>
            <div style={{ display: 'flex', justifyContent: 'flex-end', marginTop: 16 }}>
              <button type="button" data-action-id="nirvana-switch-result-ok" onClick={() => setShowSwitchResult(p => ({ ...p, isOpen: false }))} style={{ padding: '6px 16px', borderRadius: 8, border: 'none', background: '#1e293b', color: '#fff', fontSize: 12, fontWeight: 700, cursor: 'pointer' }}>
                确定
              </button>
            </div>
          </div>
        </div>
      )}

      {/* ── FAQ 弹窗 ── */}
      {showFaq && (
        <div style={modalOverlayStyle} onClick={() => setShowFaq(false)}>
          <div style={{ ...modalStyle, maxWidth: 600 }} onClick={e => e.stopPropagation()}>
            <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', marginBottom: 16 }}>
              <h3 style={{ fontSize: 16, fontWeight: 700, margin: 0 }}>{meta.label} 常见问题</h3>
              <button type="button" onClick={() => setShowFaq(false)} style={{ border: 'none', background: 'transparent', cursor: 'pointer' }}><X size={18} /></button>
            </div>
            <div style={{ maxHeight: '60vh', overflowY: 'auto' }}>
              {[
                { error: '等待秒数', reason: '云端有冷却机制，防止频繁拉号', solution: '等待提示的秒数后重试' },
                { error: '库存不足', reason: '该类型账号已被拉完', solution: '稍后再试，或选择其他类型' },
                { error: '积分不足', reason: '账户积分不够本次拉号', solution: '在充值页面补充积分' },
                { error: '网络错误', reason: '无法连接云端服务', solution: '检查网络连接和代理设置' },
                { error: '路径未找到', reason: `${meta.label} 安装路径不正确`, solution: '手动指定正确的安装路径' },
              ].map((item, i) => (
                <div key={i} style={{ padding: 12, borderRadius: 8, border: '1px solid var(--border-color, #e2e8f0)', background: 'var(--bg-secondary, #f8fafc)', marginBottom: 8 }}>
                  <div style={{ fontSize: 12, fontWeight: 700 }}>{item.error}</div>
                  <div style={{ fontSize: 11, color: 'var(--text-secondary)', marginTop: 4 }}>原因：{item.reason}</div>
                  <div style={{ fontSize: 11, color: '#059669', marginTop: 4 }}>解决：{item.solution}</div>
                </div>
              ))}
            </div>
            <button type="button" onClick={() => setShowFaq(false)} style={{ width: '100%', padding: 8, borderRadius: 8, border: 'none', background: 'var(--bg-secondary, #f1f5f9)', fontSize: 13, cursor: 'pointer', marginTop: 12 }}>
              知道了
            </button>
          </div>
        </div>
      )}
    </div>
  );
}

// ──────────────────────────── 样式常量 ────────────────────────────

const panelStyle: React.CSSProperties = {
  borderRadius: 10, border: '1px solid var(--border-color, #e2e8f0)',
  background: 'var(--bg-primary, #fff)', padding: 12,
  boxShadow: '0 2px 20px rgba(0,0,0,0.04)',
};

const primaryBtnStyle: React.CSSProperties = {
  display: 'flex', alignItems: 'center', justifyContent: 'center', gap: 6,
  padding: '8px 12px', borderRadius: 8, fontSize: 12, fontWeight: 700,
  border: 'none', cursor: 'pointer', transition: 'all 0.15s',
};

const secondaryBtnStyle: React.CSSProperties = {
  display: 'flex', alignItems: 'center', justifyContent: 'center', gap: 6,
  padding: '8px 12px', borderRadius: 8, fontSize: 12, fontWeight: 700,
  border: '1px solid', background: 'transparent', cursor: 'pointer', transition: 'all 0.15s',
};

const toolBtnStyle: React.CSSProperties = {
  display: 'flex', alignItems: 'center', gap: 4, flex: 1,
  padding: '6px 10px', borderRadius: 6, fontSize: 11, fontWeight: 600,
  border: '1px dashed var(--border-color, #e2e8f0)', background: 'transparent',
  cursor: 'pointer', justifyContent: 'center',
};

const smallBtnStyle: React.CSSProperties = {
  display: 'flex', alignItems: 'center', gap: 4,
  padding: '3px 8px', borderRadius: 6, fontSize: 10, fontWeight: 600,
  border: '1px solid var(--border-color, #e2e8f0)', background: 'var(--bg-primary, #fff)',
  cursor: 'pointer',
};

const modalOverlayStyle: React.CSSProperties = {
  position: 'fixed', inset: 0, zIndex: 9999,
  display: 'flex', alignItems: 'center', justifyContent: 'center',
  background: 'rgba(0,0,0,0.2)', backdropFilter: 'blur(4px)', padding: 16,
};

const modalStyle: React.CSSProperties = {
  width: '100%', maxWidth: 400, borderRadius: 12,
  background: 'var(--bg-primary, #fff)', padding: 20,
  boxShadow: '0 25px 50px rgba(0,0,0,0.15)',
};
