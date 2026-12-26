# -*- coding: utf-8 -*-
"""
虚备（CursorXuBei）Cursor JS 注入/还原引擎
===============================================

本模块实现对 Cursor 编辑器安装目录中关键 JS 文件的注入与还原操作。

注入目标文件（Basic 模式）：
  1. workbench.desktop.main.js — 主工作台文件
     - i0: 关闭 _showNotification 完整性弹窗
     - i1: store 绑定 + toast 通知系统
     - i2: CursorSeamless 轮询（自动换号核心）
     - wxCsum: x-cursor-checksum 从 store 读 machineId
  2. extensionHostProcess.js — 扩展宿主进程
     - 文件头注入指纹 hook（/*wxEhS*//*wxv=*//*wxEhE*/）
  3. out/main.js — 主进程入口
     - getMachineId / getMacMachineId 动态读 storage.json
  4. alwaysLocalSingletonMain.js（Util）— 可选
     - 本机 Cursor 无此文件则跳过

安全机制：
  - 注入前自动创建 .bak 备份
  - Cursor 运行时拒绝热改安装目录（防止弄挂窗口）
  - 还原时优先使用 .bak 备份，无备份则按标记剥离

来源证据：
  - Nuitka 还原的 cursor_injector.py（453 行核心代码）
  - 本机已注入 Cursor 3.5.33 + .bak 对照
  - 旁路明文载荷文件（payloads/ 目录）
"""
from __future__ import annotations

import json
import logging
import os
import re
import shutil
import subprocess
import time
from dataclasses import dataclass, field
from pathlib import Path
from typing import Any, Dict, List, Optional, Tuple

from .constants import (
    ANCHOR_I1,
    CHECKSUM_CLEAN,
    I0_CLEAN,
    I0_INJECTED,
    INJECT_PAYLOAD_VERSION,
    INSTALL_PREF_PATH,
    LIVE_WRITE_REFUSED_MSG,
    MAIN_MAC_CLEAN,
    MAIN_MID_CLEAN,
)
from .models import InjectStatus

# ─────────────────────────────────────────────
# 模块级配置
# ─────────────────────────────────────────────
logger = logging.getLogger(__name__)

#: 注入载荷版本号
WXV: str = INJECT_PAYLOAD_VERSION

#: 载荷文件目录
PAYLOAD_DIR: Path = Path(__file__).resolve().parent / "payloads"


# ═════════════════════════════════════════════
# 第一部分：Cursor 安装发现
# ═════════════════════════════════════════════

def find_cursor_installs() -> List[Path]:
    """在本机搜索所有 Cursor 安装目录。

    搜索位置：
      1. %LOCALAPPDATA%/Programs/cursor 或 Cursor
      2. %LOCALAPPDATA%/Programs/ 下以 cursor 开头的版本化目录
      3. %ProgramFiles%/Cursor

    Returns:
        找到的安装路径列表，按优先级排序（LocalAppData 优先）。
    """
    candidates: List[Path] = []
    local = Path(os.environ.get("LOCALAPPDATA", "")) / "Programs"

    # 标准安装路径
    for name in ("cursor", "Cursor"):
        p = local / name
        if (p / "Cursor.exe").exists() or (p / "resources" / "app").exists():
            candidates.append(p)

    # 版本化目录（如 cursor-3.5.38）
    if local.exists():
        for p in local.iterdir():
            if p.is_dir() and p.name.lower().startswith("cursor") and p not in candidates:
                if (p / "resources" / "app").exists():
                    candidates.append(p)

    # Program Files 路径
    pf = Path(os.environ.get("ProgramFiles", r"C:\Program Files")) / "Cursor"
    if (pf / "resources" / "app").exists() and pf not in candidates:
        candidates.append(pf)

    # 排序：LocalAppData 优先
    candidates.sort(key=lambda x: (0 if "AppData\\Local" in str(x) else 1, str(x)))
    return candidates


def load_preferred_install() -> Optional[Path]:
    """读取用户偏好的 Cursor 安装路径。

    从 cursor_install.json 读取上次选择的安装路径。

    Returns:
        安装路径；不存在或无效时返回 None。
    """
    p = INSTALL_PREF_PATH
    if not p.exists():
        return None
    try:
        d = json.loads(p.read_text(encoding="utf-8"))
        raw = d.get("install") or d.get("path") or ""
        if raw:
            cand = Path(str(raw))
            if cand.exists():
                return cand
    except Exception:
        return None
    return None


def save_preferred_install(install: Path) -> None:
    """保存用户偏好的 Cursor 安装路径。

    Args:
        install: 安装目录路径。
    """
    INSTALL_PREF_PATH.parent.mkdir(parents=True, exist_ok=True)
    INSTALL_PREF_PATH.write_text(
        json.dumps(
            {"install": str(install), "saved_at": time.time()},
            ensure_ascii=False,
            indent=2,
        ),
        encoding="utf-8",
    )


