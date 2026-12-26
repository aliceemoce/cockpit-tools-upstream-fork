# -*- coding: utf-8 -*-
"""
虚备（CursorXuBei）换号流程模块
==================================

本模块实现换号后的账号应用流程，将服务端返回的新账号信息
写入 Cursor 的各个存储位置，使 Cursor 使用新账号身份。

写入目标：
  1. seamless_state.json — 无感服务状态文件
  2. wx_token.txt — Cursor 根目录下的 token 文件
  3. wx_mid.json — 机器标识符 JSON
  4. wx_eh_map.json — ExtHost ID 映射表
  5. machineId / machineid.json — 机器标识符文件
  6. globalStorage/machine-id — 全局存储中的机器 ID
  7. globalStorage/storage.json — 遥测标识符
  8. globalStorage/state.vscdb — SQLite 数据库中的认证信息

来源证据：
  - Nuitka 还原的 switch_flow.py（185 行核心代码）
  - 本机 %APPDATA%/Cursor/ 目录结构确认文件路径
  - 注入 JS 中 _wxTF / _wxMF 等常量确认文件名
"""
from __future__ import annotations

import hashlib
import json
import logging
import os
import sqlite3
import time
import uuid
from pathlib import Path
from typing import Any, Dict, List, Optional

from .constants import STATE_PATH
from .models import ExtractedAccount, IdMapping, MachineIdSet
from .seamless_server import load_state, save_state

# ─────────────────────────────────────────────
# 模块级日志
# ─────────────────────────────────────────────
logger = logging.getLogger(__name__)


# ═════════════════════════════════════════════
# 第一部分：路径辅助
# ═════════════════════════════════════════════

def cursor_root() -> Path:
    """获取 Cursor 数据根目录（%APPDATA%/Cursor）。"""
    return Path(os.environ.get("APPDATA", "")) / "Cursor"


# ═════════════════════════════════════════════
# 第二部分：机器标识符生成
# ═════════════════════════════════════════════

def gen_machine_ids() -> Dict[str, str]:
    """生成一组全新的随机机器标识符。

    生成算法：
      - machineId: SHA-256(uuid4 + uuid4) → 64 位十六进制
      - macMachineId: SHA-512(uuid4 + uuid4) → 128 位十六进制
      - devDeviceId: UUID v4 字符串
      - sqmId: 大写 UUID v4，带花括号

    Returns:
        机器标识符字典。
    """
    mid = hashlib.sha256(
        uuid.uuid4().bytes + uuid.uuid4().bytes
    ).hexdigest()
    mac = hashlib.sha512(
        uuid.uuid4().bytes + uuid.uuid4().bytes
    ).hexdigest()
    return {
        "machineId": mid,
        "macMachineId": mac,
        "devDeviceId": str(uuid.uuid4()),
        "sqmId": "{" + str(uuid.uuid4()).upper() + "}",
    }


# ═════════════════════════════════════════════
# 第三部分：文件写入
# ═════════════════════════════════════════════

def write_wx_sidecars(
    token: str,
    machine_ids: Dict[str, str],
    old_ids: Optional[Dict[str, str]] = None,
) -> None:
    """写入 wx_* 辅助文件到 Cursor 根目录。

    这些文件被注入到 extensionHostProcess.js 的 JS 代码读取，
    用于在 ExtHost 层重写请求中的标识符。

    写入文件：
      - wx_token.txt: 访问令牌
      - wx_mid.json: 当前机器标识符
      - wx_eh_map.json: 旧→新 ID 映射表（供 ExtHost 替换用）

    Args:
        token: 访问令牌字符串。
        machine_ids: 新机器标识符字典。
        old_ids: 旧机器标识符字典（用于构建映射）。
    """
    root = cursor_root()
    root.mkdir(parents=True, exist_ok=True)

    # wx_token.txt — ExtHost 读取此文件设置 Authorization 头
    (root / "wx_token.txt").write_text(token or "", encoding="utf-8")

    # wx_mid.json — 当前机器标识符
    mid_doc = {
        "machineId": machine_ids.get("machineId"),
        "macMachineId": machine_ids.get("macMachineId"),
    }
    (root / "wx_mid.json").write_text(
        json.dumps(mid_doc, ensure_ascii=False), encoding="utf-8"
    )

    # wx_eh_map.json — ID 映射表
    mappings: List[Dict[str, str]] = []
    if old_ids:
        for k in ("machineId", "macMachineId"):
            o, n = old_ids.get(k), machine_ids.get(k)
            if o and n and o != n and len(str(o)) == len(str(n)):
                mappings.append({"old": o, "new": n})
    (root / "wx_eh_map.json").write_text(
        json.dumps({"mappings": mappings}, ensure_ascii=False), encoding="utf-8"
    )


