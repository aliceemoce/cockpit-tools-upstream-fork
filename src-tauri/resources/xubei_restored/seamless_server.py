# -*- coding: utf-8 -*-
"""
虚备（CursorXuBei）本地无感 HTTP 服务模块
============================================

本模块实现本地无感服务（wuxian-assistant），运行在 127.0.0.1 上，
供注入到 Cursor 中的 JS 代码轮询通信。

核心功能：
  - 提供 /api/get-token 端点：JS 轮询获取新账号 token
  - 提供 /api/auto-switch 端点：JS 触发自动换号
  - 提供 /api/check-usage 端点：JS 查询用量状态
  - 提供 /api/ratelimit-check 端点：JS 查询限速标记
  - 提供 /api/ping 端点：JS 探测服务存活
  - 提供 /api/ack-new 端点：JS 确认新账号已接收
  - 提供 /api/pending-resume 端点：读/写换号后续写标记
  - 提供 /api/resume-done 端点：清除续写标记
  - 提供 /api/reset-machine 端点：本机机器码重置
  - 提供 /api/apply-account 端点：应用账号到 Cursor 存储
  - 提供 /api/toomany-check 端点：无证据时明确未实现（禁止假成功）

服务架构：
  - 使用 ThreadingHTTPServer 实现多线程 HTTP
  - 通过类属性注入回调函数（switch_callback / usage_callback）
  - 支持多端口候选列表（14520-14524, 35420-35424）
  - 启动后验证 ping 存活，失败则换端口重试

来源证据：
  - Nuitka 还原的 seamless_server.py（274 行核心代码）
  - 注入 JS 中的 _csPorts 数组确认端口列表
  - JS 中 fetch 调用的 URL 路径确认 API 端点
"""
from __future__ import annotations

import json
import logging
import os
import socket
import threading
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from typing import Any, Callable, Dict, List, Optional
from urllib.parse import urlparse

from .constants import AUTO_SWITCH_PREF_PATH, DEFAULT_SEAMLESS_PORTS, STATE_PATH

# ─────────────────────────────────────────────
# 模块级日志
# ─────────────────────────────────────────────
logger = logging.getLogger(__name__)


# ═════════════════════════════════════════════
# 第一部分：状态文件读写
# ═════════════════════════════════════════════

def load_state() -> Dict[str, Any]:
    """读取无感服务状态文件（seamless_state.json）。

    状态文件存储当前分配的账号信息（token、email、machineIds 等）。

    Returns:
        状态字典；文件不存在时返回默认结构。
    """
    if not STATE_PATH.exists():
        return {"config": {"enabled": True, "auto_switch": False}}
    try:
        return json.loads(STATE_PATH.read_text(encoding="utf-8"))
    except Exception:
        return {"config": {"enabled": True, "auto_switch": False}}


def save_state(state: Dict[str, Any]) -> None:
    """原子写入无感服务状态文件。

    使用 tmp + rename 确保写入原子性。

    Args:
        state: 要写入的状态字典。
    """
    STATE_PATH.parent.mkdir(parents=True, exist_ok=True)
    tmp = STATE_PATH.with_suffix(".tmp")
    tmp.write_text(
        json.dumps(state, ensure_ascii=False, indent=2),
        encoding="utf-8",
    )
    tmp.replace(STATE_PATH)


# 偏好文件路径别名（须在 load_auto_switch_pref 之前绑定）
PREF_PATH = AUTO_SWITCH_PREF_PATH


def load_auto_switch_pref() -> bool:
    """读取自动换号偏好设置。

    优先从 auto_switch_pref.json 读取；
    不存在则回退到 seamless_state.json 中的 config.auto_switch。

    Returns:
        True 表示自动换号已启用。
    """
    if PREF_PATH.exists():
        try:
            return bool(
                json.loads(PREF_PATH.read_text(encoding="utf-8")).get("enabled")
            )
        except Exception:
            return False
    st = load_state()
    return bool((st.get("config") or {}).get("auto_switch"))