def pick_install(prefer: Optional[Path] = None) -> Optional[Path]:
    """选择要操作的 Cursor 安装目录。

    优先级：显式指定 > 偏好记录 > 自动发现（第一个）

    Args:
        prefer: 显式指定的安装路径。

    Returns:
        选中的安装路径；未找到时返回 None。
    """
    if prefer and prefer.exists():
        return prefer
    pref = load_preferred_install()
    if pref and pref.exists():
        return pref
    installs = find_cursor_installs()
    return installs[0] if installs else None


# ═════════════════════════════════════════════
# 第二部分：路径解析
# ═════════════════════════════════════════════

def _app_root(install: Path) -> Path:
    """获取 Cursor 应用资源根目录。"""
    return install / "resources" / "app"


def resolve_paths(install: Path) -> Dict[str, Optional[Path]]:
    """解析 Cursor 安装中所有关键 JS 文件路径。

    Args:
        install: Cursor 安装根目录。

    Returns:
        文件路径字典：
        - workbench: workbench.desktop.main.js
        - exthost: extensionHostProcess.js
        - main: out/main.js
        - util: alwaysLocalSingletonMain.js（可选）
        - package: package.json
    """
    app = _app_root(install)
    wb = app / "out" / "vs" / "workbench" / "workbench.desktop.main.js"
    eh = app / "out" / "vs" / "workbench" / "api" / "node" / "extensionHostProcess.js"
    main = app / "out" / "main.js"

    # Util 文件（可选，通过 glob 搜索）
    util: Optional[Path] = None
    hits = list(app.glob("**/alwaysLocalSingletonMain.js"))
    if hits:
        util = hits[0]

    return {
        "workbench": wb if wb.exists() else None,
        "exthost": eh if eh.exists() else None,
        "main": main if main.exists() else None,
        "util": util,
        "package": app / "package.json",
    }


def _read_version(pkg: Optional[Path]) -> Optional[str]:
    """从 package.json 读取 Cursor 版本号。"""
    if not pkg or not pkg.exists():
        return None
    try:
        return json.loads(pkg.read_text(encoding="utf-8")).get("version")
    except Exception:
        return None


# ═════════════════════════════════════════════
# 第三部分：状态检测
# ═════════════════════════════════════════════

def _read(p: Path) -> str:
    """读取文件文本内容（忽略编码错误）。"""
    return p.read_text(encoding="utf-8", errors="ignore")


def _write(p: Path, text: str) -> None:
    """写入文件文本内容（保持原始换行符）。"""
    p.write_text(text, encoding="utf-8", newline="")


def _payload(name: str) -> str:
    """读取载荷文件内容。

    Args:
        name: 载荷文件名。

    Returns:
        载荷文件文本内容。

    Raises:
        FileNotFoundError: 载荷文件不存在。
    """
    p = PAYLOAD_DIR / name
    if not p.exists():
        raise FileNotFoundError(f"missing payload: {p}")
    return p.read_text(encoding="utf-8")


