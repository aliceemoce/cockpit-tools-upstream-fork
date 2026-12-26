# -*- coding: utf-8 -*-
"""
虚备（CursorXuBei）Cursor 用量探测模块
=========================================

本模块实现 Cursor 用量查询与评估，判断当前账号额度是否用尽，
决定是否触发自动换号。

主要功能：
  1. 从 seamless_state 或 state.vscdb 获取 accessToken
  2. 调用 Cursor 官方 API（api2.cursor.sh）查询用量
  3. 解析 GetCurrentPeriodUsage gRPC-Web 响应
  4. 评估用量百分比，判断是否应换号
  5. 支持 hosts 文件钉 IP（解决 DNS 证书不匹配问题）

用量评估逻辑（对齐原版 JS）：
  - 自动换号口径：使用 autoPercentUsed（与 Auto 模式一致）
  - 额度已满判断：bucket_exhausted 或 auto >= 100%
  - wall_percent 仅展示用（原版「不看 wall」判满）

来源证据：
  - Nuitka 还原的 usage_check.py（210 行核心代码）
  - 注入 JS 中的 _USAGE_POLL_MS 定时器调用 /api/check-usage
  - 抓包确认 api2.cursor.sh 的 gRPC-Web 接口
"""
from __future__ import annotations

import http.client
import json
import logging
import os
import socket
import sqlite3
import ssl
import urllib.error
import urllib.request
from pathlib import Path
from typing import Any, Dict, Optional

from .constants import (
    CURSOR_VSCDB_PATH,
    DEFAULT_USAGE_THRESHOLD,
    USAGE_GRPC_PATH,
    USAGE_HOST,
    USAGE_URL,
)
from .seamless_server import load_state

# ─────────────────────────────────────────────
# 模块级日志
# ─────────────────────────────────────────────
logger = logging.getLogger(__name__)


# ═════════════════════════════════════════════
# 第一部分：Token 获取
# ═════════════════════════════════════════════

def _vscdb_token() -> str:
    """从 state.vscdb 读取 cursorAuth/accessToken。

    作为备用 token 来源，当 seamless_state 中没有 token 时使用。

    Returns:
        访问令牌字符串；读取失败返回空字符串。
    """
    p = CURSOR_VSCDB_PATH
    if not p.exists():
        return ""
    try:
        con = sqlite3.connect(f"file:{p}?mode=ro", uri=True)
        cur = con.cursor()
        cur.execute(
            "SELECT value FROM ItemTable WHERE key=?",
            ("cursorAuth/accessToken",),
        )
        row = cur.fetchone()
        con.close()
        return str(row[0] or "") if row else ""
    except Exception:
        return ""


def _access_token() -> str:
    """获取当前可用的 accessToken。

    优先从 seamless_state 读取，回退到 vscdb。

    Returns:
        访问令牌字符串。
    """
    st = load_state() or {}
    tok = str(st.get("accessToken") or "")
    if tok:
        return tok
    return _vscdb_token()


def _threshold() -> float:
    """获取用量阈值配置。

    从 seamless_state.config 中读取 usage_threshold
    或 auto_switch_threshold，默认 DEFAULT_USAGE_THRESHOLD。

    Returns:
        阈值百分比（0-100）。
    """
    st = load_state() or {}
    cfg = st.get("config") or {}
    raw = cfg.get(
        "usage_threshold",
        cfg.get("auto_switch_threshold", DEFAULT_USAGE_THRESHOLD),
    )
    try:
        return float(raw)
    except (TypeError, ValueError):
        return DEFAULT_USAGE_THRESHOLD


# ═════════════════════════════════════════════
# 第二部分：hosts 文件钉 IP
# ═════════════════════════════════════════════

def _hosts_file() -> Path:
    """获取 Windows hosts 文件路径。"""
    windir = Path(os.environ.get("SystemRoot", r"C:\Windows"))
    return windir / "System32" / "drivers" / "etc" / "hosts"