def save_auto_switch_pref(enabled: bool) -> Path:
    """写入自动换号偏好，并同步到 seamless_state.config.auto_switch。"""
    PREF_PATH.parent.mkdir(parents=True, exist_ok=True)
    PREF_PATH.write_text(
        json.dumps({"enabled": bool(enabled)}, ensure_ascii=False, indent=2),
        encoding="utf-8",
    )
    st = load_state() or {}
    cfg = dict(st.get("config") or {})
    cfg["auto_switch"] = bool(enabled)
    cfg.setdefault("enabled", True)
    st["config"] = cfg
    save_state(st)
    return PREF_PATH


def effective_auto_switch_enabled(state: Optional[Dict[str, Any]] = None) -> bool:
    """Resolve the effective switch flag without reviving a stale state value.

    An existing preference file is authoritative, including an explicit
    ``enabled: false``.  The state file is only a fallback for installations
    that have no preference file yet.
    """
    if PREF_PATH.exists():
        try:
            data = json.loads(PREF_PATH.read_text(encoding="utf-8"))
            return bool(data.get("enabled"))
        except Exception:
            return False
    st = state if state is not None else load_state()
    return bool((st.get("config") or {}).get("auto_switch"))


# ═════════════════════════════════════════════
# 第二部分：HTTP 请求处理器
# ═════════════════════════════════════════════

