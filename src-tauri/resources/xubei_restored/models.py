# -*- coding: utf-8 -*-
"""
虚备（CursorXuBei）数据模型定义模块
=====================================

本模块使用 dataclass 定义所有核心数据结构，包括：
  - InjectStatus：注入状态检测结果
  - AccountInfo：从 switch 响应中提取的账户信息
  - SeamlessConfig：无感服务配置
  - UsageEvaluation：用量评估结果
  - NetworkSnapshot：网络设置快照
  - ChatBackupMeta：对话备份元数据

来源证据：
  - cursor_injector.py 中的 InjectStatus dataclass
  - switch_flow.py 中的 apply_account 状态结构
  - usage_check.py 中的 evaluate_usage 返回结构
  - seamless_server.py 中的状态文件结构
  - other_features.py 中的网络设置快照
"""
from __future__ import annotations

import json
import time
from dataclasses import dataclass, field
from pathlib import Path
from typing import Any, Dict, List, Optional


# ─────────────────────────────────────────────
# 1. 注入状态模型
# ─────────────────────────────────────────────

@dataclass
class InjectStatus:
    """Cursor 注入状态检测结果。

    记录 Cursor 安装路径、各关键文件的注入标记检测结果，
    以及整体 Basic 注入是否成功的判断。

    Attributes:
        install: Cursor 安装根目录路径
        version: 从 package.json 读取的 Cursor 版本号
        workbench: workbench.desktop.main.js 文件路径
        exthost: extensionHostProcess.js 文件路径
        main_js: out/main.js 文件路径
        util_js: alwaysLocalSingletonMain.js 文件路径（可选）
        flags: 各注入点检测标记字典
        wxv: 从注入标记中读取的载荷版本号
        notes: 附加说明信息列表
    """

    install: Optional[Path]
    version: Optional[str]
    workbench: Optional[Path]
    exthost: Optional[Path]
    main_js: Optional[Path]
    util_js: Optional[Path]
    flags: Dict[str, bool] = field(default_factory=dict)
    wxv: Optional[str] = None
    notes: List[str] = field(default_factory=list)

    @property
    def basic_ok(self) -> bool:
        """判断 Basic 注入是否完整成功。

        需要以下所有标记同时为 True：
          - workbench_i0: _showNotification 已关闭
          - workbench_i1: store 绑定 + toast 已注入
          - workbench_i2: CursorSeamless 轮询已注入
          - exthost: ExtHost 指纹 hook 已注入
          - main_dynamic: main.js 动态 patch 已注入
        """
        f = self.flags
        return bool(
            f.get("workbench_i1")
            and f.get("workbench_i2")
            and f.get("workbench_i0")
            and f.get("exthost")
            and f.get("main_dynamic")
        )

    @property
    def pro_ok(self) -> bool:
        """判断 Pro 超集标记是否齐全（i3 + Anthropic + 完整性绕过之一）。"""
        f = self.flags
        integrity = bool(
            f.get("workbench_wx_pure")
            or f.get("workbench_wx_tab")
            or f.get("exthost_wx_extv")
        )
        return bool(
            f.get("workbench_i3")
            and f.get("workbench_wx_anthropic")
            and integrity
        )

    @property
    def has_bak(self) -> bool:
        """判断是否所有关键文件都有 .bak 备份。"""
        f = self.flags
        return bool(
            f.get("workbench_bak")
            and f.get("exthost_bak")
            and f.get("main_bak")
        )

    def to_dict(self) -> Dict[str, Any]:
        """序列化为字典（用于 API 响应）。"""
        return {
            "install": str(self.install) if self.install else None,
            "version": self.version,
            "wxv": self.wxv,
            "basic_ok": self.basic_ok,
            "pro_ok": self.pro_ok,
            "has_bak": self.has_bak,
            "flags": dict(self.flags),
            "notes": list(self.notes),
            "workbench": str(self.workbench) if self.workbench else None,
            "exthost": str(self.exthost) if self.exthost else None,
            "main_js": str(self.main_js) if self.main_js else None,
            "util_js": str(self.util_js) if self.util_js else None,
        }


# ─────────────────────────────────────────────
# 2. 账户信息模型
# ─────────────────────────────────────────────

