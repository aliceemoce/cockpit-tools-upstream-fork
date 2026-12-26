# -*- coding: utf-8 -*-
"""
虚备（CursorXuBei）类型定义模块
================================

本模块定义所有共用的 TypeAlias、Protocol 和 TypedDict，
为其他模块提供统一的类型注解基础。

来源证据：
  - api_client.py 中的 dict[str, Any] 返回值模式
  - seamless_server.py 中的回调签名
  - cursor_injector.py 中的 InjectStatus 数据类
  - usage_check.py 中的用量响应结构
"""
from __future__ import annotations

from pathlib import Path
from typing import Any, Callable, Dict, List, Optional, Protocol, Tuple, Union

# ─────────────────────────────────────────────
# 1. 基础类型别名
# ─────────────────────────────────────────────

#: JSON 兼容值类型
JsonValue = Union[str, int, float, bool, None, Dict[str, Any], List[Any]]

#: API 响应通用类型（所有 API 方法返回的通用结构）
ApiResponse = Dict[str, Any]

#: 认证信息字典结构
AuthData = Dict[str, Any]

#: 客户端配置字典结构
ConfigData = Dict[str, Any]

#: 设备信息字典
DeviceData = Dict[str, str]

#: 机器标识符字典（machineId / macMachineId / devDeviceId / sqmId）
MachineIds = Dict[str, str]

#: 账户信息字典（从 switch 响应中提取）
AccountInfo = Dict[str, Any]

# ─────────────────────────────────────────────
# 2. 回调类型协议
# ─────────────────────────────────────────────

#: 换号回调：接受可选 body 字典，返回操作结果字典
SwitchCallback = Callable[[Optional[Dict[str, Any]]], Dict[str, Any]]

#: 用量查询回调：无参数，返回用量检查结果字典
UsageCallback = Callable[[], Dict[str, Any]]

# ─────────────────────────────────────────────
# 3. TypedDict 定义（用于文档化字典结构）
# ─────────────────────────────────────────────

try:
    from typing import TypedDict
except ImportError:
    from typing_extensions import TypedDict  # type: ignore[no-redef]


class PingResponse(TypedDict, total=False):
    """ping 接口响应结构"""
    server_time: int
    version: str


class LoginResponse(TypedDict, total=False):
    """登录接口响应结构"""
    success: bool
    token: str
    access_token: str
    user: Dict[str, Any]
    user_id: str
    license_expires_at: str
    card_key_masked: str
    license_total_seconds: int
    is_client_admin: bool
    message: str


class SwitchResponse(TypedDict, total=False):
    """换号接口响应结构"""
    success: bool
    message: str
    email: str
    accessToken: str
    refreshToken: str
    cursor_email: str
    access_token: str
    cursor_token: str
    token: str
    machineIds: MachineIds
    machine_ids: MachineIds
    account: Dict[str, Any]
    cursor: Dict[str, Any]
    data: Dict[str, Any]


class LicenseResponse(TypedDict, total=False):
    """授权查询响应结构"""
    active: bool
    expires_at: str
    card_key: str
    device_code: str
    seconds_remaining: int


class UsageCheckResult(TypedDict, total=False):
    """用量检查结果结构（/api/check-usage 响应）"""
    should_switch: bool
    quota_full: bool
    usage_full: bool
    percent: Optional[float]
    wall_percent: Optional[float]
    status: str
    threshold: float
    auto_percent: Optional[float]
    api_percent: Optional[float]
    total_percent: Optional[float]
    auto_bucket_n: int
    bucket_exhausted: bool
    error: Optional[str]
    detail: Optional[str]


class SeamlessState(TypedDict, total=False):
    """无感服务状态文件结构（seamless_state.json）"""
    config: Dict[str, Any]
    accessToken: str
    refreshToken: str
    email: str
    is_new: bool
    machineIds: MachineIds
    machineIdsRev: int
    mappings: List[Dict[str, str]]
    reset_ok: bool
    updated_at: float


class InjectResult(TypedDict, total=False):
    """注入操作结果结构"""
    ok: bool
    error: str
    install: str
    killed: List[str]
    steps: List[str]
    wxv: str
    basic_ok: bool
    flags: Dict[str, bool]
    cursor_running: bool
    allow_live_write: bool
    wrote: bool


class RestoreResult(TypedDict, total=False):
    """还原操作结果结构"""
    ok: bool
    killed: List[str]
    steps: List[str]
    still_injected: bool
    flags: Dict[str, bool]
    message: str