def write_machine_id_file(machine_ids: Dict[str, str]) -> None:
    """写入机器标识符到多个位置。

    写入文件：
      - Cursor/machineId: 纯文本 machineId
      - Cursor/machineid.json: JSON 格式
      - Cursor/User/globalStorage/machine-id: 全局存储

    Args:
        machine_ids: 机器标识符字典。
    """
    root = cursor_root()

    # 纯文本
    (root / "machineId").write_text(
        machine_ids["machineId"], encoding="utf-8"
    )

    # JSON 格式
    (root / "machineid.json").write_text(
        json.dumps(
            {
                "machineId": machine_ids["machineId"],
                "macMachineId": machine_ids.get("macMachineId"),
            },
            ensure_ascii=False,
        ),
        encoding="utf-8",
    )

    # 全局存储
    gs = root / "User" / "globalStorage"
    gs.mkdir(parents=True, exist_ok=True)
    (gs / "machine-id").write_text(
        machine_ids["machineId"], encoding="utf-8"
    )


def patch_storage_json(machine_ids: Dict[str, str]) -> bool:
    """修补 globalStorage/storage.json 中的遥测标识符。

    注入的 main.js 代码会动态读取此文件中的 machineId，
    使 Cursor 主进程使用新的标识符。

    Args:
        machine_ids: 机器标识符字典。

    Returns:
        True 表示成功修补。
    """
    p = cursor_root() / "User" / "globalStorage" / "storage.json"
    if not p.exists():
        return False
    try:
        data = json.loads(p.read_text(encoding="utf-8"))
    except Exception:
        return False

    # 更新遥测标识符
    data["telemetry.machineId"] = machine_ids["machineId"]
    data["telemetry.macMachineId"] = machine_ids.get("macMachineId")
    data["telemetry.devDeviceId"] = machine_ids.get("devDeviceId")
    data["telemetry.sqmId"] = machine_ids.get("sqmId")

    # 原子写入
    tmp = p.with_suffix(".tmp")
    tmp.write_text(
        json.dumps(data, ensure_ascii=False, indent=2), encoding="utf-8"
    )
    try:
        tmp.replace(p)
        return True
    except Exception:
        return False


def patch_vscdb_auth(
    email: str,
    access_token: str,
    machine_ids: Dict[str, str],
) -> bool:
    """修补 state.vscdb 中的认证和遥测信息。

    使用 SQLite UPSERT 写入以下键值对到 ItemTable：
      - cursorAuth/accessToken
      - cursorAuth/cachedEmail
      - telemetry.machineId
      - telemetry.macMachineId
      - telemetry.devDeviceId
      - telemetry.sqmId

    Args:
        email: 账户邮箱。
        access_token: 访问令牌。
        machine_ids: 机器标识符字典。

    Returns:
        True 表示成功修补。
    """
    p = cursor_root() / "User" / "globalStorage" / "state.vscdb"
    if not p.exists():
        return False
    try:
        conn = sqlite3.connect(str(p), timeout=2)
        cur = conn.cursor()

        # 要写入的键值对
        pairs = {
            "cursorAuth/accessToken": access_token,
            "cursorAuth/cachedEmail": email,
            "telemetry.machineId": machine_ids.get("machineId"),
            "telemetry.macMachineId": machine_ids.get("macMachineId"),
            "telemetry.devDeviceId": machine_ids.get("devDeviceId"),
            "telemetry.sqmId": machine_ids.get("sqmId"),
        }

        for k, v in pairs.items():
            if v is None:
                continue
            cur.execute(
                "INSERT INTO ItemTable (key, value) VALUES (?, ?) "
                "ON CONFLICT(key) DO UPDATE SET value=excluded.value",
                (k, v),
            )

        conn.commit()
        conn.close()
        return True
    except Exception:
        return False


# ═════════════════════════════════════════════
# 第四部分：主入口函数
# ═════════════════════════════════════════════

