# -*- coding: utf-8 -*-
"""
虚备（CursorXuBei）偏好开关持久化
====================================

对照原版首页开关：
  - 激活无感换号（运行态：注入就绪 + 本地无感服务）
  - 自动换号
  - 自动重置机器码
  - 换号后自动发送「继续」

本模块只负责磁盘偏好读写；激活无感的运行态由 GUI / seamless_server 负责。
"""
from __future__ import annotations

import json
from pathlib import Path
from typing import Any, Dict

from .constants import GUI_PREFS_PATH
from .seamless_server import load_auto_switch_pref, save_auto_switch_pref, load_state, save_state

DEFAULT_PREFS: Dict[str, Any] = {
    "auto_reset_machine_id": True,
    "send_continue_after_switch": True,
    "seamless_activate_intent": False,
}


def load_gui_prefs(path: Path | None = None) -> Dict[str, Any]:
    """读取 GUI 综合偏好；缺省键用 DEFAULT_PREFS 补齐。"""
    p = path or GUI_PREFS_PATH
    data = dict(DEFAULT_PREFS)
    if p.exists():
        try:
            raw = json.loads(p.read_text(encoding="utf-8"))
            if isinstance(raw, dict):
                data.update(raw)
        except Exception:
            pass
    data["auto_switch"] = load_auto_switch_pref()
    return data


def save_gui_prefs(prefs: Dict[str, Any], path: Path | None = None) -> Path:
    """写入 GUI 综合偏好，并同步自动换号到既有偏好文件。"""
    p = path or GUI_PREFS_PATH
    p.parent.mkdir(parents=True, exist_ok=True)
    cur = load_gui_prefs(p)
    cur.update(prefs or {})
    auto = bool(cur.pop("auto_switch", load_auto_switch_pref()))
    save_auto_switch_pref(auto)
    to_write = {
        "auto_reset_machine_id": bool(cur.get("auto_reset_machine_id", True)),
        "send_continue_after_switch": bool(cur.get("send_continue_after_switch", True)),
        "seamless_activate_intent": bool(cur.get("seamless_activate_intent", False)),
    }
    p.write_text(json.dumps(to_write, ensure_ascii=False, indent=2), encoding="utf-8")
    st = load_state() or {}
    cfg = dict(st.get("config") or {})
    cfg["auto_reset_machine_id"] = to_write["auto_reset_machine_id"]
    cfg["send_continue_after_switch"] = to_write["send_continue_after_switch"]
    cfg["auto_switch"] = auto
    st["config"] = cfg
    save_state(st)
    return p


def get_auto_reset_machine_id() -> bool:
    return bool(load_gui_prefs().get("auto_reset_machine_id", True))


def set_auto_reset_machine_id(enabled: bool) -> None:
    save_gui_prefs({"auto_reset_machine_id": bool(enabled)})


def get_send_continue_after_switch() -> bool:
    return bool(load_gui_prefs().get("send_continue_after_switch", True))


def set_send_continue_after_switch(enabled: bool) -> None:
    save_gui_prefs({"send_continue_after_switch": bool(enabled)})