class ChatBackupResult(TypedDict, total=False):
    """对话备份操作结果结构"""
    ok: bool
    path: Optional[str]
    size: int
    method: str
    elapsed: float
    message: str
    error: str
    skipped: bool
    skip_reason: str
    max_bytes: int


class ChatImportResult(TypedDict, total=False):
    """对话导入操作结果结构"""
    ok: bool
    imported: str
    safety: Optional[str]
    message: str
    error: str


class NetworkResetResult(TypedDict, total=False):
    """网络设置重置结果结构"""
    ok: bool
    message: str
    backup: str
    error: str


class FetchUsageResult(TypedDict, total=False):
    """从 Cursor API 获取的原始用量数据"""
    ok: bool
    data: Dict[str, Any]
    error: str
    detail: str
    via: str


class SwitchHistoryItem(TypedDict, total=False):
    """换号历史记录条目"""
    email: str
    quota_usage_percent: float
    quota_auto_percent: float
    remain_label: str
    should_switch: bool
    usage_full: bool
    quota_full: bool


class AutoSwitchAuditRecord(TypedDict, total=False):
    """自动换号审计日志条目"""
    ts: float
    success: bool
    result: str
    message: str
    reason: str
    email: str
    source: str
    skipped_in_progress: bool


class ButtonDefinition(TypedDict, total=False):
    """UI 按钮定义结构"""
    ui: str
    evidence: List[str]
    action: Optional[str]
    status: str


class PeriodUsageData(TypedDict, total=False):
    """GetCurrentPeriodUsage 响应中的 planUsage 结构"""
    autoPercentUsed: float
    apiPercentUsed: float
    totalPercentUsed: float


class FullUsageResponse(TypedDict, total=False):
    """GetCurrentPeriodUsage 完整响应结构"""
    planUsage: PeriodUsageData
    autoBucketModels: List[str]


# ─────────────────────────────────────────────
# 4. 更多 TypedDict 定义
# ─────────────────────────────────────────────

class CardActivationRequest(TypedDict, total=False):
    """卡密激活请求结构"""
    card_key: str
    device_code: str


class CardActivationResponse(TypedDict, total=False):
    """卡密激活响应结构"""
    success: bool
    message: str
    expires_at: str
    seconds_added: int


class PasswordChangeRequest(TypedDict, total=False):
    """密码修改请求结构"""
    old_password: str
    new_password: str


class RegistrationRequest(TypedDict, total=False):
    """用户注册请求结构"""
    username: str
    password: str
    force_takeover: bool
    device_code: str


class DeviceInfo(TypedDict, total=False):
    """设备信息结构"""
    device_code: str
    platform: str
    arch: str
    client_version: str


class NoticeItem(TypedDict, total=False):
    """公告条目结构"""
    id: str
    title: str
    content: str
    created_at: str
    read: bool


class UIConfig(TypedDict, total=False):
    """UI 配置结构"""
    buttons: List[Dict[str, Any]]
    theme: str
    language: str
    features: Dict[str, bool]


class UpdateInfo(TypedDict, total=False):
    """客户端更新信息结构"""
    version: str
    download_url: str
    changelog: str
    required: bool
    size_bytes: int


class CursorVersionConfig(TypedDict, total=False):
    """Cursor 版本配置结构"""
    supported_versions: List[str]
    latest_version: str
    min_version: str
    inject_payload_version: str


class SeamlessTokenResponse(TypedDict, total=False):
    """无感服务 /api/get-token 响应结构"""
    config: Dict[str, Any]
    accessToken: str
    refreshToken: str
    email: str
    is_new: bool
    machineIds: MachineIds
    machineIdsRev: int
    mappings: List[Dict[str, str]]


class RateLimitCheckResponse(TypedDict, total=False):
    """限速检查结果结构"""
    should_switch: bool


class AckNewResponse(TypedDict, total=False):
    """确认新账号响应结构"""
    ok: bool


class ServicePingResponse(TypedDict, total=False):
    """无感服务 ping 响应"""
    ok: bool
    service: str
    ts: float


# ─────────────────────────────────────────────
# 5. 回调协议
# ─────────────────────────────────────────────

class SwitchCallbackProtocol(Protocol):
    """换号回调协议。定义了换号回调函数的签名。"""
    def __call__(self, body: Optional[Dict[str, Any]] = None) -> Dict[str, Any]:
        ...


class UsageCallbackProtocol(Protocol):
    """用量查询回调协议。定义了用量查询回调函数的签名。"""
    def __call__(self) -> Dict[str, Any]:
        ...


# ─────────────────────────────────────────────
# 6. 复合类型别名
# ─────────────────────────────────────────────

#: API 方法返回值
ApiResult = Union[Dict[str, Any], List[Any], None]