def hosts_pin_ipv4(hostname: str) -> Optional[str]:
    """读取本机 hosts 文件中指定主机名的 IPv4 钉扎地址。

    某些用户会把 api2.cursor.sh 钉到固定 IP，但 urllib 直连
    该 IP 时可能遇到证书不匹配（Hostname mismatch）。
    本函数检测这种情况，以便后续使用 SNI 覆盖。

    Args:
        hostname: 要查询的主机名。

    Returns:
        钉扎的 IPv4 地址；无钉扎返回 None。
    """
    host_l = hostname.strip().lower()
    p = _hosts_file()
    if not p.is_file():
        return None

    # 尝试读取 hosts 文件（支持 UTF-8 和 MBCS）
    try:
        text = p.read_text(encoding="utf-8", errors="replace")
    except Exception:
        try:
            text = p.read_text(encoding="mbcs", errors="replace")
        except Exception:
            return None

    for line in text.splitlines():
        # 去除注释
        s = line.split("#", 1)[0].strip()
        if not s:
            continue
        parts = s.split()
        if len(parts) < 2:
            continue
        ip, *names = parts
        # 匹配主机名
        if any(n.lower() == host_l for n in names):
            # 仅返回 IPv4 地址
            if (
                ip.count(".") == 3
                and all(x.isdigit() and 0 <= int(x) <= 255 for x in ip.split("."))
            ):
                return ip
    return None


# ═════════════════════════════════════════════
# 第三部分：HTTP 请求
# ═════════════════════════════════════════════

def _post_usage_pinned(
    ip: str,
    headers: Dict[str, str],
    body: bytes,
    timeout: float,
) -> Dict[str, Any]:
    """通过 hosts 钉 IP 发送用量查询请求。

    TCP 连接到钉 IP，但 TLS SNI 和 HTTP Host 仍使用原始主机名，
    确保证书校验通过。

    Args:
        ip: 钉扎的 IPv4 地址。
        headers: HTTP 请求头。
        body: 请求体字节。
        timeout: 超时时间（秒）。

    Returns:
        结果字典 {"ok": bool, "data": dict, "via": str}。
    """
    ctx = ssl.create_default_context()
    sock = socket.create_connection((ip, 443), timeout=timeout)
    try:
        # TLS 包装：SNI 使用原始主机名
        ssock = ctx.wrap_socket(sock, server_hostname=USAGE_HOST)
    except Exception:
        sock.close()
        raise

    try:
        conn = http.client.HTTPSConnection(
            USAGE_HOST, 443, timeout=timeout, context=ctx
        )
        conn.sock = ssock
        conn.request(
            "POST",
            USAGE_GRPC_PATH,
            body=body,
            headers={**headers, "Host": USAGE_HOST},
        )
        resp = conn.getresponse()
        raw = resp.read().decode("utf-8", "replace")
        status = int(resp.status)

        if status >= 400:
            return {
                "ok": False,
                "error": f"HTTP {status}",
                "detail": raw[:400],
                "via": f"hosts_pin:{ip}",
            }

        data = json.loads(raw)
        return {"ok": True, "data": data, "via": f"hosts_pin:{ip}"}
    finally:
        try:
            ssock.close()
        except Exception:
            pass


def _post_usage_urllib(
    headers: Dict[str, str],
    body: bytes,
    timeout: float,
) -> Dict[str, Any]:
    """通过 urllib 发送用量查询请求（标准路径）。

    Args:
        headers: HTTP 请求头。
        body: 请求体字节。
        timeout: 超时时间（秒）。

    Returns:
        结果字典。
    """
    req = urllib.request.Request(
        USAGE_URL, data=body, method="POST", headers=headers
    )
    with urllib.request.urlopen(req, timeout=timeout) as r:
        raw = r.read().decode("utf-8", "replace")
    return {"ok": True, "data": json.loads(raw), "via": "urllib"}