def detect_status(install: Optional[Path] = None) -> InjectStatus:
    """检测 Cursor 注入状态。

    扫描所有关键文件中的注入标记，判断当前注入状态。

    Args:
        install: 指定安装路径，None 则自动选择。

    Returns:
        InjectStatus 对象，包含所有检测标记。
    """
    inst = pick_install(install)
    if not inst:
        return InjectStatus(None, None, None, None, None, None, notes=["未找到 Cursor 安装"])

    paths = resolve_paths(inst)
    flags: Dict[str, bool] = {}
    wxv: Optional[str] = None
    notes: List[str] = []

    # 检测 workbench
    wb = paths["workbench"]
    if wb:
        t = _read(wb)
        flags["workbench_i0"] = "/*i0*/" in t
        flags["workbench_i1"] = "/*i1s*/" in t and "/*i1e*/" in t
        flags["workbench_i2"] = "/*i2s*/" in t and "/*i2e*/" in t
        flags["workbench_csum"] = "/*wxCsum*/" in t
        flags["workbench_i3"] = "/*i3s*/" in t and "/*i3e*/" in t
        flags["workbench_wx_anthropic"] = "/*wxAnthropicPatch*/" in t
        flags["workbench_wx_pure"] = "/*wxPure*/" in t
        flags["workbench_wx_tab"] = "/*wxTab*/" in t
        m = re.search(r"/\*wxv=([^*]+)\*/", t)
        if m:
            wxv = m.group(1)
        flags["workbench_bak"] = Path(str(wb) + ".bak").exists()
    else:
        notes.append("缺少 workbench.desktop.main.js")

    # 检测 exthost
    eh = paths["exthost"]
    if eh:
        t = _read(eh)
        flags["exthost"] = "/*wxEhS*/" in t and (
            "_wxM=await" in t or "wx_token.txt" in t
        )
        flags["exthost_wx_extv"] = "/*wxExtV*/" in t
        flags["exthost_wx_fetch"] = (
            "/*wxFetchIntercept*/" in t
            and "/*wxFetchInterceptEnd*/" in t
            and "_wxTM" in t
        )
        flags["exthost_bak"] = Path(str(eh) + ".bak").exists()
        if not wxv:
            m = re.search(r"/\*wxv=([^*]+)\*/", t)
            if m:
                wxv = m.group(1)
    else:
        notes.append("缺少 extensionHostProcess.js")

    # 检测 main.js
    main = paths["main"]
    if main:
        t = _read(main)
        flags["main_dynamic"] = "global.__cs_mid" in t
        flags["main_bak"] = Path(str(main) + ".bak").exists()
    else:
        notes.append("缺少 out/main.js")

    # 检测 Util
    util = paths["util"]
    if util:
        t = _read(util)
        flags["util"] = "wx_token" in t or "/*wxUtil" in t
        flags["util_bak"] = Path(str(util) + ".bak").exists()
    else:
        flags["util"] = False
        notes.append("本机无 alwaysLocalSingletonMain.js（跳过 Util）")

    return InjectStatus(
        install=inst,
        version=_read_version(paths["package"]),
        workbench=wb,
        exthost=eh,
        main_js=main,
        util_js=util,
        flags=flags,
        wxv=wxv,
        notes=notes,
    )


def status_dict(install: Optional[Path] = None) -> Dict[str, Any]:
    """检测注入状态并返回字典格式。

    Args:
        install: 指定安装路径。

    Returns:
        状态字典（可 JSON 序列化）。
    """
    st = detect_status(install)
    return st.to_dict()


# ═════════════════════════════════════════════
# 第四部分：进程检测与安全保护
# ═════════════════════════════════════════════