@dataclass
class ExtractedAccount:
    """从 switch API 响应中提取的账户信息。

    Attributes:
        email: 账户邮箱地址
        accessToken: Cursor 访问令牌
        refreshToken: 刷新令牌（可能等于 accessToken）
        machineIds: 机器标识符字典
        raw: 原始 API 响应数据
    """

    email: str
    accessToken: str
    refreshToken: str
    machineIds: Optional[Dict[str, str]] = None
    raw: Dict[str, Any] = field(default_factory=dict)

    def to_dict(self) -> Dict[str, Any]:
        """序列化为字典。"""
        return {
            "email": self.email,
            "accessToken": self.accessToken,
            "refreshToken": self.refreshToken,
            "machineIds": self.machineIds,
        }


# ─────────────────────────────────────────────
# 3. 无感服务配置模型
# ─────────────────────────────────────────────

@dataclass
class SeamlessConfig:
    """无感服务配置。

    Attributes:
        enabled: 是否启用无感服务
        auto_switch: 是否启用自动换号
        usage_threshold: 用量阈值（百分比）
    """

    enabled: bool = True
    auto_switch: bool = False
    usage_threshold: float = 90.0

    @classmethod
    def from_dict(cls, data: Dict[str, Any]) -> "SeamlessConfig":
        """从字典构造配置对象。"""
        return cls(
            enabled=bool(data.get("enabled", True)),
            auto_switch=bool(data.get("auto_switch", False)),
            usage_threshold=float(data.get("usage_threshold", 90.0)),
        )

    def to_dict(self) -> Dict[str, str]:
        """序列化为字典。"""
        return {
            "enabled": self.enabled,
            "auto_switch": self.auto_switch,
            "usage_threshold": self.usage_threshold,
        }


@dataclass
class SeamlessStateData:
    """无感服务完整状态数据。

    Attributes:
        config: 服务配置
        access_token: 当前访问令牌
        refresh_token: 刷新令牌
        email: 当前账户邮箱
        is_new: 是否为新分配的账户
        machine_ids: 机器标识符
        machine_ids_rev: 机器标识符修订号（每次换号递增）
        mappings: 旧→新 ID 映射列表
        reset_ok: 是否已成功重置
        updated_at: 最后更新时间戳
    """

    config: SeamlessConfig = field(default_factory=SeamlessConfig)
    access_token: str = ""
    refresh_token: str = ""
    email: str = ""
    is_new: bool = False
    machine_ids: Dict[str, str] = field(default_factory=dict)
    machine_ids_rev: int = 0
    mappings: List[Dict[str, str]] = field(default_factory=list)
    reset_ok: bool = True
    updated_at: float = 0.0

    @classmethod
    def from_raw(cls, raw: Dict[str, Any]) -> "SeamlessStateData":
        """从原始 JSON 字典构造。"""
        cfg_data = raw.get("config") or {}
        return cls(
            config=SeamlessConfig.from_dict(cfg_data),
            access_token=str(raw.get("accessToken") or ""),
            refresh_token=str(raw.get("refreshToken") or raw.get("accessToken") or ""),
            email=str(raw.get("email") or ""),
            is_new=bool(raw.get("is_new")),
            machine_ids=raw.get("machineIds") if isinstance(raw.get("machineIds"), dict) else {},
            machine_ids_rev=int(raw.get("machineIdsRev") or 0),
            mappings=raw.get("mappings") if isinstance(raw.get("mappings"), list) else [],
            reset_ok=bool(raw.get("reset_ok", True)),
            updated_at=float(raw.get("updated_at") or 0),
        )

    def to_raw(self) -> Dict[str, Any]:
        """序列化为原始 JSON 字典。"""
        return {
            "config": self.config.to_dict(),
            "accessToken": self.access_token,
            "refreshToken": self.refresh_token,
            "email": self.email,
            "is_new": self.is_new,
            "machineIds": self.machine_ids,
            "machineIdsRev": self.machine_ids_rev,
            "mappings": self.mappings,
            "reset_ok": self.reset_ok,
            "updated_at": self.updated_at or time.time(),
        }


# ─────────────────────────────────────────────
# 4. 用量评估模型
# ─────────────────────────────────────────────

