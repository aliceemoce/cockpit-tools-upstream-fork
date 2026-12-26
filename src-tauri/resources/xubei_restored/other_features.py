# -*- coding: utf-8 -*-
"""
虚备（CursorXuBei）其他功能模块
==================================

本模块实现「其他功能」面板中的各项操作，包括：
  1. 对话备份/导入 — 备份和恢复 Cursor 的 state.vscdb 对话数据库
  2. 网络设置重置/恢复 — 重置和恢复 Cursor 的代理/网络配置
  3. 会话配置管理 — 操作 Cursor 的 settings.json

安全约束：
  - 禁止 taskkill Cursor 进程
  - 导入对话前若 Cursor 在跑则拒绝操作
  - 大文件备份有大小限制（默认 512 MiB）

来源证据：
  - Nuitka 还原的 other_features.py（262 行核心代码）
  - unpacked/chinese_strings.txt 第 28–46、438–453、1009–1021 行
"""
from __future__ import annotations

import json
import logging
import os
import shutil
import sqlite3
import subprocess
import time
from datetime import datetime
from pathlib import Path
from typing import Any, Dict, List, Optional, Tuple

from .constants import (
    CHAT_BACKUP_DIR,
    CURSOR_SETTINGS_PATH,
    CURSOR_USER_DIR,
    CURSOR_VSCDB_PATH,
    DEFAULT_MAX_BACKUP_BYTES,
    NETWORK_BACKUP_PATH,
    NETWORK_KEYS,
)

# ─────────────────────────────────────────────
# 模块级日志
# ─────────────────────────────────────────────
logger = logging.getLogger(__name__)


# ═════════════════════════════════════════════
# 第一部分：路径辅助
# ═════════════════════════════════════════════

def cursor_user_root() -> Path:
    """获取 Cursor 用户数据根目录（%APPDATA%/Cursor/User）。

    Returns:
        Cursor User 目录路径。
    """
    return CURSOR_USER_DIR


def global_chat_db() -> Path:
    """获取 Cursor 对话数据库路径。

    对话数据存储在 globalStorage/state.vscdb 中（SQLite 格式）。

    Returns:
        state.vscdb 文件路径。
    """
    return CURSOR_VSCDB_PATH


def settings_json() -> Path:
    """获取 Cursor settings.json 路径。

    Returns:
        settings.json 文件路径。
    """
    return CURSOR_SETTINGS_PATH


def backup_dir() -> Path:
    """获取对话备份存放目录。

    备份目录与 Cursor 数据目录分离，位于 ~/.wuxian-assistant/chat_backups/。

    Returns:
        备份目录路径（自动创建）。
    """
    d = CHAT_BACKUP_DIR
    d.mkdir(parents=True, exist_ok=True)
    return d


def network_backup_path() -> Path:
    """获取网络设置备份文件路径。

    Returns:
        备份文件路径。
    """
    p = NETWORK_BACKUP_PATH
    p.parent.mkdir(parents=True, exist_ok=True)
    return p


# ═════════════════════════════════════════════
# 第二部分：进程检测
# ═════════════════════════════════════════════

def cursor_running() -> bool:
    """检测本机是否有 Cursor.exe 进程在运行。

    使用 tasklist 命令查询，不杀进程。

    Returns:
        True 表示 Cursor 正在运行。
    """
    try:
        r = subprocess.run(
            ["tasklist", "/FI", "IMAGENAME eq Cursor.exe", "/NH"],
            capture_output=True,
            text=True,
            timeout=8,
            creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0),
        )
        out = (r.stdout or "") + (r.stderr or "")
        return "Cursor.exe" in out
    except Exception:
        return False


# ═════════════════════════════════════════════
# 第三部分：对话备份/导入
# ═════════════════════════════════════════════

def list_chat_backups() -> List[Path]:
    """列出所有对话备份文件（按修改时间倒序）。

    Returns:
        备份文件路径列表。
    """
    files = sorted(
        backup_dir().glob("state_*.vscdb"),
        key=lambda p: p.stat().st_mtime,
        reverse=True,
    )
    return files