def is_cursor_running() -> bool:
    """检测本机是否有 Cursor.exe 进程在运行。

    使用 tasklist 命令查询，不杀进程。
    检测失败时保守视为在跑（避免误写安装目录）。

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
        # 检测失败时保守视为在跑
        return True


def kill_cursor(force: bool = True) -> List[str]:
    """已废弃：恒为空操作。

    本函数不杀进程。用户纠正（2026-08-04）：原版前端没有
    「运行中先关」通用逻辑；只有第 1 次注入会关掉程序。
    重建不得用本函数 taskkill。

    Args:
        force: 忽略此参数。

    Returns:
        空列表。
    """
    del force
    return []


def _refuse_live_write(allow_live_write: bool) -> Optional[Dict[str, Any]]:
    """检查是否应拒绝在 Cursor 运行时写盘。

    Args:
        allow_live_write: 调用方是否显式允许直播写盘。

    Returns:
        如果应拒绝 → 返回错误字典；否则返回 None（可继续）。
    """
    if allow_live_write:
        return None
    if not is_cursor_running():
        return None
    return {
        "ok": False,
        "error": LIVE_WRITE_REFUSED_MSG,
        "cursor_running": True,
        "allow_live_write": False,
        "wrote": False,
    }


# ═════════════════════════════════════════════
# 第五部分：备份与载荷构建
# ═════════════════════════════════════════════

def _backup(path: Path) -> Path:
    """创建文件备份（.bak），如果备份已存在则跳过。

    Args:
        path: 要备份的文件路径。

    Returns:
        备份文件路径。
    """
    bak = Path(str(path) + ".bak")
    if not bak.exists():
        shutil.copy2(path, bak)
    return bak


def _i2_block(wxv: str) -> str:
    """构建 i2 注入块（CursorSeamless 轮询代码）。

    从载荷文件读取内容，包裹在 /*i2s*//*wxv=...*/ ... /*i2e*/ 标记中。

    Args:
        wxv: 载荷版本号。

    Returns:
        完整的 i2 注入块字符串。
    """
    body = _payload("_inject_payloads_318_body.txt")
    if not body.rstrip().endswith("/*i2e*/"):
        body = body.rstrip() + "/*i2e*/"
    return f"/*i2s*//*wxv={wxv}*/" + body


def _i1_block() -> str:
    """构建 i1 注入块（store 绑定 + toast 通知）。

    Returns:
        完整的 i1 注入块字符串。
    """
    return _payload("i1_block.js")


def _exthost_block(wxv: str) -> str:
    """构建 ExtHost 注入块（指纹 hook）。

    Args:
        wxv: 载荷版本号。

    Returns:
        完整的 ExtHost 注入块字符串。
    """
    body = _payload("_exthost_hook_318_body.txt")
    return f"/*wxEhS*//*wxv={wxv}*/" + body + "/*wxEhE*/"


def _checksum_injected() -> str:
    """获取 checksum 注入版本的代码。

    Returns:
        checksum 注入版 JS 代码。
    """
    return _payload("checksum_injected.js")


def _load_pro_patches() -> Dict[str, Any]:
    """加载从 CursorXuBei-v14.3.5.exe 字符串表抠出的 Pro 补丁表。

    Returns:
        `_pro_patches.json` 解析结果。

    Raises:
        FileNotFoundError: 缺补丁表或 i3 会员强化载荷。
        RuntimeError: 补丁表结构不完整。
    """
    path = PAYLOAD_DIR / "_pro_patches.json"
    if not path.exists():
        raise FileNotFoundError(f"missing Pro patch table: {path}")
    data = json.loads(path.read_text(encoding="utf-8"))
    wb = data.get("workbench") or {}
    inserts = wb.get("insert_blocks") or []
    if not inserts:
        raise RuntimeError("Pro patch table missing workbench.insert_blocks")
    for block in inserts:
        fname = block.get("file")
        if not fname or not (PAYLOAD_DIR / fname).exists():
            raise FileNotFoundError(f"missing Pro payload: {PAYLOAD_DIR / (fname or '?')}")
    return data


def _apply_regex_patches(
    text: str,
    patches: List[Dict[str, Any]],
    logs: List[str],
    *,
    label: str,
) -> str:
    """按补丁表对文本做正则替换（已有 marker 则跳过）。"""
    for p in patches:
        marker = p.get("marker") or ""
        pid = p.get("id") or "?"
        if marker and marker in text:
            logs.append(f"{label} Pro {pid}: 已有 {marker}，跳过")
            continue
        pattern = p.get("pattern") or ""
        repl = p.get("replace") or ""
        if not pattern:
            continue
        new_text, n = re.subn(pattern, repl, text, count=1, flags=re.S)
        if n:
            text = new_text
            logs.append(f"{label} Pro {pid}: 已打 {marker or 'regex'}")
        else:
            logs.append(f"{label} Pro {pid}: 锚点未命中（Cursor 版本可能不兼容）")
    return text


def _inject_pro_workbench(text: str) -> Tuple[str, List[str]]:
    """对 workbench 施加 Pro 超集（i3 会员强化 + Anthropic + isPure/tab）。

    载荷来源：`payloads/_pro_patches.json` + `i3_membership.js`
    （从 CursorXuBei-v14.3.5.exe 字符串表抠出，非空 stub）。
    """
    logs: List[str] = []
    table = _load_pro_patches()
    wb = table.get("workbench") or {}

    for block in wb.get("insert_blocks") or []:
        start = block.get("marker_start") or ""
        end = block.get("marker_end") or ""
        if start and start in text and end and end in text:
            logs.append(f"workbench Pro {block.get('id')}: 已有 {start}，跳过")
            continue
        body = _payload(block["file"])
        after = block.get("after_marker") or "/*i2e*/"
        if after in text:
            text = text.replace(after, after + body, 1)
            logs.append(f"workbench Pro {block.get('id')}: 已插入 {start}")
        else:
            # Basic 未打 i2 时仍追加到文末前的安全位置：文件尾
            text = text + body
            logs.append(f"workbench Pro {block.get('id')}: 无 {after}，已追加文末")

    for lit in wb.get("literal_replaces") or []:
        marker = lit.get("marker") or ""
        pid = lit.get("id") or "?"
        if marker and marker in text:
            logs.append(f"workbench Pro {pid}: 已有 {marker}，跳过")
            continue
        search = lit.get("search") or ""
        repl = lit.get("replace") or ""
        if search and search in text:
            text = text.replace(search, repl, 1)
            logs.append(f"workbench Pro {pid}: 已打 {marker}")
        else:
            logs.append(f"workbench Pro {pid}: 原文锚点未命中（版本差分）")

    text = _apply_regex_patches(
        text, list(wb.get("regex_replaces") or []), logs, label="workbench"
    )
    return text, logs


def _inject_pro_exthost(text: str) -> Tuple[str, List[str]]:
    """对 exthost 施加 Pro：完整 _wx* 拦截块 + ext_verify 绕过。

    域名/主机改写机制（14.3.5 exe 实证）：
      - 注入 `/*wxFetchIntercept*/…/*wxFetchInterceptEnd*/`（`i_pro_exthost_wx.js`）
      - 运行时读 `%APPDATA%/Cursor/wx_eh_map.json` 的 mappings 做 `_wxSR`/`_wxBR`
      - exe 内**没有**「agent 域名→中继」硬编码成对字符串；禁止空 stub 冒充
    """
    logs: List[str] = []
    table = _load_pro_patches()
    eh = table.get("exthost") or {}

    # Pro 完整 _wx* 块（含 _wxTM / H1 补丁；升级 Basic 短体）
    if "/*wxFetchIntercept*/" in text and "/*wxFetchInterceptEnd*/" in text:
        logs.append("exthost Pro wx_fetch_intercept: 已有标记，跳过")
    else:
        body = _payload("i_pro_exthost_wx.js")
        if "/*wxEhS*/" in text and "/*wxEhE*/" in text:
            m = re.search(r"/\*wxEhS\*/.*?/\*wxEhE\*/", text, flags=re.S)
            if m:
                wxv_m = re.search(r"/\*wxv=([^*]+)\*/", m.group(0))
                wxv = wxv_m.group(1) if wxv_m else WXV
                repl = f"/*wxEhS*//*wxv={wxv}*/" + body + "/*wxEhE*/"
                text = text[: m.start()] + repl + text[m.end() :]
                logs.append("exthost Pro wx_fetch_intercept: 已升级 wxEh 块")
            else:
                text = body + text
                logs.append("exthost Pro wx_fetch_intercept: 无匹配块，已前置")
        else:
            text = body + text
            logs.append("exthost Pro wx_fetch_intercept: 已前置完整块")

    text = _apply_regex_patches(
        text, list(eh.get("regex_replaces") or []), logs, label="exthost"
    )
    return text, logs


def _pro_markers_ok(workbench_text: str, exthost_text: str) -> Tuple[bool, List[str]]:
    """Pro 是否落到可核对标记（禁止无标记宣称成功）。"""
    missing: List[str] = []
    if "/*i3s*/" not in workbench_text or "/*i3e*/" not in workbench_text:
        missing.append("i3_membership")
    integrity = (
        "/*wxPure*/" in workbench_text
        or "/*wxTab*/" in workbench_text
        or "/*wxExtV*/" in exthost_text
        or "/*wxExtV*/" in workbench_text
    )
    anthropic = "/*wxAnthropicPatch*/" in workbench_text
    fetch_ok = (
        "/*wxFetchIntercept*/" in exthost_text
        and "/*wxFetchInterceptEnd*/" in exthost_text
        and "_wxTM" in exthost_text
        and "__wxH1P" in exthost_text
    )
    if not integrity:
        missing.append("integrity_bypass(wxPure|wxTab|wxExtV)")
    if not anthropic:
        missing.append("wxAnthropicPatch")
    if not fetch_ok:
        missing.append("wxFetchIntercept(_wxTM|H1)")
    return (len(missing) == 0), missing


# ═════════════════════════════════════════════
# 第六部分：注入/还原逻辑
# ═════════════════════════════════════════════

def _strip_workbench(text: str) -> str:
    """无 .bak 时按标记粗还原 workbench。

    移除 i0/i1/i2/i3 注入块，还原 checksum；尽量剥 Pro 标记块。

    Args:
        text: workbench 文件当前内容。

    Returns:
        还原后的文本。
    """
    # 还原 i0
    text = text.replace(I0_INJECTED, I0_CLEAN)
    # 移除 i1 块
    text = re.sub(r"/\*i1s\*/.*?/\*i1e\*/", "", text, flags=re.S)
    # 移除 i2 块
    text = re.sub(r"/\*i2s\*/.*?/\*i2e\*/", "", text, flags=re.S)
    # 移除 i3 Pro 会员强化
    text = re.sub(r"/\*i3s\*/.*?/\*i3e\*/", "", text, flags=re.S)
    # Anthropic / isPure / tab / ext 完整还原依赖 .bak；此处不臆造原文
    # 还原 checksum
    inj = _checksum_injected()
    if inj in text:
        text = text.replace(inj, CHECKSUM_CLEAN)
    else:
        text = re.sub(
            r'header\.set\("x-cursor-checksum",\(function\(_e,_t,_b\).*?\)\(e,t,q\)\)/\*wxCsum\*/',
            CHECKSUM_CLEAN,
            text,
            flags=re.S,
        )
    return text


def _strip_exthost(text: str) -> str:
    """按标记剥离 exthost 注入。

    移除 /*wxEhS*/ ... /*wxEhE*/，以及独立的 /*wxFetchIntercept*/ 块。

    Args:
        text: exthost 文件当前内容。

    Returns:
        剥离注入代码后的文本。
    """
    text = re.sub(r"/\*wxEhS\*/.*?/\*wxEhE\*/", "", text, flags=re.S)
    text = re.sub(
        r"/\*wxFetchIntercept\*/.*?/\*wxFetchInterceptEnd\*/",
        "",
        text,
        flags=re.S,
    )
    return text


def _inject_workbench(text: str, wxv: str) -> Tuple[str, List[str]]:
    """执行 workbench 注入。

    注入步骤：
      1. i0: 关闭 _showNotification 弹窗
      2. i1: 在 database.getItems 锚点后插入 store 绑定 + toast
      3. i2: 插入 CursorSeamless 轮询代码
      4. wxCsum: 替换 checksum 为从 store 读 machineId 的版本

    如果已注入，仅刷新 wxv 版本号。

    Args:
        text: workbench 文件当前内容。
        wxv: 载荷版本号。

    Returns:
        (修改后的文本, 操作日志列表)

    Raises:
        RuntimeError: 如果找不到注入锚点（版本不兼容）。
    """
    logs: List[str] = []

    # 已注入 → 仅刷新 wxv
    if "/*i1s*/" in text and "/*i2s*/" in text and "/*i0*/" in text and "/*wxCsum*/" in text:
        text2 = re.sub(r"/\*wxv=[^*]+\*/", f"/*wxv={wxv}*/", text, count=2)
        logs.append("workbench 已注入，仅刷新 wxv")
        return text2, logs

    # 验证锚点存在
    if ANCHOR_I1 not in text:
        raise RuntimeError("未找到注入点 i1 锚点（database.getItems），Cursor 版本可能不兼容")
    if CHECKSUM_CLEAN not in text and "/*wxCsum*/" not in text:
        raise RuntimeError("未找到注入点 checksum 原文，Cursor 版本可能不兼容")
    if I0_CLEAN not in text and "/*i0*/" not in text:
        raise RuntimeError("未找到注入点 i0（_showNotification），Cursor 版本可能不兼容")

    # i0: 关闭弹窗
    if "/*i0*/" not in text:
        text = text.replace(I0_CLEAN, I0_INJECTED, 1)
        logs.append("已打 i0")

    # i1 + i2: 插入 store 绑定和轮询
    if "/*i1s*/" not in text:
        block = _i1_block() + _i2_block(wxv)
        text = text.replace(ANCHOR_I1, ANCHOR_I1 + block, 1)
        logs.append("已打 i1+i2")
    elif "/*i2s*/" not in text:
        text = text.replace("/*i1e*/", "/*i1e*/" + _i2_block(wxv), 1)
        logs.append("已补 i2")

    # wxCsum: 替换 checksum
    if "/*wxCsum*/" not in text:
        text = text.replace(CHECKSUM_CLEAN, _checksum_injected() + "/*wxCsum*/", 1)
        logs.append("已打 wxCsum")

    return text, logs


def _inject_exthost(text: str, wxv: str) -> Tuple[str, List[str]]:
    """执行 exthost 注入。

    在文件头部插入指纹 hook 代码块。
    如果已注入，仅刷新 wxv 版本号。

    Args:
        text: exthost 文件当前内容。
        wxv: 载荷版本号。

    Returns:
        (修改后的文本, 操作日志列表)
    """
    if "/*wxEhS*/" in text:
        text2 = re.sub(r"/\*wxv=[^*]+\*/", f"/*wxv={wxv}*/", text, count=1)
        return text2, ["exthost 已注入，仅刷新 wxv"]
    return _exthost_block(wxv) + text, ["已打 exthost 头钩"]


def _inject_main(text: str) -> Tuple[str, List[str]]:
    """执行 main.js 注入。

    替换 getMachineId / getMacMachineId 为动态读 storage.json 的版本。

    Args:
        text: main.js 文件当前内容。

    Returns:
        (修改后的文本, 操作日志列表)

    Raises:
        RuntimeError: 如果找不到原始函数（版本不兼容）。
    """
    logs: List[str] = []
    if "global.__cs_mid" in text:
        return text, ["main.js 已动态 patch"]

    mid = _payload("main_getMachineId.js")
    mac = _payload("main_getMacMachineId.js")

    if MAIN_MID_CLEAN not in text:
        raise RuntimeError("main.js 未找到原始 getMachineId，版本可能不兼容")
    if MAIN_MAC_CLEAN not in text:
        raise RuntimeError("main.js 未找到原始 getMacMachineId，版本可能不兼容")

    text = text.replace(MAIN_MID_CLEAN, mid, 1)
    text = text.replace(MAIN_MAC_CLEAN, mac, 1)
    logs.append("已打 main.js getMachineId/getMacMachineId")
    return text, logs


# ═════════════════════════════════════════════
# 第七部分：公共入口函数
# ═════════════════════════════════════════════

def inject(
    install: Optional[Path] = None,
    *,
    wxv: str = WXV,
    kill: bool = False,
    pro: bool = False,
    allow_live_write: bool = False,
) -> Dict[str, Any]:
    """执行 Basic 注入；pro=True 时再打 Pro 超集。

    Pro 载荷来自 `payloads/_pro_patches.json` + `i3_membership.js`
    （CursorXuBei-v14.3.5.exe 字符串表抠出）。缺表/缺文件硬失败；
    写盘后若 Pro 标记不全 → ok=false（禁止假成功）。

    安全机制：
      - 不结束任何进程（kill 参数忽略）
      - 默认若 Cursor.exe 在跑则拒绝写盘
      - 注入前自动创建 .bak 备份

    Args:
        install: Cursor 安装路径，None 则自动选择。
        wxv: 载荷版本号。
        kill: 忽略（不杀进程）。
        pro: 是否在 Basic 之上执行 Pro 超集。
        allow_live_write: 是否允许 Cursor 运行时写盘。

    Returns:
        注入结果字典。
    """
    if pro:
        # 缺明文表则硬失败（禁止空 stub）
        _load_pro_patches()
    del kill

    # 安全检查
    refused = _refuse_live_write(allow_live_write)
    if refused is not None:
        return refused

    # 检测当前状态
    st0 = detect_status(install)
    if not st0.install:
        return {"ok": False, "error": "未找到 Cursor 安装", "status": st0.to_dict()}

    paths = resolve_paths(st0.install)
    results: Dict[str, Any] = {
        "ok": True,
        "install": str(st0.install),
        "killed": [],
        "steps": [],
        "wxv": wxv,
        "pro": pro,
    }

    # 注入 workbench
    wb = paths["workbench"]
    assert wb is not None
    _backup(wb)
    wb_text, logs = _inject_workbench(_read(wb), wxv)
    results["steps"].extend(logs)
    if pro:
        wb_text, plogs = _inject_pro_workbench(wb_text)
        results["steps"].extend(plogs)
    _write(wb, wb_text)

    # 注入 exthost
    eh = paths["exthost"]
    assert eh is not None
    _backup(eh)
    eh_text, logs = _inject_exthost(_read(eh), wxv)
    results["steps"].extend(logs)
    if pro:
        eh_text, plogs = _inject_pro_exthost(eh_text)
        results["steps"].extend(plogs)
    _write(eh, eh_text)

    # 注入 main.js
    main = paths["main"]
    assert main is not None
    _backup(main)
    text, logs = _inject_main(_read(main))
    _write(main, text)
    results["steps"].extend(logs)

    # Util 处理
    if paths["util"]:
        results["steps"].append(f"Util 存在但本重建未自动注入: {paths['util']}")
    else:
        results["steps"].append("跳过 Util（文件不存在）")

    # 验证注入结果
    st1 = detect_status(st0.install)
    results["basic_ok"] = st1.basic_ok
    results["flags"] = st1.flags
    if pro:
        pro_ok, missing = _pro_markers_ok(wb_text, eh_text)
        results["pro_ok"] = pro_ok
        results["pro_missing"] = missing
        results["ok"] = bool(st1.basic_ok and pro_ok)
        if not pro_ok:
            results["error"] = (
                "Pro 注入后标记不全（Cursor 版本差分或锚点未命中）: "
                + ",".join(missing)
            )
        elif not st1.basic_ok:
            results["error"] = "注入后 Basic 状态检查未全绿"
    else:
        results["pro_ok"] = False
        results["ok"] = st1.basic_ok
        if not st1.basic_ok:
            results["error"] = "注入后状态检查未全绿"
    return results


def restore(
    install: Optional[Path] = None,
    *,
    kill: bool = False,
    allow_live_write: bool = False,
) -> Dict[str, Any]:
    """还原注入。

    优先使用 .bak 备份还原；无备份时按标记剥离。
    不结束任何进程。

    Args:
        install: Cursor 安装路径，None 则自动选择。
        kill: 忽略（不杀进程）。
        allow_live_write: 是否允许 Cursor 运行时写盘。

    Returns:
        还原结果字典。
    """
    del kill

    # 安全检查
    refused = _refuse_live_write(allow_live_write)
    if refused is not None:
        return refused

    st0 = detect_status(install)
    if not st0.install:
        return {"ok": False, "error": "未找到 Cursor 安装"}

    paths = resolve_paths(st0.install)
    steps: List[str] = []
    mapping = {
        "workbench": paths["workbench"],
        "exthost": paths["exthost"],
        "main": paths["main"],
        "util": paths["util"],
    }
    any_work = False

    for label, p in mapping.items():
        if not p or not p.exists():
            continue
        bak = Path(str(p) + ".bak")
        if bak.exists():
            # 优先从 .bak 还原
            shutil.copy2(bak, p)
            steps.append(f"{label}: 已从 .bak 还原")
            any_work = True
        else:
            # 无备份 → 按标记剥离
            t = _read(p)
            if label == "workbench" and ("/*i1s*/" in t or "/*i0*/" in t):
                _write(p, _strip_workbench(t))
                steps.append(f"{label}: 无 bak，已按标记剥离")
                any_work = True
            elif label == "exthost" and "/*wxEhS*/" in t:
                _write(p, _strip_exthost(t))
                steps.append(f"{label}: 无 bak，已按标记剥离")
                any_work = True
            elif label == "main" and "global.__cs_mid" in t:
                steps.append(f"{label}: 无 bak，无法安全剥离动态 patch（跳过）")
            else:
                steps.append(f"{label}: 无需还原")

    # 验证还原结果
    st1 = detect_status(st0.install)
    still = st1.basic_ok
    return {
        "ok": (not still) if any_work else True,
        "killed": [],
        "steps": steps,
        "still_injected": still,
        "flags": st1.flags,
        "message": (
            "tu已从备份还原" if any_work and not still
            else ("tu当前未注入，无需还原" if not any_work else "部分残留")
        ),
    }


# ═════════════════════════════════════════════
# 第八部分：版本检测与兼容性
# ═════════════════════════════════════════════

def check_version_compatibility(install: Optional[Path] = None) -> Dict[str, Any]:
    """检查 Cursor 版本是否与当前载荷兼容。

    通过对比 package.json 中的版本号与已知兼容版本，
    判断注入是否可能成功。

    Args:
        install: Cursor 安装路径。

    Returns:
        兼容性检查结果字典：
        - version: 当前 Cursor 版本
        - compatible: 是否已知兼容
        - warning: 兼容性警告信息
    """
    st = detect_status(install)
    version = st.version

    # 已知兼容的版本列表
    known_compatible = {
        "3.5.33", "3.5.34", "3.5.35", "3.5.36",
        "3.5.37", "3.5.38",
    }

    compatible = version in known_compatible if version else False
    warning = ""
    if not compatible and version:
        warning = (
            f"Cursor {version} 未经测试，注入可能失败。"
            f"已知兼容版本: {', '.join(sorted(known_compatible))}"
        )
    elif not version:
        warning = "无法读取 Cursor 版本号"

    return {
        "version": version,
        "compatible": compatible,
        "warning": warning,
    }


# ═════════════════════════════════════════════
# 第九部分：注入状态查询
# ═════════════════════════════════════════════

def get_inject_summary(install: Optional[Path] = None) -> Dict[str, Any]:
    """获取注入状态摘要。

    汇总当前注入状态，提供可读的状态报告。

    Args:
        install: Cursor 安装路径。

    Returns:
        状态摘要字典。
    """
    st = detect_status(install)
    if not st.install:
        return {
            "installed": False,
            "injected": False,
            "message": "未找到 Cursor 安装",
        }
    
    flags = st.flags
    injected = st.basic_ok
    
    return {
        "installed": True,
        "injected": injected,
        "version": st.version,
        "wxv": st.wxv,
        "workbench_injected": flags.get("workbench_i0", False),
        "exthost_injected": flags.get("exthost", False),
        "main_patched": flags.get("main_dynamic", False),
        "has_backup": flags.get("workbench_bak", False),
        "notes": st.notes,
        "message": "已注入" if injected else "未注入",
    }


def validate_install(install: Optional[Path] = None) -> Dict[str, Any]:
    """验证 Cursor 安装完整性。

    检查所有必要的文件是否存在。

    Args:
        install: Cursor 安装路径。

    Returns:
        验证结果字典。
    """
    st = detect_status(install)
    if not st.install:
        return {
            "valid": False,
            "error": "未找到 Cursor 安装",
        }
    
    paths = resolve_paths(st.install)
    missing = []
    
    for name, path in paths.items():
        if path is None or not path.exists():
            missing.append(name)
    
    return {
        "valid": len(missing) == 0,
        "install": str(st.install),
        "version": st.version,
        "missing_files": missing,
        "message": "安装完整" if not missing else f"缺少文件: {', '.join(missing)}",
    }


def get_injectable_files(install: Optional[Path] = None) -> List[str]:
    """获取可注入的文件列表。

    Args:
        install: Cursor 安装路径。

    Returns:
        可注入文件路径列表。
    """
    st = detect_status(install)
    if not st.install:
        return []
    
    paths = resolve_paths(st.install)
    files = []
    
    for name, path in paths.items():
        if path and path.exists():
            files.append(str(path))
    
    return files
