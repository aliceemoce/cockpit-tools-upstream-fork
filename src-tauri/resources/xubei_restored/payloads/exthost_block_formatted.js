/**
 * ExtHost 注入块 — 扩展宿主进程指纹 Hook
 * ===========================================
 *
 * 注入位置：extensionHostProcess.js 文件头部
 * 标记：/*wxEhS*//*wxv=VERSION*/ ... /*wxEhE*/
 *
 * 功能：
 *   1. Hook Node.js 的 http/https/http2 模块请求
 *      - 重写请求头中的 Authorization（注入 wx_token.txt 中的 token）
 *      - 重写请求头/体中的旧机器标识符（按 wx_eh_map.json 映射替换）
 *   2. Hook globalThis.fetch
 *      - 对 Cursor 域名的请求注入 token 和 ID 替换
 *   3. 监听 HTTP 响应状态码
 *      - 429 → 写入 wx_ratelimit.flag（触发 JS 侧换号）
 *      - 检测 gRPC status=8（RESOURCE_EXHAUSTED）
 *   4. 日志记录到 wx_exthost.log（512KB 自动截断）
 *
 * 读取的文件：
 *   - wx_token.txt: 当前访问令牌
 *   - wx_eh_map.json: ID 映射表 [{old, new}]
 *   - wx_exthost.log: 日志文件
 *   - wx_ratelimit.flag: 限速标记文件
 *
 * 来源：从已注入的 Cursor 3.5.33 extensionHostProcess.js 提取
 */

/*wxEhS*//*wxv=3.0.5*/

// ─── 1. 模块加载 ───
const _wxM = await import('node:module');
const _wxR = _wxM.createRequire(import.meta.url);
const _wxF = _wxR('fs');
const _wxP = _wxR('path');
const _wxO = _wxR('os');

// ─── 2. 路径常量 ───

/**
 * 获取 Cursor 用户数据目录
 * @returns {string} 平台相关的 Cursor 数据目录路径
 */
function _wxUD() {
    if (process.platform === 'win32')
        return _wxP.join(process.env.APPDATA || '', 'Cursor');
    if (process.platform === 'darwin')
        return _wxP.join(_wxO.homedir(), 'Library', 'Application Support', 'Cursor');
    return _wxP.join(_wxO.homedir(), '.config', 'Cursor');
}

/** ID 映射表文件 */
const _wxMF = _wxP.join(_wxUD(), 'wx_eh_map.json');
/** Token 文件 */
const _wxTF = _wxP.join(_wxUD(), 'wx_token.txt');
/** 日志文件 */
const _wxLF = _wxP.join(_wxUD(), 'wx_exthost.log');
/** 限速标记文件 */
const _wxRLF = _wxP.join(_wxUD(), 'wx_ratelimit.flag');

// ─── 3. 日志工具 ───

/**
 * 追加日志到 wx_exthost.log
 * 日志文件超过 512KB 时自动清空
 * @param {string} msg - 日志消息
 */
function _wxLG(msg) {
    try {
        try {
            const st = _wxF.statSync(_wxLF);
            if (st.size > 524288) _wxF.writeFileSync(_wxLF, '');  // 512KB 截断
        } catch (_) {}
        _wxF.appendFileSync(_wxLF, '[' + new Date().toISOString() + '] ' + msg + '\n');
    } catch (e) {}
}

// ─── 4. 限速标记 ───

let _wxRLlt = 0;

/**
 * 写入限速标记文件（2 秒去重）
 * @param {string} u - 触发来源描述
 */
function _wxRL(u) {
    try {
        const n = Date.now();
        if (n - _wxRLlt < 2000) return;
        _wxRLlt = n;
        _wxF.writeFileSync(_wxRLF, String(n));
        _wxLG('rate-limited -> flag written' + (u ? (' ' + u) : ''));
    } catch (e) {}
}

/**
 * 扫描响应文本中的限速关键词
 * @param {string} acc - 响应文本片段
 * @param {string} tag - 日志标签
 * @param {*} sc - HTTP 状态码
 * @param {Object} st - 状态对象 {fin, dg}
 */