def apply_account(
    email: str,
    access_token: str,
    refresh_token: Optional[str] = None,
    machine_ids: Optional[Dict[str, str]] = None,
    *,
    is_new: bool = True,
) -> Dict[str, Any]:
    """应用新账号到 Cursor 的所有存储位置。

    这是换号流程的核心函数，执行以下操作：
      1. 生成新机器标识符（或使用提供的）
      2. 更新 seamless_state.json
      3. 写入 wx_* 辅助文件
      4. 写入 machineId 文件
      5. 修补 storage.json
      6. 修补 state.vscdb

    Args:
        email: 新账户邮箱。
        access_token: 新访问令牌。
        refresh_token: 刷新令牌，None 则等于 access_token。
        machine_ids: 机器标识符，None 则自动生成。
        is_new: 是否标记为新分配账户。

    Returns:
        操作结果字典。
    """
    # 读取旧状态
    old = load_state()
    old_ids = old.get("machineIds") if isinstance(old.get("machineIds"), dict) else None

    # 机器码：未传入时权威走 MachineIDResetter（污染检测 / eh_map / 回读 / 系统 GUID）
    reset_diag: Dict[str, Any] = {}
    used_resetter = False
    if machine_ids is None:
        from .machine_reset import reset_machine_ids

        reset_ok, mids, reset_diag = reset_machine_ids()
        used_resetter = True
        if not mids.get("machineId"):
            raise RuntimeError(f"machine_reset 未生成 machineId: {reset_diag}")
        if not reset_ok and reset_diag:
            logger.warning("machine_reset 部分步骤失败: %s", reset_diag)
    else:
        mids = machine_ids

    rev = int(old.get("machineIdsRev") or 0) + 1

    # 构建新状态
    st: Dict[str, Any] = {
        "config": old.get("config") or {"enabled": True, "auto_switch": True},
        "accessToken": access_token,
        "refreshToken": refresh_token or access_token,
        "email": email,
        "is_new": is_new,
        "machineIds": mids,
        "machineIdsRev": rev,
        "mappings": [],
        "reset_ok": True,
        "updated_at": time.time(),
    }
    if reset_diag:
        st["machine_reset_diagnostics"] = reset_diag

    # 构建 ID 映射
    if old_ids:
        maps: List[Dict[str, str]] = []
        for k in ("machineId", "macMachineId"):
            o, n = old_ids.get(k), mids.get(k)
            if o and n and len(str(o)) == len(str(n)):
                maps.append({"old": o, "new": n})
        st["mappings"] = maps

    # 写入所有位置
    save_state(st)
    write_wx_sidecars(
        access_token, mids,
        old_ids if isinstance(old_ids, dict) else None,
    )
    write_machine_id_file(mids)
    storage_ok = patch_storage_json(mids)
    vscdb_ok = patch_vscdb_auth(email, access_token, mids)
    # MachineIDResetter 已含系统 GUID；仅未走 resetter 时补 reset_system_machine_guid
    if used_resetter:
        guid_ok = "system_guid" not in reset_diag
    else:
        guid_ok = reset_system_machine_guid()

    return {
        "success": True,
        "email": email,
        "seamless_state": str(STATE_PATH),
        "storage_ok": storage_ok,
        "vscdb_ok": vscdb_ok,
        "guid_ok": guid_ok,
        "machineIdsRev": rev,
        "used_machine_resetter": used_resetter,
        "machine_reset_diagnostics": reset_diag,
    }


def extract_account_from_switch_response(resp: Any) -> Dict[str, Any]:
    """从换号 API 响应中提取账户信息。

    支持多种响应格式：
      - 直接包含 email/accessToken
      - 嵌套在 data 对象中
      - 嵌套在 account/cursor 对象中
      - 使用不同键名（cursor_email / access_token / cursor_token 等）

    Args:
        resp: 换号 API 原始响应。

    Returns:
        标准化账户信息字典：
        {
            "email": str,
            "accessToken": str,
            "refreshToken": str,
            "machineIds": dict | None,
            "raw": dict,
        }

    Raises:
        ValueError: 如果无法提取 email 或 token。
    """
    if not isinstance(resp, dict):
        raise ValueError(f"unexpected switch response type: {type(resp)}")

    # 尝试从 data 层提取
    data = resp.get("data") if isinstance(resp.get("data"), dict) else resp

    email = data.get("email") or data.get("cursor_email") or data.get("account")
    token = (
        data.get("accessToken")
        or data.get("access_token")
        or data.get("token")
        or data.get("cursor_token")
    )
    refresh = (
        data.get("refreshToken")
        or data.get("refresh_token")
        or data.get("token")
        or token
    )
    mids = data.get("machineIds") or data.get("machine_ids")

    # 尝试从嵌套 account 对象提取
    if not email or not token:
        acc = data.get("account") or data.get("cursor") or {}
        email = email or acc.get("email")
        token = token or acc.get("accessToken") or acc.get("token")
        refresh = refresh or acc.get("refreshToken") or token
        mids = mids or acc.get("machineIds")

    if not email or not token:
        raise ValueError(
            f"cannot extract email/token from: "
            f"{json.dumps(resp, ensure_ascii=False)[:500]}"
        )

    return {
        "email": email,
        "accessToken": token,
        "refreshToken": refresh,
        "machineIds": mids,
        "raw": resp,
    }


# ═════════════════════════════════════════════
# 第五部分：验证与辅助函数
# ═════════════════════════════════════════════