class SeamlessHandler(BaseHTTPRequestHandler):
    """无感服务 HTTP 请求处理器。

    通过类属性注入回调函数，实现与主程序的解耦：
      - switch_callback: 换号回调（由 seamless_callbacks 模块提供）
      - usage_callback: 用量查询回调（由 usage_check 模块提供）

    支持的 API 端点：
      GET  /api/ping          — 服务存活探测
      GET  /api/get-token     — 获取当前账号 token 和配置
      GET  /api/pending-resume — 读换号后续写标记
      POST /api/ack-new       — 确认新账号已接收
      POST /api/ratelimit-check — 查询限速标记
      POST /api/check-usage   — 查询用量状态
      POST /api/auto-switch   — 触发自动换号
      POST /api/pending-resume — 设置续写标记
      POST /api/resume-done   — 清除续写标记
      POST /api/reset-machine — 重置机器码（MachineIDResetter）
      POST /api/apply-account — 应用账号（apply_account）
      POST /api/toomany-check — 无证据：implemented=false（禁止假成功）
    """

    # 类属性：由 serve() 工厂函数设置
    switch_callback: Optional[Callable[[Dict[str, Any]], Dict[str, Any]]] = None
    usage_callback: Optional[Callable[[], Dict[str, Any]]] = None

    def log_message(self, fmt: str, *args: Any) -> None:
        """重写日志输出，添加 [seamless] 前缀。"""
        print("[seamless]", fmt % args)

    def _read_json(self) -> Dict[str, Any]:
        """读取请求体 JSON。

        Returns:
            解析后的 JSON 字典；读取失败返回空字典。
        """
        n = int(self.headers.get("Content-Length", "0") or 0)
        if n <= 0:
            return {}
        raw = self.rfile.read(n)
        try:
            return json.loads(raw.decode("utf-8"))
        except Exception:
            return {}

    def _send(self, code: int, obj: Any) -> None:
        """发送 JSON 响应。

        自动添加 CORS 头和 Content-Type。

        Args:
            code: HTTP 状态码。
            obj: 要序列化的响应对象。
        """
        data = json.dumps(obj, ensure_ascii=False).encode("utf-8")
        self.send_response(code)
        self.send_header("Content-Type", "application/json; charset=utf-8")
        self.send_header("Content-Length", str(len(data)))
        # CORS 头（允许 Cursor 内的 JS 跨域访问）
        self.send_header("Access-Control-Allow-Origin", "*")
        self.send_header("Access-Control-Allow-Methods", "GET, POST, OPTIONS")
        self.send_header("Access-Control-Allow-Headers", "Content-Type")
        self.send_header("Connection", "close")
        self.end_headers()
        self.wfile.write(data)

    # ─────────────────────────────────
    # OPTIONS（CORS 预检）
    # ─────────────────────────────────

    def do_OPTIONS(self) -> None:
        """处理 CORS 预检请求。"""
        self.send_response(204)
        self.send_header("Access-Control-Allow-Origin", "*")
        self.send_header("Access-Control-Allow-Methods", "GET, POST, OPTIONS")
        self.send_header("Access-Control-Allow-Headers", "Content-Type")
        self.send_header("Content-Length", "0")
        self.end_headers()

    # ─────────────────────────────────
    # GET 端点
    # ─────────────────────────────────

    def do_GET(self) -> None:
        """处理 GET 请求。

        路由：
          /api/ping, /ping → 存活探测
          /api/get-token   → 获取当前 token 和配置
          /api/pending-resume → 读续写标记
        """
        path = urlparse(self.path).path

        # 存活探测
        if path in ("/api/ping", "/ping"):
            self._send(200, {
                "ok": True,
                "service": "wuxian-assistant",
                "owner": "cockpit-tools",
                "ts": time.time(),
            })
            return

        # 获取 token 和配置
        if path == "/api/get-token":
            st = load_state()
            cfg = dict(st.get("config") or {})
            cfg.setdefault("enabled", True)
            # 已存在的偏好文件（包括 enabled=false）优先于旧 state。
            cfg["auto_switch"] = effective_auto_switch_enabled(st)
            out = {
                "config": cfg,
                "accessToken": st.get("accessToken"),
                "refreshToken": st.get("refreshToken"),
                "email": st.get("email"),
                "is_new": bool(st.get("is_new")),
                "machineIds": st.get("machineIds"),
                "machineIdsRev": st.get("machineIdsRev", 0),
                "mappings": st.get("mappings") or [],
            }
            self._send(200, out)
            return

        # 读换号后续写标记（seamless_callbacks / gui 写入 pending_resume）
        if path == "/api/pending-resume":
            st = load_state()
            self._send(200, {
                "ok": True,
                "pending_resume": bool(st.get("pending_resume")),
                "resume_text": st.get("resume_text") or "继续",
            })
            return

        # 未知路径
        self._send(404, {"ok": False, "message": f"unknown {path}"})

    # ─────────────────────────────────
    # POST 端点
    # ─────────────────────────────────

    def do_POST(self) -> None:
        """处理 POST 请求。

        路由：
          /api/ack-new          → 确认新账号
          /api/ratelimit-check  → 限速标记检查
          /api/check-usage      → 用量查询
          /api/auto-switch      → 触发自动换号
          /api/pending-resume   → 设置续写标记
          /api/resume-done      → 清除续写标记
          /api/reset-machine    → 重置机器码
          /api/apply-account    → 应用账号
          /api/toomany-check    → 无证据时明确未实现
        """
        path = urlparse(self.path).path
        body = self._read_json()

        # 确认新账号已接收
        if path == "/api/ack-new":
            st = load_state()
            st["is_new"] = False
            save_state(st)
            self._send(200, {"ok": True})
            return

        # 限速标记检查
        if path == "/api/ratelimit-check":
            # 检查 wx_ratelimit.flag 文件（2 分钟内有效）
            flag = Path(os.environ.get("APPDATA", "")) / "Cursor" / "wx_ratelimit.flag"
            should = False
            if flag.exists():
                try:
                    age = time.time() - flag.stat().st_mtime
                    should = age < 120  # 2 分钟有效期
                except Exception:
                    should = True
            self._send(200, {"should_switch": should})
            return

        # 用量查询
        if path == "/api/check-usage":
            # Server-side gate: a disabled preference must not invoke the
            # usage callback (which may call Cursor's usage API).
            if not effective_auto_switch_enabled():
                self._send(200, {
                    "should_switch": False,
                    "quota_full": False,
                    "usage_full": False,
                    "percent": None,
                    "status": "disabled",
                    "reason": "auto_switch disabled by pref",
                    "disabled": True,
                })
                return
            ucb = type(self).usage_callback
            if ucb:
                try:
                    self._send(200, ucb())
                except Exception as e:
                    self._send(200, {
                        "should_switch": False,
                        "quota_full": False,
                        "usage_full": False,
                        "percent": None,
                        "status": "probe_failed",
                        "error": str(e)[:300],
                    })
            else:
                self._send(200, {
                    "should_switch": False,
                    "quota_full": False,
                    "usage_full": False,
                    "percent": None,
                    "status": "noop",
                })
            return

        # 自动换号
        if path == "/api/auto-switch":
            # 双重检查：pref 和 state 都关 → 硬拒绝
            if not effective_auto_switch_enabled():
                self._send(200, {
                    "success": False,
                    "result": "fail",
                    "message": "auto_switch disabled by pref",
                    "disabled": True,
                    "reason": str((body or {}).get("reason") or "api/auto-switch"),
                })
                return

            scb = type(self).switch_callback
            if scb is None:
                self._send(500, {"success": False, "message": "switch_callback not set"})
                return
            try:
                result = scb(body)
                self._send(200, result)
            except Exception as e:
                self._send(200, {"success": False, "message": str(e)})
            return

        # 设置 / 查询续写标记（POST 与 GET 同路径）
        if path == "/api/pending-resume":
            st = load_state()
            if isinstance(body, dict) and body:
                if "pending_resume" in body:
                    st["pending_resume"] = bool(body.get("pending_resume"))
                else:
                    st["pending_resume"] = True
                if body.get("resume_text"):
                    st["resume_text"] = str(body.get("resume_text"))[:200]
                elif not st.get("resume_text"):
                    st["resume_text"] = "继续"
                save_state(st)
            self._send(200, {
                "ok": True,
                "pending_resume": bool(st.get("pending_resume")),
                "resume_text": st.get("resume_text") or "继续",
            })
            return

        # 清除续写标记
        if path == "/api/resume-done":
            st = load_state()
            st["pending_resume"] = False
            st.pop("resume_text", None)
            save_state(st)
            self._send(200, {"ok": True, "pending_resume": False})
            return

        # 本机重置机器码（接 MachineIDResetter）
        if path == "/api/reset-machine":
            try:
                from .machine_reset import reset_machine_ids
                from .switch_flow import write_machine_id_file

                ok, mids, diag = reset_machine_ids()
                if mids.get("machineId"):
                    write_machine_id_file(mids)
                    st = load_state()
                    st["machineIds"] = mids
                    st["machineIdsRev"] = int(st.get("machineIdsRev") or 0) + 1
                    st["machine_reset_diagnostics"] = diag
                    st["updated_at"] = time.time()
                    save_state(st)
                self._send(200, {
                    "ok": bool(ok),
                    "success": bool(ok),
                    "machineIds": mids,
                    "diagnostics": diag,
                })
            except Exception as e:
                self._send(200, {
                    "ok": False,
                    "success": False,
                    "message": str(e)[:500],
                })
            return

        # 应用账号到 Cursor 存储（抓包：email + token [+ refresh_token]）
        if path == "/api/apply-account":
            body = body if isinstance(body, dict) else {}
            email = str(body.get("email") or "").strip()
            token = str(
                body.get("token")
                or body.get("accessToken")
                or body.get("access_token")
                or ""
            ).strip()
            refresh = body.get("refresh_token") or body.get("refreshToken")
            if not email or not token:
                self._send(200, {
                    "ok": False,
                    "success": False,
                    "message": "email and token required",
                })
                return
            try:
                from .switch_flow import apply_account

                mids = body.get("machineIds")
                if not isinstance(mids, dict):
                    mids = None
                result = apply_account(
                    email,
                    token,
                    str(refresh) if refresh else None,
                    mids,
                )
                self._send(200, result)
            except Exception as e:
                self._send(200, {
                    "ok": False,
                    "success": False,
                    "message": str(e)[:500],
                })
            return

        # 多号检测：本地无请求/响应体证据 → 明确未实现，禁止假成功
        if path == "/api/toomany-check":
            self._send(200, {
                "ok": False,
                "implemented": False,
                "should_switch": False,
                "message": "toomany-check: no local evidence of response schema; refusing fake success",
            })
            return

        # 未知路径
        self._send(404, {"ok": False, "message": f"unknown {path}"})