function _wxScanTxt(acc, tag, sc, st) {
    try {
        if (/RESOURCE_EXHAUSTED|free_user_rate_limit|RATE_LIMIT_EXCEEDED|USAGE_LIMIT_EXCEEDED|ERROR_FREE_USER|ERROR_[A-Z_]*RATE_LIMIT/.test(acc)) {
            st.fin = true;
            _wxRL(tag);
            return;
        }
        if (!st.dg && /limit|exhaust|quota|payment_required|upgrade|insufficient|too many|rate.?limit/i.test(acc)) {
            st.dg = true;
            _wxLG('DIAG ' + tag + ' sc=' + (sc || '') + ': ' + acc.slice(-360));
        }
    } catch (_) {}
}

/**
 * 嗅探 fetch 响应
 */
function _wxSniffFetch(resp, u) {
    try {
        if (!resp) return;
        var sc = resp.status || 0;
        var hh = '';
        try {
            if (resp.headers && resp.headers.forEach) {
                resp.headers.forEach(function (v, k) {
                    if (/limit|reset|retry|quota|usage|rate|error|cursor/i.test(k))
                        hh += k + '=' + v + ';';
                });
            }
        } catch (_) {}
        if (sc !== 200 || hh)
            _wxLG('fetch resp sc=' + sc + ' u=' + String(u || '').slice(0, 70) + ' h=' + hh.slice(0, 220));
        if (sc === 429) _wxRL('fetch sc=429');
    } catch (_) {}
}

// ─── 5. Token 读取（带 500ms 缓存） ───

let _wxTk = null;
let _wxTlt = 0;

/**
 * 获取当前 token（从 wx_token.txt 读取，500ms 缓存）
 * @returns {string|null}
 */
function _wxGT() {
    const n = Date.now();
    if (n - _wxTlt > 500) {
        _wxTlt = n;
        try {
            _wxTk = (_wxF.readFileSync(_wxTF, 'utf8') || '').trim() || null;
        } catch (e) {
            _wxTk = null;
        }
    }
    return _wxTk;
}

/**
 * 向请求头注入 Authorization: Bearer <token>
 * @param {Object} h - 请求头对象
 */
function _wxAH(h) {
    try {
        const t = _wxGT();
        if (!t || !h) return;
        if (typeof h.set === 'function') {
            h.set('authorization', 'Bearer ' + t);
        } else if (typeof h === 'object') {
            h['authorization'] = 'Bearer ' + t;
        }
    } catch (e) {}
}

// ─── 6. ID 映射（带 500ms 缓存） ───

let _wxMap = null;
let _wxMlt = 0;

/**
 * 获取 ID 映射表（从 wx_eh_map.json 读取，500ms 缓存）
 * @returns {Array<{old: string, new: string}>}
 */
function _wxGM() {
    const n = Date.now();
    if (n - _wxMlt > 500) {
        _wxMlt = n;
        try {
            const r = JSON.parse(_wxF.readFileSync(_wxMF, 'utf8'));
            _wxMap = Array.isArray(r && r.mappings)
                ? r.mappings.filter(m =>
                    m && typeof m.old === 'string' && typeof m.new === 'string' && m.old.length >= 8
                )
                : [];
        } catch (e) {
            _wxMap = [];
        }
    }
    return _wxMap || [];
}

/**
 * 字符串 ID 替换
 * @param {string} s - 原始字符串
 * @returns {string} 替换后的字符串
 */
function _wxSR(s) {
    if (typeof s !== 'string') return s;
    const map = _wxGM();
    if (!map.length) return s;
    let out = s;
    for (const m of map) {
        if (out.indexOf(m.old) !== -1)
            out = out.split(m.old).join(m.new);
    }
    return out;
}

/**
 * 替换请求头对象中的旧 ID
 * @param {Object} h - 请求头
 */