@dataclass
class UsageEvaluation:
    """用量评估结果。

    将 Cursor API 返回的 GetCurrentPeriodUsage 数据
    映射为注入 JS 期望的 check-usage 字段格式。

    Attributes:
        should_switch: 是否应该触发换号
        quota_full: 额度是否已满
        usage_full: 用量是否已满
        percent: 自动模式用量百分比
        wall_percent: 总用量百分比（仅展示）
        status: 状态标签
        threshold: 使用的阈值
        auto_percent: 自动模式百分比原始值
        api_percent: API 用量百分比原始值
        total_percent: 总用量百分比原始值
        auto_bucket_n: autoBucketModels 列表长度
        bucket_exhausted: 桶是否已耗尽
        error: 错误信息
        detail: 详细信息
    """

    should_switch: bool = False
    quota_full: bool = False
    usage_full: bool = False
    percent: Optional[float] = None
    wall_percent: Optional[float] = None
    status: str = "ok"
    threshold: float = 90.0
    auto_percent: Optional[float] = None
    api_percent: Optional[float] = None
    total_percent: Optional[float] = None
    auto_bucket_n: int = 0
    bucket_exhausted: bool = False
    error: Optional[str] = None
    detail: Optional[str] = None

    def to_dict(self) -> Dict[str, Any]:
        """序列化为字典（用于 /api/check-usage 响应）。"""
        return {
            "should_switch": self.should_switch,
            "quota_full": self.quota_full,
            "usage_full": self.usage_full,
            "percent": self.percent,
            "wall_percent": self.wall_percent,
            "status": self.status,
            "threshold": self.threshold,
            "auto_percent": self.auto_percent,
            "api_percent": self.api_percent,
            "total_percent": self.total_percent,
            "auto_bucket_n": self.auto_bucket_n,
            "bucket_exhausted": self.bucket_exhausted,
            "error": self.error,
            "detail": self.detail,
        }


# ─────────────────────────────────────────────
# 5. 网络设置快照模型
# ─────────────────────────────────────────────

@dataclass
class NetworkSnapshot:
    """Cursor 网络/代理设置快照。

    用于重置和恢复 Cursor 会话配置。

    Attributes:
        present: 当前存在的配置键值对
        absent: 当前不存在的配置键列表
    """

    present: Dict[str, Any] = field(default_factory=dict)
    absent: List[str] = field(default_factory=list)

    def to_dict(self) -> Dict[str, Any]:
        """序列化为字典（用于备份文件）。"""
        return {
            "present": dict(self.present),
            "absent": list(self.absent),
        }

    @classmethod
    def from_dict(cls, data: Dict[str, Any]) -> "NetworkSnapshot":
        """从字典构造。"""
        return cls(
            present=data.get("present") if isinstance(data.get("present"), dict) else {},
            absent=data.get("absent") if isinstance(data.get("absent"), list) else [],
        )


# ─────────────────────────────────────────────
# 6. 对话备份元数据模型
# ─────────────────────────────────────────────

@dataclass
class ChatBackupMeta:
    """对话备份元数据。

    Attributes:
        path: 备份文件路径
        size: 文件大小（字节）
        method: 备份方法（sqlite_backup / copy2_fallback）
        elapsed: 耗时（秒）
        timestamp: 备份时间戳字符串
    """

    path: Optional[Path] = None
    size: int = 0
    method: str = ""
    elapsed: float = 0.0
    timestamp: str = ""

    def to_result(self) -> Dict[str, Any]:
        """转换为操作结果字典。"""
        return {
            "ok": True,
            "path": str(self.path) if self.path else None,
            "size": self.size,
            "method": self.method,
            "elapsed": round(self.elapsed, 2),
        }


# ─────────────────────────────────────────────
# 7. 机器标识符生成器
# ─────────────────────────────────────────────

