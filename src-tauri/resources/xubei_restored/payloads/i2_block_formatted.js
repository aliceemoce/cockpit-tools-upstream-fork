/**
 * i2 注入块 — CursorSeamless 自动换号轮询引擎
 * ================================================
 *
 * 注入位置：workbench.desktop.main.js（紧跟 i1 块之后）
 * 标记：/*i2s*//*wxv=VERSION*/ ... /*i2e*/
 *
 * 功能：
 *   1. 每秒轮询本地无感服务 /api/get-token 获取新账号
 *   2. 将新 token/email/machineIds 写入 Cursor store
 *   3. 自动检测用量（/api/check-usage）触发换号
 *   4. 自动检测限速标记（/api/ratelimit-check）触发换号
 *   5. 拦截 fetch 响应，检测 HTTP 429/403 触发换号
 *   6. 重写请求头/体中的旧机器标识符为新标识符
 *
 * 来源：从已注入的 Cursor 3.5.33 workbench.desktop.main.js 提取
 */

/*i2s*//*wxv=3.0.5*/
try {
    // ─── 防重复启动 ───
    if (window.__csSeamlessRunning) {
        throw "__cs_dup";
    }
    window.__csSeamlessRunning = true;

    // ═══════════════════════════════════════
    // 1. 状态变量
    // ═══════════════════════════════════════

    /** 上次应用的 token */
    var _lastAppliedToken = (window.store && window.store.get("cursorAuth/accessToken", -1)) || "";

    /** 上次通知的邮箱 */
    var _lastNotifiedEmail = "";

    /** 上次 machineIds 修订号 */
    var _lastMachineIdsRev = -1;

    /** ID 映射表（旧→新） */
    var _csMap = [];

    /** 换号状态锁 */
    var _gSwitching = false;

    /** 上次成功时间戳 */
    var _gLastSuccess = 0;

    /** 连续失败计数 */
    var _gConsecFail = 0;

    /** 换号后静默期截止 timestamp */
    var _gPostSwitchUntil = 0;

    /** 退避参数 */
    var _gBaseCooldown = 30000;   // 基础冷却 30s
    var _gMaxCooldown = 90000;    // 最大冷却 90s

    /** 重置锁 */
    var _gResetting = false;

    /** 额度用尽提示文案 */
    var _LIMIT_HINT_MSG = "若换号成功但对话仍提示 limit：请先新开 Agent 对话；"
        + "仍不行请在助手中「还原 Cursor」后再「获取账号并登录」。";

    /** 自动换号开关（由 /api/get-token 配置控制） */
    var _autoSwitchEnabled = false;

    /** 保存原始 fetch 引用 */
    var _origFetch = window.fetch;

    /** 候选端口列表 */
    var _csPorts = [14520, 14521, 14522, 14523, 14524, 35420, 35421, 35422, 35423, 35424];

    /** 当前使用的端口 */
    var _csPort = 14520;

    /** 是否需要重新探测端口 */
    var _csNeedResolve = true;

    /** 换号后静默期（ms） */
    var _POST_SWITCH_GRACE_MS = 90000;

    /** 用量轮询间隔（ms） */
    var _USAGE_POLL_MS = 20000;

    /** 限速标记轮询间隔（ms） */
    var _RL_POLL_MS = 2000;

    // ═══════════════════════════════════════
    // 2. 端口探测
    // ═══════════════════════════════════════

    /**
     * 构建本地服务 URL
     * @param {string} p - API 路径
     * @returns {string} 完整 URL
     */
    function _csUrl(p) {
        return "http://127.0.0.1:" + _csPort + p;
    }

    /**
     * 探测可用的无感服务端口
     * 遍历候选端口列表，发送 /api/ping 验证
     * @returns {Promise<boolean>} 是否找到可用端口
     */
    async function _csResolveBase() {
        for (var _ci = 0; _ci < _csPorts.length; _ci++) {
            var _cp = _csPorts[_ci];
            try {
                var _cr = await _origFetch(
                    "http://127.0.0.1:" + _cp + "/api/ping",
                    { signal: AbortSignal.timeout(800) }
                );
                if (_cr.ok) {
                    var _cd = await _cr.json();
                    if (_cd && _cd.service === "wuxian-assistant" && _cd.owner === "cockpit-tools") {
                        _csPort = _cp;
                        _csNeedResolve = false;
                        try { console.log("[CursorSeamless] resolved port:", _cp); } catch (_) {}
                        return true;
                    }
                }
            } catch (_ce) {
                // 端口无响应，继续下一个
            }
        }
        _csNeedResolve = true;
        return false;
    }

    // ═══════════════════════════════════════
    // 3. 退避冷却
    // ═══════════════════════════════════════

    /**
     * 计算当前换号冷却时间（指数退避）
     * @returns {number} 冷却时间（ms）
     */
    function _switchCooldown() {
        if (_gConsecFail <= 0) return _gBaseCooldown;
        return Math.min(_gBaseCooldown * Math.pow(2, _gConsecFail), _gMaxCooldown);
    }

    // ═══════════════════════════════════════
    // 4. 自动换号核心
    // ═══════════════════════════════════════

    /**
     * 触发自动换号
     * @param {string} reason - 触发原因
     * @param {Object} extra - 附加信息（url/status/snippet）
     */
    function _doSwitch(reason, extra) {
        if (!_autoSwitchEnabled) return;
        if (_gSwitching) return;

        // 换号后静默期内跳过 limit 触发的换号
        if (String(reason || "").indexOf("limit") >= 0 && Date.now() < _gPostSwitchUntil) {
            try { console.log("[CursorSeamless] skip auto-switch (post-switch grace)"); } catch (_) {}
            return;
        }

        // 冷却检查
        var now = Date.now();
        if (now - _gLastSuccess < _switchCooldown()) return;

        _gSwitching = true;
        console.log('[CursorSeamless] ' + reason + ', auto-switching... (fails:' + _gConsecFail + ')');

        // 显示加载通知
        var _lid;
        if (window.$csLoading) {
            _lid = window.$csLoading(
                '检测到账号额度用尽，正在自动切换账号（约需数秒，请勿手动操作）…'
            );
        }

        // 构建请求体
        var _body = { reason: String(reason || "") };
        try {
            if (extra && typeof extra === "object") {
                if (extra.url) _body.url = String(extra.url).substring(0, 300);
                if (extra.status) _body.status = extra.status;
                if (extra.snippet) _body.snippet = String(extra.snippet).substring(0, 160);
            }
        } catch (_) {}

        // 发送换号请求
        _origFetch(_csUrl('/api/auto-switch'), {
            method: 'POST',
            headers: { 'Content-Type': 'application/json' },
            body: JSON.stringify(_body),
            signal: AbortSignal.timeout(30000),
        })
        .then(function (r) { return r.json(); })
        .then(function (d) {
            // 隐藏加载通知
            if (window.$csHideLoading && _lid) {
                window.$csHideLoading(_lid);
            }

            if (d.success) {
                // 换号成功
                _gLastSuccess = Date.now();
                _gConsecFail = 0;
                _gPostSwitchUntil = Date.now() + _POST_SWITCH_GRACE_MS;

                // limit 触发时显示提示
                if (String(reason || "").indexOf("limit") >= 0) {
                    try {
                        if (window.$csWarning) {
                            window.$csWarning("已自动换号。" + _LIMIT_HINT_MSG, { duration: 22000 });
                        }
                    } catch (_lsh) {}
                }
            } else if (d.expired) {
                // 激活码到期
                if (window.$csError) {
                    window.$csError(d.message || "激活码已到期，请联系客服续费", { duration: 15000 });
                }
                _gLastSuccess = Date.now() + 120000;
                _gConsecFail = 0;
            } else if (d.usage_gate) {
                // 用量门槛未达（正常跳过）
                _gLastSuccess = Date.now();
                _gConsecFail = 0;
                try { console.log("[CursorSeamless] usage gate skip: " + (d.message || "below threshold")); } catch (_) {}
            } else {
                // 其他失败
                _gConsecFail++;
                _gLastSuccess = Date.now();
            }
            _gSwitching = false;
        })
        .catch(function (e) {
            if (window.$csHideLoading && _lid) {
                window.$csHideLoading(_lid);
            }
            _gConsecFail++;
            _gLastSuccess = Date.now();

            var _en = (e && e.name) || "Error";
            var _em = (e && e.message) || "";
            try { console.warn("[CursorSeamless] auto-switch fetch error:", _en, _em); } catch (_) {}

            // 非超时错误 → 需要重新探测端口
            if (_en !== "TimeoutError" && _en !== "AbortError") {
                _csNeedResolve = true;
            }

            // 显示错误通知
            if (window.$csError) {
                if (_en === "TimeoutError") {
                    window.$csError("自动换号超时，服务器响应较慢，请稍后重试", { duration: 8000 });
                } else if (_en !== "AbortError") {
                    window.$csError("自动换号失败，请确保助手在后台运行 (" + _en + ")", { duration: 10000 });
                }
            }
            _gSwitching = false;
        });
    }

    /** 全局触发换号接口 */
    window.__csTriggerAutoSwitch = function (r, e) {
        _doSwitch(r, e || {});
    };

    // ═══════════════════════════════════════
    // 5. HTTP 响应体限速检测
    // ═══════════════════════════════════════

    /**
     * 检测文本是否包含限速/额度用尽关键词
     * @param {string} s - 待检测文本
     * @returns {boolean}
     */
    function _csLimitSnippet(s) {
        if (typeof s !== "string" || s.length < 8) return false;
        return /RESOURCE_EXHAUSTED|free_user_rate_limit|RATE_LIMIT_EXCEEDED|USAGE_LIMIT_EXCEEDED|ERROR_FREE_USER|ERROR_[A-Z_]*RATE_LIMIT|hit.{0,15}usage.{0,8}limit|usage.?limit.?exceeded|too many requests/i.test(s);
    }

    var _csLastBodyLimit = 0;

    /**
     * 检测 HTTP 响应体是否表示限速，如果是则触发换号
     */
    function _csMaybeBodyLimit(url, status, txt) {
        if (!_csLimitSnippet(txt)) return;
        var now = Date.now();
        if (now - _csLastBodyLimit < 15000) return;  // 15s 去重
        _csLastBodyLimit = now;
        _doSwitch("cursor-http-body-limit", {
            url: url,
            status: status,
            snippet: String(txt).substring(0, 160),
        });
    }

    // ═══════════════════════════════════════
    // 6. 未登录检测
    // ═══════════════════════════════════════

    var _lastNoLoginCheck = 0;

    /**
     * 检测是否处于未登录状态，如果是则清空上次 token 记录
     */
    function _checkNoLogin() {
        if (!_autoSwitchEnabled) return;
        if (!window.store || _gSwitching) return;

        var t = window.store.get('cursorAuth/accessToken', -1);
        if (t && t !== '' && t !== 'undefined') return;

        var now = Date.now();
        if (now - _lastNoLoginCheck < 5000) return;
        _lastNoLoginCheck = now;
        _lastAppliedToken = "";
    }

    // ═══════════════════════════════════════
    // 7. 主轮询定时器（1 秒间隔）
    // ═══════════════════════════════════════

    setInterval(async () => {
        try {
            if (!window.store) return;

            // 端口探测
            if (_csNeedResolve) {
                try { await _csResolveBase(); } catch (_re) {}
                if (_csNeedResolve) return;
            }

            // 未登录检测
            _checkNoLogin();

            // 获取 token 和配置
            var resp = await _origFetch(_csUrl('/api/get-token'), {
                signal: AbortSignal.timeout(3000),
            });
            if (!resp.ok) return;

            var data = await resp.json();
            if (!data.config) return;

            // 更新自动换号开关
            _autoSwitchEnabled = !!data.config.auto_switch;
            if (!data.config.enabled) return;

            // ─── 同步 machineIds 到 store ───
            if (data.machineIds && data.machineIds.machineId) {
                try {
                    var _curMid = window.store.get('telemetry.machineId', -1);
                    if (data.machineIdsRev !== _lastMachineIdsRev || _curMid !== data.machineIds.machineId) {
                        _lastMachineIdsRev = data.machineIdsRev;
                        if (data.machineIds.devDeviceId)
                            window.store.set('telemetry.devDeviceId', data.machineIds.devDeviceId, -1);
                        window.store.set('telemetry.machineId', data.machineIds.machineId, -1);
                        if (data.machineIds.macMachineId)
                            window.store.set('telemetry.macMachineId', data.machineIds.macMachineId, -1);
                        if (data.machineIds.sqmId)
                            window.store.set('telemetry.sqmId', data.machineIds.sqmId, -1);
                        console.log("[CursorSeamless] machineIds aligned to store, rev="
                            + data.machineIdsRev + " mid=" + data.machineIds.machineId);
                    }
                } catch (_mie) {}
            }

            // 更新 ID 映射表
            if (Array.isArray(data.mappings)) {
                _csMap = data.mappings;
            }

            // ─── 应用新 token ───
            if (!data.accessToken || data.accessToken === _lastAppliedToken) return;
            _lastAppliedToken = data.accessToken;
            _gPostSwitchUntil = Date.now() + 90000;

            // 写入 store
            window.store.set('cursorAuth/accessToken', data.accessToken, -1);
            if (data.refreshToken) {
                window.store.set('cursorAuth/refreshToken', data.refreshToken, -1);
            }
            if (data.email) {
                window.store.set('cursorAuth/cachedEmail', data.email, -1);
            }

            // 新账号 → 写入 machineIds + 确认
            if (data.is_new && data.machineIds) {
                window.store.set('telemetry.devDeviceId', data.machineIds.devDeviceId, -1);
                window.store.set('telemetry.machineId', data.machineIds.machineId, -1);
                window.store.set('telemetry.macMachineId', data.machineIds.macMachineId, -1);
                window.store.set('telemetry.sqmId', data.machineIds.sqmId, -1);
                _origFetch(_csUrl("/api/ack-new"), { method: "POST" }).catch(function () {});
            }

            // 显示切换通知
            if (data.email && data.email !== _lastNotifiedEmail) {
                _lastNotifiedEmail = data.email;
                if (window.$csSuccess) {
                    window.$csSuccess('账号已切换: ' + data.email);
                }
            }

            console.log('[CursorSeamless] Token applied:', data.email);
        } catch (e) {
            if (e && e.name === "TypeError") _csNeedResolve = true;
            if (e && e.name !== "AbortError" && e.name !== "TypeError") {
                console.warn('[CursorSeamless] Poll error:', e);
            }
        }
    }, 1000);

    // ═══════════════════════════════════════
    // 8. 用量轮询定时器（20 秒间隔）
    // ═══════════════════════════════════════

    setInterval(async () => {
        try {
            if (!_autoSwitchEnabled) return;
            if (_gSwitching || _gResetting) return;
            if (Date.now() < _gPostSwitchUntil) return;
            if (_csNeedResolve) return;

            var r = await _origFetch(_csUrl("/api/check-usage"), {
                method: "POST",
                headers: { "Content-Type": "application/json" },
                body: "{}",
                signal: AbortSignal.timeout(15000),
            });
            if (!r.ok) return;

            var d = await r.json();
            if (d && (d.should_switch || d.quota_full || d.usage_full)) {
                var _p = (typeof d.percent === "number") ? d.percent.toFixed(0) + "%" : (d.status || "");
                if (typeof d.wall_percent === "number") {
                    _p += " wall=" + d.wall_percent.toFixed(0) + "%";
                }
                try { console.log("[CursorSeamless] usage poll -> switch (" + _p + ")"); } catch (_) {}
                _doSwitch("usage-poll " + _p, { status: d.status, snippet: "percent=" + _p });
            }
        } catch (e) {
            if (e && e.name === "TypeError") _csNeedResolve = true;
        }
    }, _USAGE_POLL_MS);

    // ═══════════════════════════════════════
    // 9. 限速标记轮询定时器（2 秒间隔）
    // ═══════════════════════════════════════

    setInterval(async () => {
        try {
            if (!_autoSwitchEnabled) return;
            if (_gSwitching || _gResetting) return;
            if (Date.now() < _gPostSwitchUntil) return;
            if (_csNeedResolve) return;

            var r = await _origFetch(_csUrl("/api/ratelimit-check"), {
                method: "POST",
                headers: { "Content-Type": "application/json" },
                body: "{}",
                signal: AbortSignal.timeout(4000),
            });
            if (!r.ok) return;

            var d = await r.json();
            if (d && d.should_switch) {
                try { console.log("[CursorSeamless] ratelimit flag -> switch"); } catch (_) {}
                _doSwitch("usage-poll rate_limited", {
                    status: "rate_limited",
                    snippet: "ratelimit-flag",
                });
            }
        } catch (e) {
            if (e && e.name === "TypeError") _csNeedResolve = true;
        }
    }, _RL_POLL_MS);

    // ═══════════════════════════════════════
    // 10. fetch 拦截器
    // ═══════════════════════════════════════

    /**
     * 判断 URL 是否为 Cursor 域名
     */
    function _csIsCursor(u) {
        return !!u && (
            u.indexOf("cursor.sh") >= 0 ||
            u.indexOf("cursor.com") >= 0 ||
            u.indexOf("cursor.so") >= 0
        );
    }

    /**
     * 字符串替换：将旧 ID 替换为新 ID
     */
    function _csSR(s) {
        if (typeof s !== "string" || !_csMap.length) return s;
        var out = s;
        for (var _i = 0; _i < _csMap.length; _i++) {
            var m = _csMap[_i];
            if (m && typeof m.old === "string" && typeof m.new === "string" && out.indexOf(m.old) !== -1) {
                out = out.split(m.old).join(m.new);
            }
        }
        return out;
    }

    /**
     * 重写请求头中的旧 ID
     */
    function _csRewriteHeaders(h) {
        try {
            if (!h) return h;
            // Headers 对象
            if (typeof h.forEach === "function" && typeof h.set === "function") {
                var ks = [];
                h.forEach(function (v, k) { ks.push([k, v]); });
                for (var _j = 0; _j < ks.length; _j++) {
                    var nv = _csSR(ks[_j][1]);
                    if (nv !== ks[_j][1]) h.set(ks[_j][0], nv);
                }
                return h;
            }
            // 数组格式 [[key, value], ...]
            if (Array.isArray(h)) {
                for (var _a = 0; _a < h.length; _a++) {
                    if (h[_a] && typeof h[_a][1] === "string") h[_a][1] = _csSR(h[_a][1]);
                }
                return h;
            }
            // 普通对象
            if (typeof h === "object") {
                for (var _k in h) {
                    if (typeof h[_k] === "string") h[_k] = _csSR(h[_k]);
                }
                return h;
            }
        } catch (_) {}
        return h;
    }

    // ─── 覆盖 window.fetch ───
    window.fetch = async function (input, init) {
        try {
            if (_csMap.length) {
                var _u0 = typeof input === "string"
                    ? input
                    : (input && typeof input.url === "string" ? input.url : (input && input.toString ? input.toString() : ""));

                if (_csIsCursor(_u0)) {
                    // 重写请求头
                    if (init && init.headers) {
                        init.headers = _csRewriteHeaders(init.headers);
                    } else if (input && typeof input === "object" && input.headers && typeof input.headers.forEach === "function") {
                        var _ch = false;
                        var _nh = new Headers();
                        input.headers.forEach(function (v, k) {
                            var nv = _csSR(v);
                            if (nv !== v) _ch = true;
                            _nh.set(k, nv);
                        });
                        if (_ch) {
                            try { input = new Request(input, { headers: _nh }); } catch (_) {}
                        }
                    }
                    // 重写请求体
                    if (init && typeof init.body === "string") {
                        init.body = _csSR(init.body);
                    }
                }
            }
        } catch (_ce) {}

        // 发送原始请求
        var resp = await _origFetch.call(this, input, init);

        // ─── 响应后处理 ───
        try {
            var url = typeof input === 'string'
                ? input
                : (input && typeof input.url === 'string' ? input.url : (input && input.toString ? input.toString() : ''));

            var _isCursor = url.indexOf('cursor.sh') >= 0
                || url.indexOf('cursor.com') >= 0
                || url.indexOf('cursor.so') >= 0;

            if (_isCursor && resp.status === 429) {
                // HTTP 429 → 触发换号
                try {
                    console.log('[CursorSeamless] HTTP 429 ' + url);
                    _doSwitch("cursor-http-429", { url: url, status: 429 });
                } catch (_) {}
            } else if (_isCursor && resp.status === 403) {
                // HTTP 403 → 对特定路径触发换号
                try {
                    var _su = url || "";
                    if (/aiserver|api2\.cursor|chat|completion|agent/i.test(_su)) {
                        console.log('[CursorSeamless] HTTP 403 ' + _su);
                        _doSwitch("cursor-http-403", { url: _su, status: 403 });
                    }
                } catch (_) {}
            } else if (_isCursor && resp.status === 401) {
                // HTTP 401 → 仅审计
                try { console.log('[CursorSeamless] HTTP 401 ' + url + ' (audit)'); } catch (_) {}
            }

            // 对所有 4xx+ 响应检查 body 中的限速关键词
            if (_isCursor && resp.status >= 400) {
                try {
                    var _cl = resp.clone();
                    _cl.text().then(function (t) {
                        _csMaybeBodyLimit(url, resp.status, t);
                    }).catch(function () {});
                } catch (_) {}
            }
        } catch (_fe) {}

        return resp;
    };

    // ─── 启动完成日志 ───
    setTimeout(function () {
        console.log("[CursorSeamless] Ready (limit banner + HTTP limit detection)");
    }, 3000);

} catch (_csErr) {
    if (_csErr !== "__cs_dup") {
        console.error("[CursorSeamless] Init error:", _csErr);
    }
}
/*i2e*/
(function(){var _csOwnsPing=function(d){return !!(d&&d.service==="wuxian-assistant"&&d.owner==="cockpit-tools");};var _csGatePing=function(base){return async function(input,init){var r=await base.call(this,input,init);var u=typeof input==="string"?input:(input&&input.url)||"";if(typeof u==="string"&&u.indexOf("/api/ping")>=0){try{var d=await r.clone().json();if(!_csOwnsPing(d)){return new Response("",{status:404});}}catch(_){return new Response("",{status:404});}}return r;};};if(typeof _origFetch==="function"){_origFetch=_csGatePing(_origFetch);}if(typeof window!=="undefined"&&typeof window.fetch==="function"){window.fetch=_csGatePing(window.fetch);}})();
/*i2e*/
