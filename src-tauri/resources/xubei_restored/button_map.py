# -*- coding: utf-8 -*-
"""
虚备（CursorXuBei）UI 按钮/功能映射表模块
============================================

本模块定义虚备 GUI 界面中的按钮/功能映射关系，
将 UI 显示文案与后端实现函数关联起来。

映射结构：
  每个按钮定义包含：
    - ui: UI 显示文案（从原版字符串提取）
    - evidence: 逆向证据（抓包/代码/字符串）
    - action: 对应的后端函数路径
    - status: 实现状态（已实现/未实现）

来源证据：
  - unpacked/ui_strings_clean.json
  - 本机已注入 Cursor 3.5.33 与 .bak 对照
  - core/_inject_payloads_318_body.txt
  - core/_exthost_hook_318_body.txt
  - re_protocol 抓包数据
"""
from __future__ import annotations

from typing import Any, Dict, List, Optional

# ─────────────────────────────────────────────
# 按钮/功能映射表
# ─────────────────────────────────────────────

BUTTON_MAP: List[Dict[str, Any]] = [
    {
        "ui": "注入（无感 Basic）",
        "evidence": [
            "u注入 JS 代码。pro=False 仅 Basic 无感换号",
            "tu注入成功（无感换号 + ExtHost 指纹），重启 Cursor 后生效",
            "live: /*i0*/ /*i1s*/ /*i2s*//*wxv=*/ /*wxCsum*/ /*wxEhS*/ main.__cs_mid",
        ],
        "action": "xubei_re.cursor_injector.inject",
        "status": "已实现 Basic；Pro 另键「Pro注入」→ inject(pro=True)",
        "params": {
            "pro": False,
            "kill": False,
            "allow_live_write": False,
        },
    },
    {
        "ui": "还原 Cursor",
        "evidence": [
            "还原 Cursor 无感注入（workbench + ExtHost + Util + main.js 动态 patch）。",
            "u还原注入，优先使用 .bak 备份，否则移除 marker 代码",
            "tu已从备份还原 / tu当前未注入，无需还原",
        ],
        "action": "xubei_re.cursor_injector.restore",
        "status": "已实现（优先 .bak）",
        "params": {
            "kill": False,
            "allow_live_write": False,
        },
    },
    {
        "ui": "换号 / 获取账号",
        "evidence": [
            "抓包 POST /api/v1/switch + HMAC/AES",
            "写入 seamless_state / wx_* / storage / vscdb",
        ],
        "action": "api_client.switch + switch_flow.apply_account",
        "status": "已实现并验收",
        "params": {
            "force_takeover": False,
        },
    },
    {
        "ui": "启动本地无感服务",
        "evidence": [
            "u已启动本地无感服务 (端口",
            "service=wuxian-assistant；注入脚本轮询 14520–14524",
        ],
        "action": "seamless_server.serve",
        "status": "已实现",
        "params": {
            "port": None,  # 自动选择可用端口
        },
    },
    {
        "ui": "查授权 / license",
        "evidence": ["GET /api/v1/license 抓包还原"],
        "action": "api_client.license",
        "status": "已实现",
        "params": {},
    },
    {
        "ui": "卡密激活",
        "evidence": ["u激活卡密", "Fu未激活卡密…", "POST /api/v1/cards/activate"],
        "action": "api_client.activate_card",
        "status": "已实现（GUI 对话框 + API）",
        "params": {},
    },
    {
        "ui": "Pro 注入",
        "evidence": [
            "u注入 JS 代码。pro=True 走 Pro 超集",
            "payloads/_pro_patches.json + i3_membership.js + i_pro_exthost_wx.js（14.3.5 exe）",
            "markers: /*i3s*/ /*wxAnthropicPatch*/ /*wxPure*/ /*wxTab*/ /*wxExtV*/ /*wxFetchIntercept*/",
            "decompiled/_pro_wire_selfcheck_20260908b.json synthetic_pro_ok=true",
            "域名→中继：无硬编码成对；机制=_wx* + wx_eh_map.json（见 _pro_domain_hunt_result_20260908.json）",
        ],
        "action": "cursor_injector.inject",
        "status": "已接线：Pro 载荷含 ExtHost 完整 _wx*；inject(pro=True) 真路径；写盘后靠 Pro 标记验收，禁止假成功",
        "params": {
            "pro": True,
        },
    },
    {
        "ui": "激活无感换号（开关）",
        "evidence": ["首页开关：注入 + 本地无感服务"],
        "action": "gui._on_activate_changed → inject + seamless_server.serve",
        "status": "已实现",
        "params": {},
    },
    {
        "ui": "自动换号（开关）",
        "evidence": ["auto_switch_pref.json", "seamless_state.config.auto_switch"],
        "action": "prefs / seamless_server.save_auto_switch_pref",
        "status": "已实现",
        "params": {},
    },
    {
        "ui": "自动重置机器码（开关）",
        "evidence": ["gui_prefs.json auto_reset_machine_id"],
        "action": "prefs.set_auto_reset_machine_id",
        "status": "已实现",
        "params": {},
    },
    {
        "ui": "换号后自动发送继续（开关）",
        "evidence": ["gui_prefs.json send_continue_after_switch", "seamless_state.pending_resume"],
        "action": "prefs.set_send_continue_after_switch",
        "status": "已实现（写 state；编辑器内发送依赖注入载荷）",
        "params": {},
    },
]