def backup_all_chats(
    timeout_sec: float = 30.0,
    max_bytes: Optional[int] = None,
    allow_large: bool = False,
) -> Dict[str, Any]:
    """备份 Cursor 全部对话数据。

    备份 globalStorage/state.vscdb。
    优先使用 SQLite online backup（分页 + 超时）；
    Cursor 存活导致锁库时回退 copy2。
    默认拒绝超大库全量拷贝（默认上限 512 MiB），避免打满磁盘。

    Args:
        timeout_sec: 备份超时时间（秒）。
        max_bytes: 文件大小上限（字节），None 则使用默认值或环境变量。
        allow_large: 是否允许备份超大文件。

    Returns:
        操作结果字典。
    """
    # 确定大小限制
    if max_bytes is None:
        env = os.environ.get("WUXIAN_CHAT_BACKUP_MAX_BYTES", "").strip()
        if env.isdigit():
            max_bytes = int(env)
        else:
            max_bytes = DEFAULT_MAX_BACKUP_BYTES

    src = global_chat_db()
    if not src.exists():
        return {"ok": False, "error": f"未找到对话数据库：{src}"}

    src_size = src.stat().st_size

    # 大文件检查
    if (not allow_large) and max_bytes > 0 and src_size > max_bytes:
        return {
            "ok": True,
            "skipped": True,
            "skip_reason": "source_too_large",
            "path": None,
            "size": src_size,
            "max_bytes": max_bytes,
            "method": "skipped_large",
            "elapsed": 0.0,
            "message": (
                f"已跳过全量对话备份：源库 {src_size} 字节超过上限 {max_bytes} 字节。"
                f"禁止对超大 state.vscdb 做 SQLite backup/copy（会打满磁盘）。"
                f"若确需全量备份，传入 allow_large=True 或提高 max_bytes。"
            ),
        }

    # 生成目标文件名
    ts = datetime.now().strftime("%Y%m%d_%H%M%S")
    dst = backup_dir() / f"state_{ts}.vscdb"
    t0 = time.time()
    method = "sqlite_backup"

    try:
        # 优先 SQLite online backup
        src_conn = sqlite3.connect(
            f"file:{src}?mode=ro", uri=True,
            timeout=min(8.0, timeout_sec),
        )
        dst_conn = sqlite3.connect(str(dst), timeout=min(8.0, timeout_sec))
        try:
            def _progress(_status: int, _remaining: int, _total: int) -> None:
                if time.time() - t0 > timeout_sec:
                    raise TimeoutError(f"sqlite_backup 超过 {timeout_sec}s")

            src_conn.backup(dst_conn, pages=100, progress=_progress)
        finally:
            dst_conn.close()
            src_conn.close()
    except Exception as e1:
        # 清理失败的目标文件
        if dst.exists():
            try:
                dst.unlink()
            except Exception:
                pass

        # 超时不再回退 copy2
        if isinstance(e1, TimeoutError) or "超过" in str(e1):
            return {
                "ok": False,
                "skipped": True,
                "skip_reason": "timeout",
                "size": src_size,
                "max_bytes": max_bytes,
                "method": "aborted_timeout",
                "elapsed": round(time.time() - t0, 2),
                "error": str(e1),
                "message": f"备份中止（超时）：{e1}。未做 copy2 全量回退。",
            }

        # 回退到 copy2
        try:
            if (not allow_large) and max_bytes > 0 and src_size > max_bytes:
                raise RuntimeError("源库过大，禁止 copy2 回退")
            if time.time() - t0 > timeout_sec:
                raise TimeoutError(f"copy2 前已超过 {timeout_sec}s")
            shutil.copy2(src, dst)
            method = "copy2_fallback"
        except Exception as e2:
            msg = f"{e1}; fallback={e2}"
            if cursor_running():
                return {"ok": False, "error": f"Cursor 占用数据库，备份失败：{msg}"}
            return {"ok": False, "error": f"备份失败：{msg}"}

    # 验证备份结果
    if not dst.exists() or dst.stat().st_size <= 0:
        return {"ok": False, "error": "备份失败：目标文件为空"}

    note = ""
    if method == "copy2_fallback":
        note = "（Cursor 占用时用文件副本；导入前须退出 Cursor）"

    msg = (
        f"已备份全部对话（{dst.name}，{dst.stat().st_size} 字节）{note}"
        f"\n备份路径：存放 {backup_dir()}"
    )

    return {
        "ok": True,
        "path": str(dst),
        "size": dst.stat().st_size,
        "method": method,
        "elapsed": round(time.time() - t0, 2),
        "message": msg,
    }