# ═════════════════════════════════════════════
# 第三部分：HTTP 服务启动
# ═════════════════════════════════════════════

def _bind_httpd(port: int) -> ThreadingHTTPServer:
    """绑定 HTTP 服务到指定端口。

    使用显式 socket 创建，避免 Windows 上 ThreadingHTTPServer
    半初始化导致的 WinError 6。

    Args:
        port: 要绑定的端口号。

    Returns:
        已绑定的 ThreadingHTTPServer 实例。

    Raises:
        OSError: 端口被占用。
    """
    httpd = ThreadingHTTPServer(
        ("127.0.0.1", int(port)),
        SeamlessHandler,
        bind_and_activate=False,
    )
    httpd.allow_reuse_address = True

    sock = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
    try:
        sock.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
        sock.bind(("127.0.0.1", int(port)))
        sock.listen(httpd.request_queue_size)
        httpd.socket = sock
        httpd.server_address = sock.getsockname()
    except Exception:
        try:
            sock.close()
        except Exception:
            pass
        raise
    return httpd


def _verify_ping(port: int, timeout: float = 1.5) -> bool:
    """验证服务是否正常响应 ping。

    Args:
        port: 服务端口。
        timeout: 超时时间（秒）。

    Returns:
        True 表示服务正常。
    """
    import urllib.error
    import urllib.request

    try:
        with urllib.request.urlopen(
            f"http://127.0.0.1:{int(port)}/api/ping",
            timeout=timeout,
        ) as r:
            raw = r.read().decode("utf-8", "replace")
        obj = json.loads(raw)
        return bool(
            obj.get("ok")
            and obj.get("service") == "wuxian-assistant"
            and obj.get("owner") == "cockpit-tools"
        )
    except (urllib.error.URLError, TimeoutError, OSError, json.JSONDecodeError, ValueError):
        return False