@dataclass
class MachineIdSet:
    """一组完整的机器标识符。

    Attributes:
        machine_id: SHA-256 哈希（64 位十六进制）
        mac_machine_id: SHA-512 哈希（128 位十六进制）
        dev_device_id: UUID v4 格式
        sqm_id: 大写 UUID v4 格式，带花括号
    """

    machine_id: str
    mac_machine_id: str
    dev_device_id: str
    sqm_id: str

    def to_dict(self) -> Dict[str, str]:
        """转换为字典。"""
        return {
            "machineId": self.machine_id,
            "macMachineId": self.mac_machine_id,
            "devDeviceId": self.dev_device_id,
            "sqmId": self.sqm_id,
        }

    @classmethod
    def generate(cls) -> "MachineIdSet":
        """生成一组全新的随机机器标识符。"""
        import hashlib
        import uuid

        mid = hashlib.sha256(
            uuid.uuid4().bytes + uuid.uuid4().bytes
        ).hexdigest()
        mac = hashlib.sha512(
            uuid.uuid4().bytes + uuid.uuid4().bytes
        ).hexdigest()
        dev = str(uuid.uuid4())
        sqm = "{" + str(uuid.uuid4()).upper() + "}"
        return cls(
            machine_id=mid,
            mac_machine_id=mac,
            dev_device_id=dev,
            sqm_id=sqm,
        )


# ─────────────────────────────────────────────
# 8. ID 映射模型
# ─────────────────────────────────────────────

@dataclass
class IdMapping:
    """单个 ID 映射条目（旧 ID → 新 ID）。

    用于 ExtHost 层的请求体/头重写，
    使 Cursor 发出的请求中的旧标识符被替换为新标识符。

    Attributes:
        old: 旧标识符值
        new: 新标识符值
    """

    old: str
    new: str

    def to_dict(self) -> Dict[str, str]:
        """转换为字典。"""
        return {"old": self.old, "new": self.new}

    @classmethod
    def from_dict(cls, data: Dict[str, Any]) -> "IdMapping":
        """从字典构造。"""
        return cls(old=str(data.get("old", "")), new=str(data.get("new", "")))

    @staticmethod
    def build_mappings(
        old_ids: Dict[str, str],
        new_ids: Dict[str, str],
    ) -> List["IdMapping"]:
        """从新旧 ID 字典构建映射列表。

        仅对 machineId 和 macMachineId 进行映射，
        且要求新旧值长度相同（确保字节级替换安全）。
        """
        mappings: List[IdMapping] = []
        for key in ("machineId", "macMachineId"):
            o = old_ids.get(key, "")
            n = new_ids.get(key, "")
            if o and n and o != n and len(o) == len(n):
                mappings.append(IdMapping(old=o, new=n))
        return mappings


# ─────────────────────────────────────────────
# 9. 网络快照模型
# ─────────────────────────────────────────────

@dataclass
class NetworkSnapshot:
    """Cursor 网络设置快照。

    保存重置前的网络/代理配置，以便后续恢复。

    Attributes:
        present: 存在的配置项及其值
        absent: 不存在的配置项列表
    """

    present: Dict[str, Any] = field(default_factory=dict)
    absent: List[str] = field(default_factory=list)

    def to_dict(self) -> Dict[str, Any]:
        """转换为字典。"""
        return {
            "present": self.present,
            "absent": self.absent,
        }

    @classmethod
    def from_dict(cls, data: Dict[str, Any]) -> "NetworkSnapshot":
        """从字典构造。"""
        return cls(
            present=data.get("present", {}),
            absent=data.get("absent", []),
        )


# ─────────────────────────────────────────────
# 10. 聊天备份元数据模型
# ─────────────────────────────────────────────