def fetch_period_usage(
    token: Optional[str] = None,
    timeout: float = 20.0,
) -> Dict[str, Any]:
    """从 Cursor API 获取当前周期用量数据。

    调用 api2.cursor.sh 的 GetCurrentPeriodUsage gRPC-Web 接口。
    优先使用 hosts 钉 IP 路径（如果存在），否则走标准 urllib。

    Args:
        token: 访问令牌，None 则自动获取。
        timeout: 超时时间（秒）。

    Returns:
        结果字典：
        - ok: 是否成功
        - data: 用量数据（成功时）
        - error: 错误信息（失败时）
        - detail: 详细信息
    """
    tok = token or _access_token()
    if not tok:
        return {"ok": False, "error": "no_access_token"}

    headers = {
        "Authorization": "Bearer " + tok,
        "Content-Type": "application/json",
        "Accept": "application/json",
        "User-Agent": "Mozilla/5.0",
        "Connect-Protocol-Version": "1",
    }
    body = b"{}"

    # 检查 hosts 钉 IP
    pin = hosts_pin_ipv4(USAGE_HOST)
    errors: list[str] = []

    # 优先尝试钉 IP 路径
    if pin:
        try:
            return _post_usage_pinned(pin, headers, body, timeout)
        except Exception as e:
            errors.append(f"hosts_pin:{pin} {type(e).__name__}: {e}")

    # 标准 urllib 路径
    try:
        return _post_usage_urllib(headers, body, timeout)
    except urllib.error.HTTPError as e:
        try:
            detail = e.read().decode("utf-8", "replace")[:400]
        except Exception:
            detail = ""
        err = f"HTTP {e.code}"
        if errors:
            err = "; ".join(errors) + f"; urllib {err}"
        return {"ok": False, "error": err, "detail": detail}
    except Exception as e:
        err = f"{type(e).__name__}: {e}"
        if errors:
            err = "; ".join(errors) + f"; urllib {err}"
        return {"ok": False, "error": err}


# ═════════════════════════════════════════════
# 第四部分：用量评估
# ═════════════════════════════════════════════

def evaluate_usage(
    period: Optional[Dict[str, Any]] = None,
    *,
    threshold: Optional[float] = None,
) -> Dict[str, Any]:
    """评估用量并判断是否应换号。

    将 GetCurrentPeriodUsage JSON 映射为注入 JS 期望的 check-usage 字段。

    评估逻辑：
      - autoPercentUsed → percent（自动换号口径）
      - totalPercentUsed / apiPercentUsed → wall_percent（仅展示）
      - autoBucketModels 仅含 "default" → bucket_exhausted（额度已尽）
      - auto >= 100% 或 bucket_exhausted → quota_full = True
      - auto >= threshold → should_switch = True

    Args:
        period: 用量数据字典，None 则自动获取。
        threshold: 换号阈值，None 则从配置读取。

    Returns:
        评估结果字典（对齐 JS check-usage 响应格式）。
    """
    thr = DEFAULT_USAGE_THRESHOLD if threshold is None else float(threshold)

    # 自动获取用量数据
    if period is None:
        fetched = fetch_period_usage()
        if not fetched.get("ok"):
            return {
                "should_switch": False,
                "quota_full": False,
                "usage_full": False,
                "percent": None,
                "wall_percent": None,
                "status": "probe_failed",
                "error": fetched.get("error"),
                "detail": fetched.get("detail"),
            }
        period = fetched["data"]

    # 提取 planUsage 数据
    plan = (period or {}).get("planUsage") or {}
    auto_pct = plan.get("autoPercentUsed")
    api_pct = plan.get("apiPercentUsed")
    total_pct = plan.get("totalPercentUsed")

    # 提取 autoBucketModels
    buckets = (period or {}).get("autoBucketModels")
    if not isinstance(buckets, list):
        buckets = []

    # 桶耗尽判断：autoBucketModels 仅含 "default" → 额度已用尽
    bucket_exhausted = bool(buckets) and all(
        str(x) == "default" for x in buckets
    )

    # 安全转换为 float
    def _f(v: Any) -> Optional[float]:
        try:
            return float(v) if v is not None else None
        except (TypeError, ValueError):
            return None

    auto_f = _f(auto_pct)
    total_f = _f(total_pct)
    api_f = _f(api_pct)

    # 自动换号口径：与 Auto 模式 auto 一致
    percent = auto_f
    wall_percent = total_f if total_f is not None else api_f

    # 判断逻辑
    at_or_over_thr = auto_f is not None and auto_f >= thr
    full = bucket_exhausted or (auto_f is not None and auto_f >= 100.0)
    should = bool(full or at_or_over_thr)

    # 状态标签
    status = "ok"
    if bucket_exhausted:
        status = "bucket_exhausted"
    elif full:
        status = "usage_full"
    elif should:
        status = "over_threshold"
    elif auto_f is None:
        status = "no_percent"

    return {
        "should_switch": should,
        "quota_full": bool(full),
        "usage_full": bool(full),
        "percent": percent,
        "wall_percent": wall_percent,
        "status": status,
        "threshold": thr,
        "auto_percent": auto_f,
        "api_percent": api_f,
        "total_percent": total_f,
        "auto_bucket_n": len(buckets),
        "bucket_exhausted": bucket_exhausted,
    }