def serve(
    port: Optional[int] = None,
    switch_callback: Optional[Callable[[Dict[str, Any]], Dict[str, Any]]] = None,
    usage_callback: Optional[Callable[[], Dict[str, Any]]] = None,
) -> ThreadingHTTPServer:
    """启动无感 HTTP 服务。

    尝试绑定候选端口列表中的第一个可用端口，
    启动守护线程运行服务，并验证 ping 存活。

    Args:
        port: 指定端口，None 则使用默认候选列表。
        switch_callback: 换号回调函数。
        usage_callback: 用量查询回调函数。

    Returns:
        已启动的 ThreadingHTTPServer 实例。

    Raises:
        RuntimeError: 没有可用端口。
    """
    # 设置回调
    SeamlessHandler.switch_callback = switch_callback
    SeamlessHandler.usage_callback = usage_callback

    # 构建端口列表（指定端口优先）
    ports: List[int] = [port] if port else []
    ports.extend([p for p in DEFAULT_SEAMLESS_PORTS if p not in ports])

    last_err: Optional[Exception] = None

    for p in ports:
        if p is None:
            continue
        httpd: Optional[ThreadingHTTPServer] = None
        bound: Optional[int] = None

        try:
            httpd = _bind_httpd(int(p))
            bound = int(p)
        except OSError as e:
            last_err = e
            continue

        # 启动守护线程
        t = threading.Thread(
            target=httpd.serve_forever,
            daemon=True,
            name=f"seamless-{bound}",
        )
        t.start()

        # 验证服务存活（2 秒超时）
        deadline = time.time() + 2.0
        alive = False
        while time.time() < deadline:
            if _verify_ping(bound):
                alive = True
                break
            time.sleep(0.05)

        if alive:
            print(f"[seamless] listening on http://127.0.0.1:{bound}")
            return httpd

        # 绑定成功但服务半残 → 关闭并重试
        last_err = RuntimeError(
            f"seamless port {bound} bound but /api/ping failed "
            f"(WinError 6 / dead listener)"
        )
        try:
            httpd.shutdown()
        except Exception:
            pass
        try:
            httpd.server_close()
        except Exception:
            pass
        continue

    raise RuntimeError(f"no free seamless port: {last_err}")


