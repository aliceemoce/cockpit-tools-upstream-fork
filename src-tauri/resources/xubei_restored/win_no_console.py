# -*- coding: utf-8 -*-
"""
虚备（CursorXuBei）Windows 控制台隐藏辅助模块
=================================================

本模块提供在 Windows 上隐藏控制台窗口（黑窗）的功能。

使用场景：
  1. GUI 入口启动时隐藏控制台（SW_HIDE / FreeConsole）
  2. 子进程调用时不显示控制台窗口（CREATE_NO_WINDOW）
  3. 从 python.exe 切换到 pythonw.exe（无控制台子系统）

Windows API 调用链：
  - GetConsoleWindow() → 获取控制台窗口句柄
  - ShowWindow(hwnd, SW_HIDE) → 隐藏窗口
  - FreeConsole() → 脱离控制台

子进程隐藏参数：
  - creationflags=CREATE_NO_WINDOW (0x08000000)
  - startupinfo.dwFlags |= STARTF_USESHOWWINDOW
  - startupinfo.wShowWindow = SW_HIDE (0)

来源证据：
  - Nuitka 还原的 win_no_console.py（93 行核心代码）
  - Windows SDK 文档确认常量值
"""
from __future__ import annotations

import logging
import os
import subprocess
import sys
from pathlib import Path
from typing import Any, Dict, List, Tuple, Union

# ─────────────────────────────────────────────
# 模块级日志
# ─────────────────────────────────────────────
logger = logging.getLogger(__name__)

# ─────────────────────────────────────────────
# Windows 常量
# ─────────────────────────────────────────────

#: CREATE_NO_WINDOW — 创建进程时不创建控制台窗口
#: 值: 0x08000000
CREATE_NO_WINDOW: int = getattr(subprocess, "CREATE_NO_WINDOW", 0x08000000)

#: STARTF_USESHOWWINDOW — STARTUPINFO 中 wShowWindow 字段有效
#: 值: 0x00000001
STARTF_USESHOWWINDOW: int = getattr(subprocess, "STARTF_USESHOWWINDOW", 0x00000001)

#: SW_HIDE — 隐藏窗口
#: 值: 0
SW_HIDE: int = 0


# ═════════════════════════════════════════════
# 第一部分：控制台隐藏
# ═════════════════════════════════════════════

def hide_own_console() -> None:
    """立刻隐藏并脱离当前进程的控制台窗口。

    执行两步操作：
      1. ShowWindow(GetConsoleWindow(), SW_HIDE) — 隐藏控制台窗口
      2. FreeConsole() — 脱离控制台（进程不再关联控制台）

    仅在 Windows 平台有效；非 Windows 平台直接返回。

    注意：
      - 调用 FreeConsole 后，stdout/stderr 输出将丢失
      - 如果需要保留输出能力，只调用 ShowWindow 即可
    """
    if sys.platform != "win32":
        return

    # 第一步：隐藏控制台窗口
    try:
        import ctypes
        hwnd = ctypes.windll.kernel32.GetConsoleWindow()
        if hwnd:
            ctypes.windll.user32.ShowWindow(hwnd, SW_HIDE)
    except Exception:
        pass

    # 第二步：脱离控制台
    try:
        import ctypes
        ctypes.windll.kernel32.FreeConsole()
    except Exception:
        pass


# ═════════════════════════════════════════════
# 第二部分：pythonw 解析
# ═════════════════════════════════════════════

def resolve_pythonw(preferred: Union[str, Path, None] = None) -> Path:
    """解析 pythonw.exe 路径（无控制台子系统）。

    pythonw.exe 是 Python 的 Windows 子系统版本，
    运行时不会创建控制台窗口。

    搜索顺序：
      1. 用户指定的 preferred 路径
      2. 当前解释器同目录下的 pythonw.exe

    Args:
        preferred: 用户指定的 pythonw 路径。

    Returns:
        pythonw.exe 路径；找不到则返回当前解释器路径。
    """
    candidates: List[Path] = []

    if preferred:
        candidates.append(Path(preferred))
    candidates.append(Path(sys.executable))

    for base in candidates:
        # 检查本身是否是 pythonw.exe
        if base.name.lower() == "pythonw.exe" and base.is_file():
            return base
        # 检查同目录下的 pythonw.exe
        pyw = base.with_name("pythonw.exe")
        if pyw.is_file():
            return pyw

    return Path(sys.executable)