@dataclass
class ChatBackupMeta:
    """聊天备份元数据。

    Attributes:
        path: 备份文件路径
        size_bytes: 文件大小（字节）
        created_at: 创建时间戳
        method: 备份方法（sqlite_backup / copy2_fallback）
        elapsed: 备份耗时（秒）
    """

    path: str
    size_bytes: int
    created_at: float
    method: str
    elapsed: float = 0.0

    def to_dict(self) -> Dict[str, Any]:
        """转换为字典。"""
        return {
            "path": self.path,
            "size_bytes": self.size_bytes,
            "created_at": self.created_at,
            "method": self.method,
            "elapsed": self.elapsed,
        }

    @classmethod
    def from_dict(cls, data: Dict[str, Any]) -> "ChatBackupMeta":
        """从字典构造。"""
        return cls(
            path=str(data.get("path", "")),
            size_bytes=int(data.get("size_bytes", 0)),
            created_at=float(data.get("created_at", 0)),
            method=str(data.get("method", "")),
            elapsed=float(data.get("elapsed", 0)),
        )

    @property
    def size_mb(self) -> float:
        """文件大小（MB）。"""
        return self.size_bytes / (1024 * 1024)

    @property
    def size_kb(self) -> float:
        """文件大小（KB）。"""
        return self.size_bytes / 1024

    @property
    def created_iso(self) -> str:
        """创建时间的 ISO 8601 格式字符串。"""
        import datetime
        return datetime.datetime.fromtimestamp(
            self.created_at
        ).isoformat()

    def format_summary(self) -> str:
        """格式化备份摘要信息。

        Returns:
            人类可读的备份摘要字符串，包含路径、大小、方法和时间。
        """
        import datetime
        dt = datetime.datetime.fromtimestamp(self.created_at)
        time_str = dt.strftime("%Y-%m-%d %H:%M:%S")
        if self.size_bytes >= 1024 * 1024:
            size_str = f"{self.size_mb:.2f} MB"
        else:
            size_str = f"{self.size_kb:.1f} KB"
        return (
            f"备份文件: {self.path}\n"
            f"  大小: {size_str}\n"
            f"  方法: {self.method}\n"
            f"  时间: {time_str}\n"
            f"  耗时: {self.elapsed:.2f}s"
        )

    def is_valid(self) -> bool:
        """检查备份元数据是否有效。

        Returns:
            路径非空、大小 > 0、方法非空时返回 True。
        """
        return bool(self.path and self.size_bytes > 0 and self.method)


# ─────────────────────────────────────────────
# 11. 模型工厂与辅助函数
# ─────────────────────────────────────────────

def create_empty_usage() -> UsageEvaluation:
    """创建一个空的用量评估对象。

    Returns:
        所有字段为默认值的 UsageEvaluation 实例。
    """
    return UsageEvaluation(
        should_switch=False,
        reason="",
        remaining=0,
        limit=0,
        percentage=0.0,
        is_fast_limit=False,
    )


def create_empty_account() -> ExtractedAccount:
    """创建一个空的提取账号对象。

    Returns:
        所有字段为默认值的 ExtractedAccount 实例。
    """
    return ExtractedAccount(
        email="",
        display_name="",
        token="",
        refresh_token="",
        user_id="",
    )


def create_empty_machine_ids() -> MachineIdSet:
    """创建一个空的机器标识符集合。

    Returns:
        所有字段为空字符串的 MachineIdSet 实例。
    """
    return MachineIdSet(
        machine_id="",
        mac_machine_id="",
        dev_device_id="",
        sqm_id="",
    )


def create_empty_network_snapshot() -> NetworkSnapshot:
    """创建一个空的网络快照。

    Returns:
        空的 NetworkSnapshot 实例。
    """
    return NetworkSnapshot(present={}, absent=[])


def merge_usage_evaluations(
    evaluations: List[UsageEvaluation],
) -> UsageEvaluation:
    """合并多个用量评估结果。

    取最保守的判断：只要有一个建议换号就建议换号。

    Args:
        evaluations: 用量评估列表。

    Returns:
        合并后的 UsageEvaluation，取最保守值。
    """
    if not evaluations:
        return create_empty_usage()

    # 按优先级排序：should_switch=True 的优先
    for e in evaluations:
        if e.should_switch:
            return e

    # 都没有触发换号，返回第一个
    return evaluations[0]


def validate_machine_id_set(ids: MachineIdSet) -> bool:
    """验证机器标识符集合是否完整。

    检查所有必要字段是否非空。

    Args:
        ids: 待验证的 MachineIdSet。

    Returns:
        machine_id 和 mac_machine_id 都非空时返回 True。
    """
    return bool(ids.machine_id and ids.mac_machine_id)


def format_account_summary(account: ExtractedAccount) -> str:
    """格式化账号摘要信息。

    Args:
        account: 提取的账号信息。

    Returns:
        人类可读的账号摘要字符串。
    """
    lines = [f"账号: {account.email}"]
    if account.display_name:
        lines.append(f"  昵称: {account.display_name}")
    if account.user_id:
        lines.append(f"  UID:  {account.user_id}")
    has_token = "有" if account.token else "无"
    has_refresh = "有" if account.refresh_token else "无"
    lines.append(f"  Token:  {has_token}")
    lines.append(f"  Refresh: {has_refresh}")
    return "\n".join(lines)