# ═════════════════════════════════════════════
# 第五部分：回调入口
# ═════════════════════════════════════════════

def check_usage_callback() -> Dict[str, Any]:
    """供 SeamlessHandler.usage_callback 直接使用的入口函数。

    自动读取阈值配置并执行用量评估。

    Returns:
        用量评估结果字典。
    """
    return evaluate_usage(threshold=_threshold())


# ═════════════════════════════════════════════
# 第六部分：辅助函数
# ═════════════════════════════════════════════

def format_usage_summary(result: Dict[str, Any]) -> str:
    """将用量评估结果格式化为可读字符串。

    Args:
        result: evaluate_usage 返回的结果字典。

    Returns:
        格式化的用量摘要字符串。
    """
    status = result.get("status", "unknown")
    percent = result.get("percent")
    threshold = result.get("threshold", 0)
    should_switch = result.get("should_switch", False)
    
    if percent is not None:
        pct_str = f"{percent:.1f}%"
    else:
        pct_str = "未知"
    
    status_map = {
        "ok": "正常",
        "over_threshold": "超过阈值",
        "usage_full": "用量已满",
        "bucket_exhausted": "桶已耗尽",
        "probe_failed": "探测失败",
        "no_percent": "无数据",
    }
    status_str = status_map.get(status, status)
    
    lines = [
        f"用量状态: {status_str}",
        f"当前用量: {pct_str}",
        f"换号阈值: {threshold:.1f}%",
        f"是否换号: {'是' if should_switch else '否'}",
    ]
    
    wall_pct = result.get("wall_percent")
    if wall_pct is not None:
        lines.append(f"总用量: {wall_pct:.1f}%")
    
    return "\n".join(lines)


def is_usage_full(result: Dict[str, Any]) -> bool:
    """判断用量是否已满。

    Args:
        result: evaluate_usage 返回的结果字典。

    Returns:
        True 表示用量已满。
    """
    return bool(result.get("quota_full") or result.get("usage_full"))


def should_auto_switch(result: Dict[str, Any]) -> bool:
    """判断是否应触发自动换号。

    Args:
        result: evaluate_usage 返回的结果字典。

    Returns:
        True 表示应触发换号。
    """
    return bool(result.get("should_switch"))


def get_usage_percent(result: Dict[str, Any]) -> Optional[float]:
    """从用量评估结果中提取百分比。

    Args:
        result: evaluate_usage 返回的结果字典。

    Returns:
        用量百分比；无数据返回 None。
    """
    return result.get("percent")


def check_token_available() -> bool:
    """检查当前是否有可用的 accessToken。

    Returns:
        True 表示有可用 token。
    """
    token = _access_token()
    return bool(token and len(token) > 10)


def get_usage_threshold() -> float:
    """获取当前配置的用量阈值。

    Returns:
        阈值百分比（0-100）。
    """
    return _threshold()


def set_usage_threshold(threshold: float) -> bool:
    """设置用量阈值。

    将新阈值写入 seamless_state.config.usage_threshold。

    Args:
        threshold: 新阈值（0-100）。

    Returns:
        True 表示设置成功。
    """
    try:
        from .seamless_server import load_state, save_state
        state = load_state()
        if "config" not in state:
            state["config"] = {}
        state["config"]["usage_threshold"] = float(threshold)
        save_state(state)
        return True
    except Exception:
        return False