# ═════════════════════════════════════════════
# 第三部分：子进程隐藏参数
# ═════════════════════════════════════════════

def hidden_popen_kwargs() -> Dict[str, Any]:
    """构建 subprocess.Popen/run 的无可见窗口参数。

    返回的字典可直接展开到 subprocess.Popen() 调用中：
      subprocess.Popen(args, **hidden_popen_kwargs())

    包含：
      - creationflags: CREATE_NO_WINDOW
      - startupinfo: 设置 SW_HIDE（仅 Windows）

    Returns:
        参数字典。
    """
    kwargs: Dict[str, Any] = {"creationflags": CREATE_NO_WINDOW}

    if sys.platform == "win32":
        try:
            si = subprocess.STARTUPINFO()
            si.dwFlags |= STARTF_USESHOWWINDOW
            si.wShowWindow = SW_HIDE
            kwargs["startupinfo"] = si
        except Exception:
            pass

    return kwargs


def check_output_hidden(
    args: Union[List[str], Tuple[str, ...]],
    **kwargs: Any,
) -> Any:
    """subprocess.check_output 的隐藏控制台版本。

    强制使用 CREATE_NO_WINDOW 标志，确保子进程不显示控制台。

    Args:
        args: 命令和参数列表。
        **kwargs: 传递给 subprocess.check_output 的其他参数。

    Returns:
        子进程的标准输出。
    """
    merged = {**hidden_popen_kwargs(), **kwargs}
    merged["creationflags"] = CREATE_NO_WINDOW
    return subprocess.check_output(args, **merged)


def run_hidden(
    args: Union[List[str], Tuple[str, ...]],
    **kwargs: Any,
) -> subprocess.CompletedProcess:
    """subprocess.run 的隐藏控制台版本。

    强制使用 CREATE_NO_WINDOW 标志，确保子进程不显示控制台。

    Args:
        args: 命令和参数列表。
        **kwargs: 传递给 subprocess.run 的其他参数。

    Returns:
        CompletedProcess 实例。
    """
    merged = {**hidden_popen_kwargs(), **kwargs}
    merged["creationflags"] = CREATE_NO_WINDOW
    return subprocess.run(args, **merged)


# ═════════════════════════════════════════════
# 第四部分：pythonw 自动切换
# ═════════════════════════════════════════════

def reexec_as_pythonw_if_needed(argv: Optional[List[str]] = None) -> None:
    """若当前是 python.exe（控制台），则无窗拉起 pythonw 后退出本进程。

    避免从 powershell/cmd 以 python.exe 启动 GUI 时留下可见黑窗。

    环境变量控制：
      - XUBEI_GUI_KEEP_CONSOLE=1: 跳过切换（调试用）
      - XUBEI_GUI_NO_CONSOLE=1: 已经是以无控制台模式启动

    Args:
        argv: 传递给 pythonw 的参数列表，None 则使用 sys.argv。

    Raises:
        SystemExit: 成功启动 pythonw 后退出当前进程（exit code 0）。
    """
    # 仅在 Windows 上执行
    if sys.platform != "win32":
        return

    # 环境变量检查
    if os.environ.get("XUBEI_GUI_KEEP_CONSOLE") == "1":
        return  # 调试模式：保留控制台
    if os.environ.get("XUBEI_GUI_NO_CONSOLE") == "1":
        return  # 已经是无控制台模式

    # 检查当前解释器
    exe = Path(sys.executable)
    if exe.name.lower() != "python.exe":
        return  # 已经是 pythonw 或其他解释器

    # 查找 pythonw.exe
    pyw = exe.with_name("pythonw.exe")
    if not pyw.is_file():
        return  # 找不到 pythonw

    # 构建环境变量（防止递归）
    env = os.environ.copy()
    env["XUBEI_GUI_NO_CONSOLE"] = "1"

    # 启动 pythonw
    args = list(argv if argv is not None else sys.argv)
    subprocess.Popen(
        [str(pyw), *args],
        cwd=os.getcwd(),
        env=env,
        close_fds=True,
        **hidden_popen_kwargs(),
    )

    # 退出当前进程
    raise SystemExit(0)


