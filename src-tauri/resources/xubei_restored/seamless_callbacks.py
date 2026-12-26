# -*- coding: utf-8 -*-
"""
虚备（CursorXuBei）无感服务回调模块
======================================

本模块提供无感 HTTP 服务使用的回调函数，包括：
  - 旧 Python 自动换号回调（make_switch_callback，严格失败关闭）
  - 用量查询回调（usage_callback）
  - 审计日志记录（append_auto_switch_audit）

架构关系：
  seamless_server.py → SeamlessHandler
    ├── switch_callback ← make_switch_callback()
    └── usage_callback  ← usage_callback

自动换号流程：
  1. Cursor 内 JS 轮询 /api/auto-switch
  2. SeamlessHandler 调用 switch_callback(body)
  3. 旧 Python 服务明确拒绝该请求并记录审计

自动路径不能创建 ApiClient 或调用提供方 /api/v1/switch。自动换号由 Cockpit
Rust 本地账号池链路负责；旧 Python 服务无法访问该池时必须失败关闭，避免
“报告失败但提供方额度已被消耗”。

来源证据：
  - Nuitka 还原的 seamless_callbacks.py（88 行核心代码）
  - 注入 JS 中的 _doSwitch() 函数调用链
"""
from __future__ import annotations

import json
import logging
import time
from pathlib import Path
from typing import Any, Callable, Dict, Optional

from .constants import AUDIT_PATH
from .usage_check import check_usage_callback

# ─────────────────────────────────────────────
# 模块级日志
# ─────────────────────────────────────────────
logger = logging.getLogger(__name__)

# ═════════════════════════════════════════════
# 第一部分：审计日志
# ═════════════════════════════════════════════

def append_auto_switch_audit(row: Dict[str, Any]) -> None:
    """追加一条自动换号审计日志。

    日志以 JSONL 格式写入 AUDIT_PATH（~/.wuxian-assistant/auto_switch_audit.jsonl），
    每行一条 JSON 记录。

    Args:
        row: 审计记录字典，自动添加 ts 时间戳（如果缺失）。
    """
    AUDIT_PATH.parent.mkdir(parents=True, exist_ok=True)
    rec = dict(row)
    rec.setdefault("ts", time.time())
    with AUDIT_PATH.open("a", encoding="utf-8") as f:
        f.write(json.dumps(rec, ensure_ascii=False) + "\n")


# ═════════════════════════════════════════════
# 第二部分：换号回调
# ═════════════════════════════════════════════

def make_switch_callback() -> Callable[[Optional[Dict[str, Any]]], Dict[str, Any]]:
    """创建旧 Python 服务的自动换号回调。

    返回的函数可直接赋给 SeamlessHandler.switch_callback。该回调只保留
    兼容接口和审计，不执行任何提供方请求；自动换号必须由 Cockpit Rust
    本地账号池处理。

    Returns:
        换号回调函数，接受可选 body 字典，返回操作结果字典。

    Example:
        >>> callback = make_switch_callback()
        >>> result = callback({"reason": "api/auto-switch"})
        >>> result["provider_request_attempted"]
        False
    """

    def do_switch(body: Optional[Dict[str, Any]] = None) -> Dict[str, Any]:
        """拒绝旧 Python 自动换号，避免消耗提供方额度。

        Args:
            body: 请求体，可包含 reason 和 force_takeover 字段。

        Returns:
            操作结果字典。
        """
        body = body or {}
        reason = str(body.get("reason") or "api/auto-switch")
        out = {
            "success": False,
            "result": "blocked_provider_pull",
            "message": (
                "自动换号已停用：旧 Python 服务不会向提供方拉号。"
                "请在 Cockpit 中使用本地账号池，或明确执行手动获取账号命令。"
            ),
            "reason": reason,
            "provider_request_attempted": False,
            "account_destination": "none",
            "source": "legacy_python_seamless_callback",
        }
        append_auto_switch_audit(out)
        return out

    return do_switch


# ═════════════════════════════════════════════
# 第三部分：用量查询回调
# ═════════════════════════════════════════════

def usage_callback() -> Dict[str, Any]:
    """用量查询回调函数。

    直接委托给 usage_check.check_usage_callback()。
    供 SeamlessHandler.usage_callback 使用。

    调用链：
      SeamlessHandler.do_POST('/api/check-usage')
        → usage_callback()
          → check_usage_callback()
            → evaluate_usage()
              → fetch_period_usage()  # 调用 Cursor 官方 API

    Returns:
        用量检查结果字典，包含以下字段：
        - should_switch (bool): 是否应触发换号
        - quota_full (bool): 额度是否已满
        - usage_full (bool): 用量是否已满
        - percent (float|None): 自动模式用量百分比
        - wall_percent (float|None): 总用量百分比（仅展示）
        - status (str): 状态标签
          - "ok": 正常
          - "over_threshold": 超过阈值
          - "usage_full": 用量已满
          - "bucket_exhausted": 桶已耗尽
          - "probe_failed": 探测失败
          - "no_percent": 无百分比数据
        - threshold (float): 使用的阈值
        - auto_percent (float|None): 自动模式百分比
        - api_percent (float|None): API 百分比
        - total_percent (float|None): 总百分比
        - auto_bucket_n (int): autoBucketModels 列表长度
        - bucket_exhausted (bool): 桶是否已耗尽
    """
    return check_usage_callback()


