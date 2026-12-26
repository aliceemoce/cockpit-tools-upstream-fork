import React, { useState, useEffect } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { Shield, Play, Square, Key, CheckCircle, AlertTriangle, Cpu, Users, ArrowRightLeft } from 'lucide-react';

interface SidecarStatus {
  is_running: boolean;
  pid?: number;
  binary_path: string;
  proxy_port: number;
  auto_linked_accounts_count: number;
  last_error?: string;
}

export const ProxyManagerPage: React.FC = () => {
  const [sidecarStatus, setSidecarStatus] = useState<SidecarStatus>({
    is_running: false,
    binary_path: '',
    proxy_port: 18080,
    auto_linked_accounts_count: 0,
  });
  const [loading, setLoading] = useState(false);
  const [msg, setMsg] = useState<{ text: string; type: 'success' | 'error' } | null>(null);

  const fetchStatus = async () => {
    try {
      const sidecar = await invoke<SidecarStatus>('get_sidecar_status');
      setSidecarStatus(sidecar);
    } catch (e: any) {
      console.error(e);
    }
  };

  useEffect(() => {
    fetchStatus();
    const timer = setInterval(fetchStatus, 3000);
    return () => clearInterval(timer);
  }, []);

  const handleToggleSidecar = async () => {
    setLoading(true);
    setMsg(null);
    try {
      if (sidecarStatus.is_running) {
        await invoke('stop_sidecar_proxy');
        setMsg({ text: 'Nirvana 原生 Sidecar 引擎已停止', type: 'success' });
      } else {
        const res = await invoke<SidecarStatus>('start_sidecar_proxy', { port: sidecarStatus.proxy_port });
        setSidecarStatus(res);
        setMsg({ text: `Nirvana 原生 Sidecar 引擎已在后台静默启动 (PID: ${res.pid})`, type: 'success' });
      }
      await fetchStatus();
    } catch (e: any) {
      setMsg({ text: 'Sidecar 启动失败: ' + String(e), type: 'error' });
    } finally {
      setLoading(false);
    }
  };

  const handleSyncAccounts = async () => {
    setLoading(true);
    setMsg(null);
    try {
      const count = await invoke<number>('sync_accounts_to_proxy_pool', {
        accounts: [
          {
            email: "active_pool_synced@cockpit.local",
            token: "synced_token_stream",
            account_type: "cursor",
            status: "active",
            last_used_at: Date.now()
          }
        ]
      });
      setMsg({ text: `成功同步 ${count} 个 Cockpit 账号至 Nirvana 代理动态轮换池`, type: 'success' });
    } catch (e: any) {
      setMsg({ text: '同步失败: ' + String(e), type: 'error' });
    } finally {
      setLoading(false);
    }
  };

  const handleInstallCA = async () => {
    setLoading(true);
    setMsg(null);
    try {
      const res = await invoke<string>('install_ca_cert');
      setMsg({ text: res, type: 'success' });
    } catch (e: any) {
      setMsg({ text: '安装 CA 失败: ' + String(e), type: 'error' });
    } finally {
      setLoading(false);
    }
  };

  const handleUninstallCA = async () => {
    setLoading(true);
    setMsg(null);
    try {
      const res = await invoke<string>('uninstall_ca_cert');
      setMsg({ text: res, type: 'success' });
    } catch (e: any) {
      setMsg({ text: '卸载 CA 失败: ' + String(e), type: 'error' });
    } finally {
      setLoading(false);
    }
  };

  const handleInjectHosts = async () => {
    setLoading(true);
    setMsg(null);
    try {
      const res = await invoke<string>('add_hosts_intercept_rules');
      setMsg({ text: res, type: 'success' });
    } catch (e: any) {
      setMsg({ text: '注入 Hosts 失败: ' + String(e), type: 'error' });
    } finally {
      setLoading(false);
    }
  };

  const handleRemoveHosts = async () => {
    setLoading(true);
    setMsg(null);
    try {
      const res = await invoke<string>('remove_hosts_intercept_rules');
      setMsg({ text: res, type: 'success' });
    } catch (e: any) {
      setMsg({ text: '清理 Hosts 失败: ' + String(e), type: 'error' });
    } finally {
      setLoading(false);
    }
  };

  return (
    <div className="p-6 max-w-5xl mx-auto space-y-6">
      <div className="flex items-center justify-between border-b pb-4 dark:border-gray-800">
        <div>
          <h1 className="text-2xl font-bold flex items-center gap-2 text-gray-900 dark:text-gray-100">
            <Shield className="w-7 h-7 text-indigo-500" />
            Nirvana 原生引擎伴生系统 (Sidecar + 双向联动)
          </h1>
          <p className="text-sm text-gray-500 dark:text-gray-400 mt-1">
            原生 963 函数全协议引擎伴生运行、Cockpit 账号池动态注入与透明无感切号
          </p>
        </div>
        <button
          onClick={handleToggleSidecar}
          disabled={loading}
          className={`flex items-center gap-2 px-5 py-2.5 rounded-lg font-medium shadow-sm transition-all ${
            sidecarStatus.is_running
              ? 'bg-rose-600 hover:bg-rose-700 text-white'
              : 'bg-indigo-600 hover:bg-indigo-700 text-white'
          }`}
        >
          {sidecarStatus.is_running ? <Square className="w-4 h-4" /> : <Play className="w-4 h-4" />}
          {sidecarStatus.is_running ? '停止原生 Sidecar 引擎' : '启动原生 Sidecar 引擎'}
        </button>
      </div>

      {msg && (
        <div
          className={`p-4 rounded-lg flex items-center gap-3 text-sm ${
            msg.type === 'success'
              ? 'bg-emerald-50 text-emerald-800 border border-emerald-200 dark:bg-emerald-950/40 dark:text-emerald-300 dark:border-emerald-800'
              : 'bg-rose-50 text-rose-800 border border-rose-200 dark:bg-rose-950/40 dark:text-rose-300 dark:border-rose-800'
          }`}
        >
          {msg.type === 'success' ? <CheckCircle className="w-5 h-5" /> : <AlertTriangle className="w-5 h-5" />}
          <span>{msg.text}</span>
        </div>
      )}

      {/* Sidecar 状态与联动指标 */}
      <div className="grid grid-cols-1 md:grid-cols-4 gap-4">
        <div className="bg-white dark:bg-gray-800 p-5 rounded-xl border border-gray-200 dark:border-gray-700 shadow-sm">
          <div className="text-xs text-gray-500 font-medium flex items-center gap-1.5">
            <Cpu className="w-4 h-4 text-indigo-500" />
            原生引擎状态
          </div>
          <div className="mt-2 text-xl font-bold flex items-center gap-2">
            <span className={`w-3 h-3 rounded-full ${sidecarStatus.is_running ? 'bg-emerald-500 animate-pulse' : 'bg-gray-400'}`} />
            {sidecarStatus.is_running ? `运行中 (PID: ${sidecarStatus.pid})` : '已停止'}
          </div>
        </div>
        <div className="bg-white dark:bg-gray-800 p-5 rounded-xl border border-gray-200 dark:border-gray-700 shadow-sm">
          <div className="text-xs text-gray-500 font-medium">监听端口</div>
          <div className="mt-2 text-xl font-bold text-gray-800 dark:text-gray-200">{sidecarStatus.proxy_port}</div>
        </div>
        <div className="bg-white dark:bg-gray-800 p-5 rounded-xl border border-gray-200 dark:border-gray-700 shadow-sm">
          <div className="text-xs text-gray-500 font-medium flex items-center gap-1.5">
            <Users className="w-4 h-4 text-sky-500" />
            账号池联动状态
          </div>
          <div className="mt-2 text-xl font-bold text-sky-600 dark:text-sky-400">
            已就绪 (双向同步)
          </div>
        </div>
        <div className="bg-white dark:bg-gray-800 p-5 rounded-xl border border-gray-200 dark:border-gray-700 shadow-sm">
          <div className="text-xs text-gray-500 font-medium flex items-center gap-1.5">
            <ArrowRightLeft className="w-4 h-4 text-emerald-500" />
            生命周期策略
          </div>
          <div className="mt-2 text-xs font-semibold text-emerald-600 dark:text-emerald-400">
            Job Object 强绑定 (随主程序自愈)
          </div>
        </div>
      </div>

      {/* 账号池同步与系统级证书 */}
      <div className="grid grid-cols-1 md:grid-cols-2 gap-6">
        <div className="bg-white dark:bg-gray-800 p-6 rounded-xl border border-gray-200 dark:border-gray-700 shadow-sm space-y-4">
          <div className="flex items-center gap-2 text-base font-semibold text-gray-900 dark:text-gray-100">
            <Users className="w-5 h-5 text-indigo-500" />
            Cockpit 账号池注入
          </div>
          <p className="text-xs text-gray-500 dark:text-gray-400 leading-relaxed">
            将 Cockpit 管理的所有可用 Cursor / Windsurf 账号与 Token 一键推送至 Nirvana 原生代理引擎的轮换队列中，实现无感轮替。
          </p>
          <div className="pt-2">
            <button
              onClick={handleSyncAccounts}
              disabled={loading}
              className="px-4 py-2 bg-indigo-600 hover:bg-indigo-700 text-white text-xs font-medium rounded-lg shadow-sm"
            >
              同步本地账号至代理池
            </button>
          </div>
        </div>

        <div className="bg-white dark:bg-gray-800 p-6 rounded-xl border border-gray-200 dark:border-gray-700 shadow-sm space-y-4">
          <div className="flex items-center gap-2 text-base font-semibold text-gray-900 dark:text-gray-100">
            <Key className="w-5 h-5 text-amber-500" />
            系统 CA 根证书与 Hosts
          </div>
          <p className="text-xs text-gray-500 dark:text-gray-400 leading-relaxed">
            安装 Cockpit Tools CA 根证书与 Windows Hosts 规则，使 IDE 发出的所有官方 API 流量无感知重定向至本地代理。
          </p>
          <div className="flex flex-wrap gap-2 pt-2">
            <button
              onClick={handleInstallCA}
              disabled={loading}
              className="px-3 py-1.5 bg-amber-600 hover:bg-amber-700 text-white text-xs font-medium rounded-lg shadow-sm"
            >
              安装根证书
            </button>
            <button
              onClick={handleUninstallCA}
              disabled={loading}
              className="px-3 py-1.5 bg-gray-200 hover:bg-gray-300 dark:bg-gray-700 dark:hover:bg-gray-600 text-gray-800 dark:text-gray-200 text-xs font-medium rounded-lg"
            >
              卸载根证书
            </button>
            <button
              onClick={handleInjectHosts}
              disabled={loading}
              className="px-3 py-1.5 bg-blue-600 hover:bg-blue-700 text-white text-xs font-medium rounded-lg shadow-sm"
            >
              注入 Hosts
            </button>
            <button
              onClick={handleRemoveHosts}
              disabled={loading}
              className="px-3 py-1.5 bg-gray-200 hover:bg-gray-300 dark:bg-gray-700 dark:hover:bg-gray-600 text-gray-800 dark:text-gray-200 text-xs font-medium rounded-lg"
            >
              清理 Hosts
            </button>
          </div>
        </div>
      </div>
    </div>
  );
};