def validate_machine_ids(machine_ids: Dict[str, str]) -> bool:
    """验证机器标识符字典的完整性。

    检查是否包含所有必需的标识符字段。

    Args:
        machine_ids: 机器标识符字典。

    Returns:
        True 表示验证通过。
    """
    required_fields = {"machineId", "macMachineId", "devDeviceId", "sqmId"}
    if not isinstance(machine_ids, dict):
        return False
    for field in required_fields:
        if field not in machine_ids or not machine_ids[field]:
            return False
    return True


def validate_account_info(email: str, access_token: str) -> bool:
    """验证账户信息的基本有效性。

    Args:
        email: 邮箱地址。
        access_token: 访问令牌。

    Returns:
        True 表示基本信息有效。
    """
    if not email or not access_token:
        return False
    if "@" not in email:
        return False
    if len(access_token) < 10:
        return False
    return True


def get_current_account_info() -> Optional[Dict[str, Any]]:
    """获取当前 seamless_state 中的账户信息。

    Returns:
        账户信息字典；无信息返回 None。
    """
    state = load_state()
    if not state:
        return None
    email = state.get("email")
    token = state.get("accessToken")
    if not email or not token:
        return None
    return {
        "email": email,
        "accessToken": token,
        "refreshToken": state.get("refreshToken"),
        "machineIds": state.get("machineIds"),
        "machineIdsRev": state.get("machineIdsRev", 0),
        "updated_at": state.get("updated_at"),
    }


def clear_account_info() -> bool:
    """清空当前账户信息。

    Returns:
        True 表示成功清空。
    """
    try:
        state = load_state()
        state.pop("accessToken", None)
        state.pop("refreshToken", None)
        state.pop("email", None)
        save_state(state)
        return True
    except Exception:
        return False


def get_id_mapping() -> List[Dict[str, str]]:
    """获取当前的旧→新 ID 映射表。

    Returns:
        映射列表，每项包含 "old" 和 "new" 键。
    """
    state = load_state()
    mappings = state.get("mappings") or []
    if not isinstance(mappings, list):
        return []
    return mappings


def check_wx_files_exist() -> bool:
    """检查 wx_* 辅助文件是否存在。

    Returns:
        True 表示所有必需文件存在。
    """
    root = cursor_root()
    required_files = ["wx_token.txt", "wx_mid.json", "wx_eh_map.json"]
    for fname in required_files:
        if not (root / fname).exists():
            return False
    return True


def read_wx_token() -> str:
    """读取 wx_token.txt 中的访问令牌。

    Returns:
        令牌字符串；文件不存在返回空字符串。
    """
    root = cursor_root()
    token_file = root / "wx_token.txt"
    if not token_file.exists():
        return ""
    try:
        return token_file.read_text(encoding="utf-8").strip()
    except Exception:
        return ""


def read_wx_machine_ids() -> Optional[Dict[str, str]]:
    """读取 wx_mid.json 中的机器标识符。

    Returns:
        机器标识符字典；读取失败返回 None。
    """
    root = cursor_root()
    mid_file = root / "wx_mid.json"
    if not mid_file.exists():
        return None
    try:
        data = json.loads(mid_file.read_text(encoding="utf-8"))
        if isinstance(data, dict):
            return data
        return None
    except Exception:
        return None


# ═════════════════════════════════════════════
# 系统级 MachineGuid 重置（来自 machine_reset_320.pyc）
# ═════════════════════════════════════════════

def reset_system_machine_guid() -> bool:
    """重置系统级 MachineGuid（HKLM\\SOFTWARE\\Microsoft\\Cryptography\\MachineGuid）。

    来源：machine_reset_320.pyc 中 MachineIDResetter._reset_machine_guid()
    需要管理员权限；非 Windows 或权限不足时返回 True（跳过不算失败）。

    Returns:
        True 表示成功或跳过；False 表示失败。
    """
    import sys
    if sys.platform != 'win32':
        return True  # 非 Windows 跳过
    try:
        import winreg
        new_guid = str(uuid.uuid4())
        key = winreg.OpenKey(
            winreg.HKEY_LOCAL_MACHINE,
            r'SOFTWARE\Microsoft\Cryptography',
            0,
            winreg.KEY_SET_VALUE | winreg.KEY_WOW64_64KEY,
        )
        try:
            winreg.SetValueEx(key, 'MachineGuid', 0, winreg.REG_SZ, new_guid)
        finally:
            winreg.CloseKey(key)
        logger.info('系统级 MachineGuid 已更新: %s', new_guid)
        return True
    except PermissionError:
        logger.warning('系统级 MachineGuid 跳过：权限不足（需管理员）')
        return True  # 权限不足不算失败
    except Exception as e:
        logger.error('系统级 MachineGuid 重置失败: %s', e)
        return False