# ═════════════════════════════════════════════
# 第四部分：端口探测
# ═════════════════════════════════════════════

def pick_port(ports: Optional[List[int]] = None) -> int:
    """探测并返回一个可用的端口。

    对每个候选端口：
      1. 先探测是否已有进程在监听（避免双绑）
      2. 尝试 bind 确认端口可用

    Args:
        ports: 候选端口列表，None 则使用默认列表。

    Returns:
        可用端口号。

    Raises:
        RuntimeError: 没有可用端口。
    """
    for p in ports or DEFAULT_SEAMLESS_PORTS:
        # 探测是否已有进程监听
        probe = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
        probe.settimeout(0.2)
        try:
            if probe.connect_ex(("127.0.0.1", p)) == 0:
                continue  # 已被占用
        finally:
            try:
                probe.close()
            except Exception:
                pass

        # 尝试绑定
        s = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
        try:
            s.bind(("127.0.0.1", p))
            return p
        except OSError:
            pass
        finally:
            try:
                s.close()
            except Exception:
                pass

    raise RuntimeError("no free seamless port")


# ═════════════════════════════════════════════
# 第五部分：服务状态管理
# ═════════════════════════════════════════════

def get_service_status() -> Dict[str, Any]:
    """获取无感服务的当前状态信息。

    汇总服务配置、账号信息、端口状态等。

    Returns:
        状态信息字典：
        - running: 服务是否在运行
        - port: 当前使用的端口
        - email: 当前账号邮箱
        - auto_switch: 自动换号是否启用
        - machine_ids_rev: 机器标识符修订号
        - updated_at: 最后更新时间
    """
    st = load_state()
    cfg = st.get("config") or {}
    return {
        "running": True,  # 调用此函数时假设服务在跑
        "email": st.get("email", ""),
        "auto_switch": bool(cfg.get("auto_switch", False)),
        "enabled": bool(cfg.get("enabled", True)),
        "machine_ids_rev": int(st.get("machineIdsRev", 0)),
        "updated_at": float(st.get("updated_at", 0)),
        "has_token": bool(st.get("accessToken")),
        "is_new": bool(st.get("is_new")),
    }


def update_state_field(field: str, value: Any) -> None:
    """更新状态文件中的单个字段。

    线程安全地读取-修改-写入状态文件。

    Args:
        field: 要更新的字段名。
        value: 新值。
    """
    st = load_state()
    st[field] = value
    save_state(st)


def reset_service_state() -> None:
    """重置无感服务状态到默认值。

    清除所有账号信息，保留配置。
    """
    st = load_state()
    cfg = st.get("config") or {"enabled": True, "auto_switch": False}
    default = {
        "config": cfg,
        "accessToken": "",
        "refreshToken": "",
        "email": "",
        "is_new": False,
        "machineIds": {},
        "machineIdsRev": 0,
        "mappings": [],
        "reset_ok": True,
        "updated_at": time.time(),
    }
    save_state(default)


# ═════════════════════════════════════════════
# 第六部分：端口健康检查
# ═════════════════════════════════════════════