# ─────────────────────────────────────────────
# 辅助函数
# ─────────────────────────────────────────────

def get_button_by_ui(ui_text: str) -> Optional[Dict[str, Any]]:
    """根据 UI 显示文案查找按钮定义。

    Args:
        ui_text: UI 显示文案。

    Returns:
        按钮定义字典；未找到返回 None。
    """
    for btn in BUTTON_MAP:
        if btn["ui"] == ui_text:
            return btn
    return None


def get_button_by_action(action_path: str) -> Optional[Dict[str, Any]]:
    """根据后端函数路径查找按钮定义。

    Args:
        action_path: 后端函数路径（如 "xubei_re.cursor_injector.inject"）。

    Returns:
        按钮定义字典；未找到返回 None。
    """
    for btn in BUTTON_MAP:
        if btn.get("action") == action_path:
            return btn
    return None


def list_implemented_buttons() -> List[Dict[str, Any]]:
    """列出所有已实现的按钮。

    Returns:
        已实现按钮的列表。
    """
    return [btn for btn in BUTTON_MAP if btn.get("status", "").startswith("已实现")]


def list_unimplemented_buttons() -> List[Dict[str, Any]]:
    """列出所有未实现的按钮。

    Returns:
        未实现按钮的列表。
    """
    return [btn for btn in BUTTON_MAP if btn.get("status", "").startswith("未实现")]


def get_all_actions() -> List[str]:
    """获取所有按钮对应的后端函数路径。

    Returns:
        后端函数路径列表（去重）。
    """
    actions = []
    for btn in BUTTON_MAP:
        action = btn.get("action")
        if action and action not in actions:
            actions.append(action)
    return actions


def validate_button_map() -> bool:
    """验证按钮映射表的完整性。

    检查每个按钮是否包含必需字段。

    Returns:
        True 表示验证通过。
    """
    required_fields = {"ui", "evidence", "action", "status"}
    for btn in BUTTON_MAP:
        for field in required_fields:
            if field not in btn:
                return False
        if not isinstance(btn["evidence"], list):
            return False
    return True


# ─────────────────────────────────────────────
# 常量与配置
# ─────────────────────────────────────────────

#: 按钮状态标签
STATUS_IMPLEMENTED: str = "已实现"
STATUS_PARTIAL: str = "部分实现"
STATUS_UNIMPLEMENTED: str = "未实现"

#: 按钮字段名
FIELD_UI: str = "ui"
FIELD_EVIDENCE: str = "evidence"
FIELD_ACTION: str = "action"
FIELD_STATUS: str = "status"
FIELD_PARAMS: str = "params"


def get_button_status_summary() -> str:
    """获取按钮状态摘要。

    Returns:
        格式化的状态摘要字符串。
    """
    implemented = list_implemented_buttons()
    unimplemented = list_unimplemented_buttons()
    lines = [
        f"按钮总数: {len(BUTTON_MAP)}",
        f"已实现: {len(implemented)}",
        f"未实现: {len(unimplemented)}",
        "",
        "已实现按钮:",
    ]
    for btn in implemented:
        lines.append(f"  - {btn['ui']}: {btn['status']}")
    if unimplemented:
        lines.append("")
        lines.append("未实现按钮:")
        for btn in unimplemented:
            lines.append(f"  - {btn['ui']}: {btn['status']}")
    return "\n".join(lines)


def find_buttons_by_status(status_prefix: str) -> List[Dict[str, Any]]:
    """按状态前缀查找按钮。

    Args:
        status_prefix: 状态前缀（如 "已实现" 或 "未实现"）。

    Returns:
        匹配的按钮列表。
    """
    return [btn for btn in BUTTON_MAP if btn.get("status", "").startswith(status_prefix)]