# ═════════════════════════════════════════════
# 第五部分：辅助函数
# ═════════════════════════════════════════════

def is_pythonw() -> bool:
    """检查当前是否以 pythonw.exe 运行（无控制台）。

    Returns:
        True 表示当前以 pythonw 运行。
    """
    return Path(sys.executable).name.lower() == "pythonw.exe"


def ensure_no_console() -> None:
    """确保当前进程没有可见的控制台窗口。

    如果当前是 python.exe，尝试切换到 pythonw.exe。
    如果已经是 pythonw.exe，直接返回。
    如果无法切换，隐藏当前控制台。
    """
    if is_pythonw():
        return

    # 尝试切换到 pythonw
    try:
        reexec_as_pythonw_if_needed()
    except SystemExit:
        raise

    # 如果切换失败，至少隐藏控制台
    hide_own_console()


# ═════════════════════════════════════════════
# 第六部分：控制台状态查询
# ═════════════════════════════════════════════

def get_console_info() -> Dict[str, Any]:
    """获取当前控制台状态信息。

    Returns:
        控制台信息字典：
        - is_pythonw: 是否以 pythonw 运行
        - platform: 平台名称
        - executable: 当前解释器路径
        - has_console: 是否有控制台
    """
    is_pyw = is_pythonw()
    return {
        "is_pythonw": is_pyw,
        "platform": sys.platform,
        "executable": sys.executable,
        "has_console": not is_pyw and sys.platform == "win32",
    }


def can_hide_console() -> bool:
    """检查是否可以隐藏控制台。

    Returns:
        True 表示可以隐藏（Windows 平台）。
    """
    return sys.platform == "win32"


def get_pythonw_candidates() -> List[Path]:
    """获取可能的 pythonw.exe 路径列表。

    Returns:
        候选路径列表。
    """
    candidates: List[Path] = []
    exe = Path(sys.executable)
    
    # 当前解释器同目录
    candidates.append(exe.with_name("pythonw.exe"))
    
    # Python 安装目录
    if sys.prefix:
        prefix = Path(sys.prefix)
        candidates.append(prefix / "pythonw.exe")
    
    # PATH 中的 pythonw
    import shutil
    pyw_in_path = shutil.which("pythonw")
    if pyw_in_path:
        candidates.append(Path(pyw_in_path))
    
    # 去重并过滤存在的文件
    seen = set()
    result = []
    for p in candidates:
        if p not in seen and p.is_file():
            seen.add(p)
            result.append(p)
    
    return result


# ═════════════════════════════════════════════
# 第七部分：常量与配置
# ═════════════════════════════════════════════

#: Windows 子系统常量
WINDOWS_SUBSYSTEM_CONSOLE: str = "console"
WINDOWS_SUBSYSTEM_WINDOWS: str = "windows"

#: 解释器名称
PYTHON_EXE: str = "python.exe"
PYTHONW_EXE: str = "pythonw.exe"

#: 环境变量默认值
ENV_DEFAULT_KEEP_CONSOLE: str = "0"
ENV_DEFAULT_NO_CONSOLE: str = "0"


def get_interpreter_info() -> Dict[str, Any]:
    """获取当前解释器信息。

    Returns:
        解释器信息字典。
    """
    exe = Path(sys.executable)
    return {
        "path": str(exe),
        "name": exe.name,
        "is_pythonw": exe.name.lower() == PYTHONW_EXE,
        "has_console": exe.name.lower() == PYTHON_EXE,
        "platform": sys.platform,
        "version": sys.version,
    }


def can_switch_to_pythonw() -> bool:
    """检查是否可以切换到 pythonw。

    Returns:
        True 表示可以切换。
    """
    if sys.platform != "win32":
        return False
    if is_pythonw():
        return False
    pyw = resolve_pythonw()
    return pyw.is_file() and pyw.name.lower() == PYTHONW_EXE


def get_hidden_process_kwargs() -> Dict[str, Any]:
    """获取创建隐藏进程的完整参数。

    Returns:
        参数字典，可直接展开到 subprocess.Popen。
    """
    kwargs = hidden_popen_kwargs()
    kwargs["creationflags"] = CREATE_NO_WINDOW
    kwargs["close_fds"] = True
    return kwargs