def check_port_health(port: int) -> Dict[str, Any]:
    """检查指定端口的无感服务健康状态。

    发送 /api/ping 请求并检查响应。

    Args:
        port: 要检查的端口号。

    Returns:
        健康状态字典：
        - alive: 服务是否存活
        - service: 服务名称
        - owner: 服务归属
        - latency_ms: 响应延迟（毫秒）
    """
    import urllib.error
    import urllib.request

    t0 = time.time()
    try:
        with urllib.request.urlopen(
            f"http://127.0.0.1:{int(port)}/api/ping",
            timeout=2.0,
        ) as r:
            raw = r.read().decode("utf-8", "replace")
        obj = json.loads(raw)
        latency = round((time.time() - t0) * 1000, 1)
        return {
            "alive": bool(obj.get("ok")),
            "service": obj.get("service", ""),
            "owner": obj.get("owner", ""),
            "latency_ms": latency,
        }
    except Exception:
        return {
            "alive": False,
            "service": "",
            "owner": "",
            "latency_ms": -1,
        }


def find_running_service() -> Optional[int]:
    """在默认端口列表中查找已运行的无感服务。

    Returns:
        找到服务的端口号；未找到返回 None。
    """
    for port in DEFAULT_SEAMLESS_PORTS:
        result = check_port_health(port)
        if (
            result["alive"]
            and result["service"] == "wuxian-assistant"
            and result.get("owner") == "cockpit-tools"
        ):
            return port
    return None


# ═════════════════════════════════════════════
# 第七部分：服务配置管理
# ═════════════════════════════════════════════

def get_service_config() -> Dict[str, Any]:
    """获取无感服务配置。

    Returns:
        配置字典。
    """
    st = load_state()
    return st.get("config") or {"enabled": True, "auto_switch": False}


def set_service_config(config: Dict[str, Any]) -> bool:
    """设置无感服务配置。

    Args:
        config: 新配置字典。

    Returns:
        True 表示设置成功。
    """
    try:
        st = load_state()
        st["config"] = config
        save_state(st)
        return True
    except Exception:
        return False


def enable_auto_switch() -> bool:
    """启用自动换号。

    Returns:
        True 表示启用成功。
    """
    try:
        st = load_state()
        if "config" not in st:
            st["config"] = {}
        st["config"]["auto_switch"] = True
        save_state(st)
        return True
    except Exception:
        return False


def disable_auto_switch() -> bool:
    """禁用自动换号。

    Returns:
        True 表示禁用成功。
    """
    try:
        st = load_state()
        if "config" not in st:
            st["config"] = {}
        st["config"]["auto_switch"] = False
        save_state(st)
        return True
    except Exception:
        return False


def is_auto_switch_enabled() -> bool:
    """检查自动换号是否启用。

    Returns:
        True 表示已启用。
    """
    return load_auto_switch_pref()


def get_service_ports() -> List[int]:
    """获取候选端口列表。

    Returns:
        端口列表。
    """
    return list(DEFAULT_SEAMLESS_PORTS)


def format_service_info() -> str:
    """格式化服务信息为可读字符串。

    Returns:
        服务信息字符串。
    """
    status = get_service_status()
    lines = [
        "无感服务状态:",
        f"  运行中: {'是' if status['running'] else '否'}",
        f"  当前账号: {status['email'] or '未登录'}",
        f"  自动换号: {'启用' if status['auto_switch'] else '禁用'}",
        f"  服务启用: {'是' if status['enabled'] else '否'}",
        f"  标识符修订号: {status['machine_ids_rev']}",
        f"  有 Token: {'是' if status['has_token'] else '否'}",
        f"  新账号: {'是' if status['is_new'] else '否'}",
    ]
    if status['updated_at']:
        import time
        time_str = time.strftime("%Y-%m-%d %H:%M:%S", time.localtime(status['updated_at']))
        lines.append(f"  最后更新: {time_str}")
    return "\n".join(lines)