# ═════════════════════════════════════════════
# 第四部分：辅助函数
# ═════════════════════════════════════════════

def is_switching() -> bool:
    """查询当前是否正在执行换号操作。

    用于外部模块检测换号状态（如 UI 显示）。

    Returns:
        True 表示换号正在进行中。
    """
    return _switching


def read_audit_log(max_lines: int = 100) -> List[Dict[str, Any]]:
    """读取最近的自动换号审计日志。

    从 AUDIT_PATH 文件中读取最后 N 行 JSONL 记录。

    Args:
        max_lines: 最大读取行数，默认 100。

    Returns:
        审计记录列表（按时间倒序）。
    """
    if not AUDIT_PATH.exists():
        return []
    try:
        lines = AUDIT_PATH.read_text(encoding="utf-8").strip().splitlines()
        records = []
        for line in lines[-max_lines:]:
            try:
                records.append(json.loads(line))
            except Exception:
                continue
        records.reverse()
        return records
    except Exception:
        return []


def clear_audit_log() -> bool:
    """清空审计日志文件。

    Returns:
        True 表示成功清空。
    """
    try:
        if AUDIT_PATH.exists():
            AUDIT_PATH.write_text("", encoding="utf-8")
            return True
        return True
    except Exception:
        return False


# ═════════════════════════════════════════════
# 第六部分：常量与配置
# ═════════════════════════════════════════════

#: 审计日志文件最大行数（超过后自动截断）
MAX_AUDIT_LINES: int = 10000

#: 换号超时时间（秒）
SWITCH_TIMEOUT: float = 60.0

#: 审计日志字段名
AUDIT_FIELD_SUCCESS: str = "success"
AUDIT_FIELD_EMAIL: str = "email"
AUDIT_FIELD_MESSAGE: str = "message"
AUDIT_FIELD_REASON: str = "reason"
AUDIT_FIELD_TIMESTAMP: str = "ts"


def get_audit_config() -> Dict[str, Any]:
    """获取审计日志配置。

    Returns:
        配置字典。
    """
    return {
        "max_lines": MAX_AUDIT_LINES,
        "switch_timeout": SWITCH_TIMEOUT,
        "audit_path": str(AUDIT_PATH),
    }


def rotate_audit_log() -> bool:
    """轮转审计日志（超过最大行数时截断）。

    Returns:
        True 表示成功轮转。
    """
    if not AUDIT_PATH.exists():
        return True
    try:
        lines = AUDIT_PATH.read_text(encoding="utf-8").strip().splitlines()
        if len(lines) > MAX_AUDIT_LINES:
            # 保留最新的一半
            keep = lines[-(MAX_AUDIT_LINES // 2):]
            AUDIT_PATH.write_text("\n".join(keep) + "\n", encoding="utf-8")
            return True
        return True
    except Exception:
        return False


# ═════════════════════════════════════════════
# 第五部分：审计日志高级查询
# ═════════════════════════════════════════════

def format_audit_entry(entry: Dict[str, Any]) -> str:
    """格式化单条审计记录为可读字符串。

    Args:
        entry: 审计记录字典。

    Returns:
        格式化的字符串。
    """
    ts = entry.get("ts", 0)
    time_str = time.strftime("%Y-%m-%d %H:%M:%S", time.localtime(ts)) if ts else "unknown"
    success = entry.get("success", False)
    status_str = "成功" if success else "失败"
    email = entry.get("email", "")
    message = entry.get("message", "")
    reason = entry.get("reason", "")
    return f"[{time_str}] {status_str}: {email} | {message} | reason={reason}"


def get_last_switch_time() -> Optional[float]:
    """获取最后一次换号的时间戳。

    Returns:
        Unix 时间戳；无记录返回 None。
    """
    records = read_audit_log(max_lines=1)
    if records:
        return records[0].get("ts")
    return None


def get_switch_count(hours: int = 24) -> int:
    """统计指定时间范围内的换号次数。

    Args:
        hours: 时间范围（小时），默认 24 小时。

    Returns:
        换号次数。
    """
    if not AUDIT_PATH.exists():
        return 0
    cutoff = time.time() - (hours * 3600)
    count = 0
    try:
        lines = AUDIT_PATH.read_text(encoding="utf-8").strip().splitlines()
        for line in lines:
            try:
                rec = json.loads(line)
                if rec.get("ts", 0) >= cutoff and rec.get("success"):
                    count += 1
            except Exception:
                continue
    except Exception:
        pass
    return count


def get_switch_history(limit: int = 10) -> List[Dict[str, Any]]:
    """获取最近的换号历史记录。

    Args:
        limit: 返回记录数量限制，默认 10 条。

    Returns:
        换号历史列表（按时间倒序）。
    """
    records = read_audit_log(max_lines=limit)
    history = []
    for rec in records:
        history.append({
            "timestamp": rec.get("ts"),
            "success": rec.get("success", False),
            "email": rec.get("email", ""),
            "message": rec.get("message", ""),
            "reason": rec.get("reason", ""),
        })
    return history


def export_audit_log(output_path: Path) -> bool:
    """导出审计日志到指定文件。

    Args:
        output_path: 输出文件路径。

    Returns:
        True 表示成功导出。
    """
    if not AUDIT_PATH.exists():
        return False
    try:
        import shutil
        output_path.parent.mkdir(parents=True, exist_ok=True)
        shutil.copy2(AUDIT_PATH, output_path)
        return True
    except Exception:
        return False