def import_latest_chat(filename: Optional[str] = None) -> Dict[str, Any]:
    """导入对话备份到 Cursor。

    将备份的 state.vscdb 覆盖到 Cursor 的 globalStorage 目录。
    导入前必须确保 Cursor 已完全退出。
    导入前会自动创建安全备份。

    Args:
        filename: 指定备份文件名，None 则使用最新的备份。

    Returns:
        操作结果字典。
    """
    # 安全检查
    if cursor_running():
        return {
            "ok": False,
            "error": "请先确保 Cursor 已完全退出后再导入。（本程序不会结束 Cursor）",
        }

    backups = list_chat_backups()
    if not backups:
        return {"ok": False, "error": "没有可用的对话备份"}

    # 确定源文件
    src: Optional[Path] = None
    if filename:
        cand = backup_dir() / filename
        if not cand.exists():
            return {"ok": False, "error": f"备份不存在：{filename}"}
        src = cand
    else:
        src = backups[0]

    # 目标路径
    dst = global_chat_db()
    dst.parent.mkdir(parents=True, exist_ok=True)

    # 创建安全备份
    safety = dst.with_suffix(
        dst.suffix + f".before_import_{datetime.now().strftime('%Y%m%d_%H%M%S')}"
    )

    try:
        if dst.exists():
            # 安全备份：优先 SQLite backup，失败则 copy2
            try:
                sconn = sqlite3.connect(f"file:{dst}?mode=ro", uri=True, timeout=8.0)
                dconn = sqlite3.connect(str(safety), timeout=8.0)
                try:
                    sconn.backup(dconn)
                finally:
                    dconn.close()
                    sconn.close()
            except Exception:
                shutil.copy2(dst, safety)

        # 执行导入
        shutil.copy2(src, dst)
    except Exception as e:
        return {"ok": False, "error": f"导入失败：{e}"}

    return {
        "ok": True,
        "imported": str(src),
        "safety": str(safety) if safety.exists() else None,
        "message": f"已导入对话备份：{src.name}\n请重新打开 Cursor 查看历史对话。",
    }


# ═════════════════════════════════════════════
# 第四部分：网络设置管理
# ═════════════════════════════════════════════

def _read_settings() -> Tuple[Optional[Dict], Optional[str]]:
    """读取 Cursor settings.json。

    Returns:
        (data, error) 元组。
    """
    p = settings_json()
    if not p.exists():
        return {}, None
    try:
        data = json.loads(p.read_text(encoding="utf-8"))
        if not isinstance(data, dict):
            return None, "无法读取 Cursor settings.json（内容不是合法 JSON）"
        return data, None
    except Exception:
        return None, "无法读取 Cursor settings.json（格式错误）"


def _write_settings(data: Dict) -> None:
    """原子写入 Cursor settings.json。

    使用 tmp + rename 确保写入原子性。

    Args:
        data: 设置字典。
    """
    p = settings_json()
    p.parent.mkdir(parents=True, exist_ok=True)
    tmp = p.with_suffix(".tmp")
    tmp.write_text(
        json.dumps(data, ensure_ascii=False, indent=2),
        encoding="utf-8",
    )
    tmp.replace(p)


