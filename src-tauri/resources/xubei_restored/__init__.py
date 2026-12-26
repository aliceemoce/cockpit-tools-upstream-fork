# -*- coding: utf-8 -*-
"""
虚备（CursorXuBei）完整重建 Python 包
========================================

本包是 CursorXuBei（虚备）13.3.6/13.3.7 版本的完整代码重建，
从 Nuitka 编译的 Windows 可执行文件中逆向还原，并重新组织为
可读的面向对象类结构。

包结构：
  - constants: 全局常量定义（服务器地址、密钥、路径、端口等）
  - types: 类型别名和 TypedDict 定义
  - models: 数据模型（dataclass）定义
  - api_crypto: AES-128-CBC 请求体加解密
  - api_sign: HMAC-SHA256 请求签名
  - api_client: 签名加密 HTTP 客户端（所有 API 调用）
  - cursor_injector: Cursor JS 注入/还原引擎
  - seamless_server: 本地无感 HTTP 服务
  - seamless_callbacks: 无感服务回调（自动换号 + 用量查询）
  - switch_flow: 换号流程（写入 Cursor 各存储位置）
  - usage_check: Cursor 用量探测与评估
  - other_features: 对话备份/导入、网络设置管理
  - win_no_console: Windows 控制台隐藏辅助

核心流程：
  1. 启动本地无感服务（seamless_server.serve）
  2. 注入 Cursor JS（cursor_injector.inject）
  3. JS 轮询本地服务获取 token（/api/get-token）
  4. 用量检测触发自动换号（/api/auto-switch）
  5. 换号后写入所有存储位置（switch_flow.apply_account）
  6. JS 应用新 token 到 Cursor store

版本：13.3.6-re
来源：Nuitka 还原 + 旁路明文载荷 + 抓包数据
"""
from __future__ import annotations

from typing import Dict

__version__ = "13.3.6-re"
__author__ = "CursorXuBei Reverse Engineering"

# ─────────────────────────────────────────────
# 公共 API 导出
# ─────────────────────────────────────────────

from .api_client import ApiClient, load_auth, save_auth
from .api_crypto import aes_decrypt, aes_encrypt, decrypt_json, encrypt_json
from .api_sign import compute_sign, sign_headers
from .constants import APP_VERSION, DEFAULT_BASE_URL
from .models import (
    ExtractedAccount,
    IdMapping,
    InjectStatus,
    MachineIdSet,
    SeamlessConfig,
    SeamlessStateData,
    UsageEvaluation,
)
from .seamless_server import serve as serve_seamless
from .switch_flow import apply_account, extract_account_from_switch_response
from .usage_check import check_usage_callback, evaluate_usage, fetch_period_usage
from .other_features import (
    backup_all_chats,
    import_latest_chat,
    reset_session_network,
    restore_session_network,
)
from .prefs import (
    get_auto_reset_machine_id,
    get_send_continue_after_switch,
    load_gui_prefs,
    save_gui_prefs,
)
from .win_no_console import hide_own_console, resolve_pythonw, hidden_popen_kwargs
from .machine_reset import (
    MachineIDResetter,
    reset_machine_ids,
    reset_and_export_switch_ids,
)

__all__ = [
    # 版本
    "__version__",
    # API 客户端
    "ApiClient",
    "load_auth",
    "save_auth",
    # 加密
    "aes_encrypt",
    "aes_decrypt",
    "encrypt_json",
    "decrypt_json",
    # 签名
    "sign_headers",
    "compute_sign",
    # 常量
    "APP_VERSION",
    "DEFAULT_BASE_URL",
    # 模型
    "InjectStatus",
    "ExtractedAccount",
    "SeamlessConfig",
    "SeamlessStateData",
    "UsageEvaluation",
    "MachineIdSet",
    "IdMapping",
    # 服务
    "serve_seamless",
    # 换号
    "apply_account",
    "extract_account_from_switch_response",
    # 用量
    "check_usage_callback",
    "evaluate_usage",
    "fetch_period_usage",
    # 其他功能
    "backup_all_chats",
    "import_latest_chat",
    "reset_session_network",
    "restore_session_network",
    # 偏好
    "load_gui_prefs",
    "save_gui_prefs",
    "get_auto_reset_machine_id",
    "get_send_continue_after_switch",
    # 控制台隐藏
    "hide_own_console",
    "resolve_pythonw",
    "hidden_popen_kwargs",
    # 机器码权威重置
    "MachineIDResetter",
    "reset_machine_ids",
    "reset_and_export_switch_ids",
]


# ─────────────────────────────────────────────
# 便捷函数
# ─────────────────────────────────────────────

def get_version() -> str:
    """获取包版本号。

    Returns:
        版本号字符串。
    """
    return __version__


def get_package_info() -> Dict[str, str]:
    """获取包信息。

    Returns:
        包信息字典。
    """
    return {
        "name": "xubei_restored",
        "version": __version__,
        "author": __author__,
        "description": "CursorXuBei 完整代码重建",
    }


def get_module_summary() -> Dict[str, str]:
    """获取各模块的功能摘要。

    Returns:
        模块名称到功能描述的映射字典。
    """
    return {
        "api_client": "签名加密 HTTP 客户端，负责与 Cursor 服务器通信",
        "api_crypto": "AES-128-CBC 加解密核心，密钥派生",
        "api_sign": "HMAC-SHA256 请求签名与验证",
        "button_map": "UI 按钮映射表，记录已实现/未实现的功能",
        "constants": "全局常量定义（密钥、端口、路径、限制等）",
        "cursor_injector": "Cursor JS 注入/还原引擎",
        "models": "数据模型定义（dataclass）",
        "other_features": "对话备份/导入、网络设置重置/恢复",
        "seamless_callbacks": "无感服务回调处理（审计、换号、用量）",
        "seamless_server": "本地无感 HTTP 服务（ThreadingHTTPServer）",
        "switch_flow": "自动换号流程（ID 生成、文件写入、账号应用）",
        "machine_reset": "MachineIDResetter 权威机器码重置（污染检测/eh_map/回读/系统 GUID）",
        "prefs": "GUI 偏好四开关持久化",
        "gui": "Tk 主界面",
        "types": "类型定义（TypedDict、Protocol、TypeAlias）",
        "usage_check": "用量探测与自动换号触发",
        "win_no_console": "控制台隐藏与 pythonw 切换",
    }


def list_all_public_api() -> list:
    """列出所有公共 API 函数名。

    Returns:
        __all__ 列表的副本。
    """
    return list(__all__)


def check_imports() -> Dict[str, bool]:
    """检查各子模块是否可正常导入。

    Returns:
        模块名到导入状态的映射。
    """
    import importlib
    modules = [
        "api_client", "api_crypto", "api_sign",
        "button_map", "constants", "cursor_injector",
        "models", "other_features", "seamless_callbacks",
        "seamless_server", "switch_flow", "types",
        "usage_check", "win_no_console", "prefs", "gui",
        "machine_reset",
    ]
    result: Dict[str, bool] = {}
    for mod_name in modules:
        try:
            importlib.import_module(f"xubei_restored.{mod_name}")
            result[mod_name] = True
        except ImportError:
            result[mod_name] = False
    return result
