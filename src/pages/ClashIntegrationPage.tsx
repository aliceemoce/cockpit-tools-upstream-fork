import React, { useState, useEffect } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { Network, RefreshCw, Zap, CheckCircle, AlertTriangle, Layers, Radio } from 'lucide-react';

interface ClashGroup {
  name: string;
  group_type: string;
  current_node: string;
  all_nodes: string[];
}

export const ClashIntegrationPage: React.FC = () => {
  const [apiUrl, setApiUrl] = useState('http://127.0.0.1:9090');
  const [secret, setSecret] = useState('');
  const [groups, setGroups] = useState<ClashGroup[]>([]);
  const [delays, setDelays] = useState<Record<string, number>>({});
  const [loading, setLoading] = useState(false);
  const [msg, setMsg] = useState<{ text: string; type: 'success' | 'error' } | null>(null);

  const fetchGroups = async () => {
    setLoading(true);
    setMsg(null);
    try {
      const res = await invoke<ClashGroup[]>('get_clash_groups', { apiUrl, secret: secret || undefined });
      setGroups(res);
    } catch (e: any) {
      setMsg({ text: '获取 Clash 策略组失败: ' + String(e), type: 'error' });
    } finally {
      setLoading(false);
    }
  };

  useEffect(() => {
    fetchGroups();
  }, []);

  const handleSelectNode = async (groupName: string, nodeName: string) => {
    try {
      await invoke('select_clash_proxy_node', {
        groupName,
        nodeName,
        apiUrl,
        secret: secret || undefined,
      });
      setMsg({ text: `已将策略组 [${groupName}] 切换为节点 [${nodeName}]`, type: 'success' });
      await fetchGroups();
    } catch (e: any) {
      setMsg({ text: '切换节点失败: ' + String(e), type: 'error' });
    }
  };

  const handleTestDelay = async (nodeName: string) => {
    try {
      const delay = await invoke<number>('test_clash_proxy_delay', {
        proxyName: nodeName,
        apiUrl,
        secret: secret || undefined,
      });
      setDelays((prev) => ({ ...prev, [nodeName]: delay }));
    } catch (e: any) {
      setDelays((prev) => ({ ...prev, [nodeName]: -1 }));
    }
  };

  const handleAutoSelect = async (groupName: string) => {
    setLoading(true);
    try {
      const best = await invoke<string>('auto_select_fastest_clash_node', {
        groupName,
        apiUrl,
        secret: secret || undefined,
      });
      setMsg({ text: `自动优选完成，已切换至延迟最低节点: ${best}`, type: 'success' });
      await fetchGroups();
    } catch (e: any) {
      setMsg({ text: '自动优选失败: ' + String(e), type: 'error' });
    } finally {
      setLoading(false);
    }
  };

  return (
    <div className="p-6 max-w-5xl mx-auto space-y-6">
      <div className="flex items-center justify-between border-b pb-4 dark:border-gray-800">
        <div>
          <h1 className="text-2xl font-bold flex items-center gap-2 text-gray-900 dark:text-gray-100">
            <Network className="w-7 h-7 text-sky-500" />
            Clash 代理组深度集成
          </h1>
          <p className="text-sm text-gray-500 dark:text-gray-400 mt-1">
            动态获取 Clash / Mihomo 策略组、实时节点延迟测速与智能路由出口控制
          </p>
        </div>
        <button
          onClick={fetchGroups}
          disabled={loading}
          className="flex items-center gap-2 px-4 py-2 bg-sky-600 hover:bg-sky-700 text-white rounded-lg font-medium shadow-sm transition-all text-sm"
        >
          <RefreshCw className={`w-4 h-4 ${loading ? 'animate-spin' : ''}`} />
          刷新策略组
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

      {/* 控制器连接配置 */}
      <div className="bg-white dark:bg-gray-800 p-5 rounded-xl border border-gray-200 dark:border-gray-700 shadow-sm flex flex-wrap items-center gap-4 text-sm">
        <div className="flex items-center gap-2">
          <span className="font-medium text-gray-700 dark:text-gray-300">API 地址:</span>
          <input
            type="text"
            value={apiUrl}
            onChange={(e) => setApiUrl(e.target.value)}
            className="px-3 py-1.5 border rounded-lg dark:bg-gray-900 dark:border-gray-700 text-xs w-56"
            placeholder="http://127.0.0.1:9090"
          />
        </div>
        <div className="flex items-center gap-2">
          <span className="font-medium text-gray-700 dark:text-gray-300">Secret:</span>
          <input
            type="password"
            value={secret}
            onChange={(e) => setSecret(e.target.value)}
            className="px-3 py-1.5 border rounded-lg dark:bg-gray-900 dark:border-gray-700 text-xs w-44"
            placeholder="可选"
          />
        </div>
      </div>

      {/* 策略组与节点列表 */}
      <div className="space-y-4">
        {groups.length === 0 && !loading && (
          <div className="bg-white dark:bg-gray-800 p-8 text-center rounded-xl border border-dashed border-gray-300 dark:border-gray-700 text-gray-500">
            暂未检测到 Clash 控制器连接，请确保 Clash/Mihomo 已启动并在 9090 端口监听。
          </div>
        )}

        {groups.map((group) => (
          <div
            key={String(group.name)}
            className="bg-white dark:bg-gray-800 p-5 rounded-xl border border-gray-200 dark:border-gray-700 shadow-sm space-y-3"
          >
            <div className="flex items-center justify-between">
              <div className="flex items-center gap-2">
                <Layers className="w-5 h-5 text-sky-500" />
                <span className="font-semibold text-gray-900 dark:text-gray-100">{String(group.name)}</span>
                <span className="text-xs px-2 py-0.5 bg-gray-100 dark:bg-gray-700 rounded text-gray-600 dark:text-gray-300">
                  {group.group_type}
                </span>
              </div>
              <button
                onClick={() => handleAutoSelect(String(group.name))}
                className="flex items-center gap-1 text-xs px-3 py-1.5 bg-sky-50 dark:bg-sky-950/40 text-sky-600 dark:text-sky-300 border border-sky-200 dark:border-sky-800 rounded-lg hover:bg-sky-100"
              >
                <Zap className="w-3.5 h-3.5" />
                自动优选最快节点
              </button>
            </div>

            {/* 节点选择卡片 */}
            <div className="grid grid-cols-2 sm:grid-cols-3 md:grid-cols-4 gap-2 pt-2">
              {group.all_nodes.map((node) => {
                const isCurrent = node === group.current_node;
                const delay = delays[node];
                return (
                  <div
                    key={node}
                    onClick={() => handleSelectNode(String(group.name), node)}
                    className={`p-2.5 rounded-lg border text-xs cursor-pointer transition-all flex flex-col justify-between ${
                      isCurrent
                        ? 'border-sky-500 bg-sky-50/60 dark:bg-sky-950/40 font-medium text-sky-900 dark:text-sky-200'
                        : 'border-gray-200 dark:border-gray-700 hover:border-gray-300 dark:hover:border-gray-600 bg-gray-50/50 dark:bg-gray-900/40'
                    }`}
                  >
                    <div className="flex items-center justify-between gap-1">
                      <span className="truncate">{node}</span>
                      {isCurrent && <Radio className="w-3.5 h-3.5 text-sky-500 shrink-0" />}
                    </div>
                    <div className="mt-1 flex items-center justify-between text-[10px] text-gray-400">
                      <button
                        onClick={(e) => {
                          e.stopPropagation();
                          handleTestDelay(node);
                        }}
                        className="hover:text-sky-500 underline"
                      >
                        测速
                      </button>
                      {delay !== undefined && (
                        <span className={delay > 0 && delay < 300 ? 'text-emerald-500 font-medium' : 'text-rose-500'}>
                          {delay > 0 ? `${delay}ms` : '超时'}
                        </span>
                      )}
                    </div>
                  </div>
                );
              })}
            </div>
          </div>
        ))}
      </div>
    </div>
  );
};