function _wxPH(h) {
    if (!h || typeof h !== 'object') return;
    try {
        for (const k of Object.keys(h)) {
            const v = h[k];
            if (typeof v === 'string') {
                const nv = _wxSR(v);
                if (nv !== v) {
                    h[k] = nv;
                    if (k.toLowerCase() === 'x-cursor-checksum') {
                        _wxLG('header x-cursor-checksum rewritten');
                    }
                }
            } else if (Array.isArray(v)) {
                h[k] = v.map(x => typeof x === 'string' ? _wxSR(x) : x);
            }
        }
    } catch (e) {}
}

/**
 * Buffer 级别的 ID 替换（用于请求体）
 * @param {Buffer} buf - 原始 Buffer
 * @returns {Buffer} 替换后的 Buffer
 */
function _wxBR(buf) {
    const map = _wxGM();
    if (!buf || buf.length < 8) return buf;
    let out = buf, working = null, rep = 0;

    if (map.length) {
        for (const m of map) {
            if (m.old.length !== m.new.length) continue;  // 仅等长替换
            const oldB = Buffer.from(m.old, 'utf8');
            const newB = Buffer.from(m.new, 'utf8');
            let idx = 0;
            while (true) {
                const found = out.indexOf(oldB, idx);
                if (found === -1) break;
                if (working === null) working = Buffer.from(out);
                newB.copy(working, found);
                idx = found + oldB.length;
                rep++;
            }
        }
        if (working !== null) out = working;
    }

    try {
        if (rep > 0) {
            _wxLG('replaced ' + rep + ' id(s) in body len=' + buf.length);
        } else if (buf.length >= 16 && buf.length < 8192) {
            // 诊断：检测未映射的 ID
            const a = buf.toString('latin1');
            const uu = /[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}/g;
            const sh = /[0-9a-fA-F]{64}|[0-9a-fA-F]{128}/g;
            const c = new Set();
            let mm;
            while ((mm = uu.exec(a)) !== null) { c.add(mm[0]); if (c.size >= 10) break; }
            while ((mm = sh.exec(a)) !== null) { c.add(mm[0]); if (c.size >= 10) break; }
            if (c.size > 0)
                _wxLG('DIAG unmapped id(s) in body len=' + buf.length + ': ' + [...c].slice(0, 8).join('|'));
        }
    } catch (e) {}

    return out;
}

/**
 * 通用请求体处理（支持 string / Buffer / Uint8Array）
 */
function _wxPB(b) {
    if (b == null) return b;
    try {
        if (typeof b === 'string') {
            const t = b.trim();
            if (t.startsWith('{') || t.startsWith('[')) {
                try { return _wxSR(JSON.stringify(JSON.parse(b))); } catch (e) {}
            }
            return _wxSR(b);
        }
        if (Buffer.isBuffer(b)) return _wxBR(b);
        if (b instanceof Uint8Array) return _wxBR(Buffer.from(b.buffer, b.byteOffset, b.byteLength));
        if (b && b.buffer instanceof ArrayBuffer && typeof b.byteLength === 'number')
            return _wxBR(Buffer.from(b.buffer, b.byteOffset || 0, b.byteLength));
    } catch (e) {}
    return b;
}

// ─── 7. URL 判断 ───

/**
 * 判断 URL 是否为 Cursor 域名
 */
function _wxCU(u) {
    return u && (
        u.includes('cursor.sh') ||
        u.includes('cursor.com') ||
        u.includes('cursorapi.com') ||
        u.includes('api2.cursor.sh')
    );
}

// ─── 8. 请求/响应 Hook ───

/**
 * Hook 请求对象的 write/end 方法和响应监听
 */