def reset_session_network() -> Dict[str, Any]:
    """重置 Cursor 会话配置（清除代理设置）。

    将网络/代理相关配置项清空，使 Cursor 使用直连。
    重置前会备份原始配置到 network_settings_backup.json。

    Returns:
        操作结果字典。
    """
    data, err = _read_settings()
    if err:
        return {"ok": False, "error": err}
    assert data is not None

    # 保存当前配置快照
    snapshot: Dict[str, Any] = {"present": {}, "absent": []}
    for k in NETWORK_KEYS:
        if k in data:
            snapshot["present"][k] = data[k]
        else:
            snapshot["absent"].append(k)
    network_backup_path().write_text(
        json.dumps(snapshot, ensure_ascii=False, indent=2),
        encoding="utf-8",
    )

    # 清除代理设置
    data["http.proxySupport"] = "off"
    data["http.proxy"] = ""

    try:
        _write_settings(data)
    except Exception as e:
        return {"ok": False, "error": f"重置会话配置失败：{e}"}

    return {
        "ok": True,
        "message": "已重置 Cursor 会话配置。请完全退出并重新打开 Cursor 后生效。",
        "backup": str(network_backup_path()),
    }


def restore_session_network() -> Dict[str, Any]:
    """恢复 Cursor 会话配置（从备份还原代理设置）。

    从 network_settings_backup.json 读取之前保存的配置快照，
    恢复到 settings.json 中。

    Returns:
        操作结果字典。
    """
    bp = network_backup_path()
    if not bp.exists():
        return {
            "ok": False,
            "error": "没有可恢复的配置备份，请先使用「重置 Cursor 会话配置」",
        }

    try:
        snap = json.loads(bp.read_text(encoding="utf-8"))
    except Exception:
        return {"ok": False, "error": "配置备份损坏，无法恢复"}

    if not isinstance(snap, dict) or "present" not in snap:
        return {"ok": False, "error": "配置备份格式无效，无法恢复"}

    data, err = _read_settings()
    if err:
        return {"ok": False, "error": err}
    assert data is not None

    # 恢复配置
    present = snap.get("present") or {}
    absent = snap.get("absent") or []

    if not isinstance(present, dict):
        return {"ok": False, "error": "配置备份格式无效，无法恢复"}

    for k, v in present.items():
        data[k] = v
    for k in absent:
        data.pop(k, None)

    try:
        _write_settings(data)
    except Exception as e:
        return {"ok": False, "error": f"恢复配置失败：{e}"}

    return {
        "ok": True,
        "message": "已恢复配置。请完全退出并重新打开 Cursor 后生效。",
    }


# ─────────────────────────────────────────────
# 辅助函数
# ─────────────────────────────────────────────

def list_all_backups() -> List[Dict[str, Any]]:
    """列出所有聊天备份。

    Returns:
        备份信息列表（按时间倒序）。
    """
    backups = list_chat_backups()
    result = []
    for p in backups:
        stat = p.stat()
        result.append({
            "path": str(p),
            "name": p.name,
            "size_bytes": stat.st_size,
            "size_mb": round(stat.st_size / (1024 * 1024), 2),
            "created_at": stat.st_mtime,
        })
    return result


def get_backup_count() -> int:
    """获取聊天备份数量。

    Returns:
        备份文件数量。
    """
    return len(list_chat_backups())


def get_latest_backup() -> Optional[Path]:
    """获取最新的聊天备份。

    Returns:
        最新备份文件路径；无备份返回 None。
    """
    backups = list_chat_backups()
    return backups[0] if backups else None


def delete_backup(filename: str) -> bool:
    """删除指定的聊天备份。

    Args:
        filename: 备份文件名。

    Returns:
        True 表示删除成功。
    """
    try:
        p = backup_dir() / filename
        if p.exists():
            p.unlink()
            return True
        return False
    except Exception:
        return False


def get_network_settings() -> Dict[str, Any]:
    """获取当前 Cursor 网络设置。

    Returns:
        网络设置字典。
    """
    data, err = _read_settings()
    if err:
        return {}
    result = {}
    for k in NETWORK_KEYS:
        if k in (data or {}):
            result[k] = data[k]
    return result


def has_network_backup() -> bool:
    """检查是否存在网络设置备份。

    Returns:
        True 表示存在备份。
    """
    return network_backup_path().exists()