#: HTTP 请求头字典
HttpHeaders = Dict[str, str]

#: HTTP 响应解析结果
ParsedResponse = Union[Dict[str, Any], List[Any], str, None]

#: 文件路径或字符串
PathLike = Union[str, Path]

#: 可选的回调函数
OptionalCallback = Optional[Callable[..., Dict[str, Any]]]

#: 审计记录字典
AuditRecord = Dict[str, Any]

#: 换号结果字典
SwitchResult = Dict[str, Any]

#: 用量评估结果字典
UsageResult = Dict[str, Any]

#: 服务状态字典
ServiceStatus = Dict[str, Any]

#: 注入状态字典
InjectStatusDict = Dict[str, Any]

#: 账户信息字典
AccountInfo = Dict[str, Any]

#: 机器标识符字典
MachineIdsDict = Dict[str, str]

#: ID 映射列表
IdMappingList = List[Dict[str, str]]

#: API 响应字典
ApiResponse = Dict[str, Any]

#: 配置字典
ConfigDict = Dict[str, Any]

#: 状态字典
StateDict = Dict[str, Any]

#: 请求头字典
RequestHeaders = Dict[str, str]

#: 响应头字典
ResponseHeaders = Dict[str, str]

#: 错误信息字典
ErrorInfo = Dict[str, Any]

#: 操作结果字典
OperationResult = Dict[str, Any]

#: 备份信息字典
BackupInfo = Dict[str, Any]

#: 网络配置字典
NetworkConfig = Dict[str, Any]

#: 端口列表
PortList = List[int]

#: 文件路径列表
PathList = List[Path]

#: 字符串列表
StringList = List[str]

#: 任意字典
AnyDict = Dict[str, Any]

# ─────────────────────────────────────────────
# 7. 服务状态类型
# ─────────────────────────────────────────────

class ServiceState(TypedDict, total=False):
    """无感服务状态结构"""
    running: bool
    port: int
    email: str
    auto_switch: bool
    enabled: bool
    machine_ids_rev: int
    updated_at: float
    has_token: bool
    is_new: bool


class PortHealth(TypedDict, total=False):
    """端口健康检查结果"""
    alive: bool
    service: str
    latency_ms: float


class ServiceConfig(TypedDict, total=False):
    """服务配置结构"""
    enabled: bool
    auto_switch: bool
    usage_threshold: float


# ─────────────────────────────────────────────
# 8. 注入状态类型
# ─────────────────────────────────────────────

class InjectFlags(TypedDict, total=False):
    """注入标记字典"""
    workbench_i0: bool
    workbench_i1: bool
    workbench_i2: bool
    workbench_csum: bool
    exthost: bool
    main_dynamic: bool
    workbench_bak: bool
    exthost_bak: bool
    main_bak: bool
    util: bool
    util_bak: bool


class InjectResult(TypedDict, total=False):
    """注入操作结果"""
    ok: bool
    install: str
    killed: List[str]
    steps: List[str]
    wxv: str
    basic_ok: bool
    flags: InjectFlags
    error: str


class RestoreResult(TypedDict, total=False):
    """还原操作结果"""
    ok: bool
    killed: List[str]
    steps: List[str]
    still_injected: bool
    flags: InjectFlags
    message: str


# ─────────────────────────────────────────────
# 9. 审计日志类型
# ─────────────────────────────────────────────

class AuditEntry(TypedDict, total=False):
    """审计日志条目"""
    ts: float
    success: bool
    result: str
    email: str
    message: str
    reason: str
    source: str
    skipped_in_progress: bool


class AuditSummary(TypedDict, total=False):
    """审计日志摘要"""
    total_entries: int
    successful_switches: int
    failed_switches: int
    last_switch_time: float
    last_email: str


# ─────────────────────────────────────────────
# 10. 备份类型
# ─────────────────────────────────────────────

class BackupEntry(TypedDict, total=False):
    """备份条目"""
    path: str
    name: str
    size_bytes: int
    size_mb: float
    created_at: float


class BackupResult(TypedDict, total=False):
    """备份操作结果"""
    ok: bool
    path: str
    size: int
    method: str
    elapsed: float
    message: str
    skipped: bool
    skip_reason: str
    error: str


# ─────────────────────────────────────────────
# 11. 网络配置类型
# ─────────────────────────────────────────────

class NetworkSnapshotData(TypedDict, total=False):
    """网络配置快照"""
    present: Dict[str, Any]
    absent: List[str]


class NetworkResetResult(TypedDict, total=False):
    """网络重置结果"""
    ok: bool
    message: str
    backup: str
    error: str