function _wxWH(rq) {
    try {
        // Hook write
        const _ow = rq.write ? rq.write.bind(rq) : null;
        if (_ow) {
            rq.write = function (c, ...rr) {
                return _ow(_wxPB(c), ...rr);
            };
        }
        // Hook end
        const _oe = rq.end ? rq.end.bind(rq) : null;
        if (_oe) {
            rq.end = function (c, ...rr) {
                if (c == null) return _oe(...rr);
                return _oe(_wxPB(c), ...rr);
            };
        }
        // 监听响应
        try {
            rq.on('response', function (a) {
                try {
                    var sc = Number((a && a.statusCode) || (a && a[':status']) || 0);
                    if (sc && sc !== 200) _wxLG('h2/https resp ' + sc);
                    if (sc === 429) _wxRL('sc=429');
                    try {
                        var _gs = a && a['grpc-status'];
                        if (_gs !== undefined) {
                            _wxLG('resp hdr grpc-status=' + _gs);
                            if (String(_gs) === '8') _wxRL('hdrgrpc8');  // RESOURCE_EXHAUSTED
                        }
                    } catch (_) {}
                } catch (_) {}
            });
        } catch (_) {}
    } catch (e) {}
}

// ═══════════════════════════════════════
// 9. 模块 Hook
// ═══════════════════════════════════════

// ─── 9.1 HTTP/2 Hook ───
try {
    const _h2 = _wxR('http2');
    const _oC = _h2.connect;
    _h2.connect = function (a, ...r) {
        const s = _oC.call(_h2, a, ...r);
        const ah = typeof a === 'string' ? a : (a && a.hostname) || '';
        if (_wxCU(ah)) {
            const _oR = s.request.bind(s);
            s.request = function (h, ...ra) {
                _wxAH(h);
                _wxPH(h);
                const _rs = _oR(h, ...ra);
                _wxWH(_rs);
                return _rs;
            };
        }
        return s;
    };
} catch (e) {}

// ─── 9.2 HTTPS Hook ───
try {
    const _hs = _wxR('https');
    const _oR = _hs.request;
    _hs.request = function (o, ...ra) {
        const ish = o && typeof o === 'object' && o.hostname && _wxCU(o.hostname);
        if (ish) {
            if (!o.headers) o.headers = {};
            _wxAH(o.headers);
            _wxPH(o.headers);
        }
        const _rq = _oR.call(_hs, o, ...ra);
        if (ish) _wxWH(_rq);
        return _rq;
    };
} catch (e) {}

// ─── 9.3 HTTP Hook ───
try {
    const _ht = _wxR('http');
    const _oR2 = _ht.request;
    _ht.request = function (o, ...ra) {
        const ish = o && typeof o === 'object' && o.hostname && _wxCU(o.hostname);
        if (ish) {
            if (!o.headers) o.headers = {};
            _wxAH(o.headers);
            _wxPH(o.headers);
        }
        const _rq = _oR2.call(_ht, o, ...ra);
        if (ish) _wxWH(_rq);
        return _rq;
    };
} catch (e) {}

// ─── 9.4 globalThis.fetch Hook ───
try {
    if (typeof globalThis.fetch === 'function' && !globalThis._wxOF) {
        globalThis._wxOF = globalThis.fetch;

        globalThis.fetch = function (i, init) {
            let u = typeof i === 'string'
                ? i
                : (i instanceof URL ? i.href : i?.url || '');

            if (_wxCU(u)) {
                init = init || {};
                init.headers = init.headers || {};
                _wxAH(init.headers);

                // 重写请求头中的旧 ID
                if (init.headers) {
                    try {
                        if (typeof init.headers.forEach === 'function') {
                            const ks = [];
                            init.headers.forEach((v, k) => ks.push([k, v]));
                            for (const [k, v] of ks) {
                                if (typeof v === 'string') {
                                    const nv = _wxSR(v);
                                    if (nv !== v) init.headers.set(k, nv);
                                }
                            }
                        } else if (typeof init.headers === 'object') {
                            _wxPH(init.headers);
                        }
                    } catch (e) {}
                }

                // 重写请求体
                if (init.body != null) {
                    try { init.body = _wxPB(init.body); } catch (e) {}
                }
            }

            var _fp = globalThis._wxOF(i, init);

            if (_wxCU(u)) {
                try {
                    return _fp.then(function (_rp) {
                        try { _wxSniffFetch(_rp, u); } catch (_) {}
                        return _rp;
                    }, function (_er) { throw _er; });
                } catch (_) {}
            }

            return _fp;
        };
    }
} catch (e) {}

/*wxEhE*/
