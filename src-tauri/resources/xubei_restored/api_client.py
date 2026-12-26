# -*- coding: utf-8 -*-
"""
虚备（CursorXuBei）签名加密 HTTP 客户端模块
==============================================

本模块实现与虚备后端服务器（cursor-assistant-proxy）的所有 HTTP 通信，
包括用户认证、设备管理、换号、授权查询等 API 调用。

核心类：
  - ApiClient: 签名加密 HTTP 客户端，封装所有 API 调用

辅助函数：
  - 配置文件读写（config.json / device.json / auth.json）
  - 凭证管理（记住密码、自动重登）
  - 基础 URL 解析

通信协议：
  - 所有请求经 HMAC-SHA256 签名（api_sign 模块）
  - POST 请求体默认经 AES-128-CBC 加密（api_crypto 模块）
  - 响应体如果包含 "data" 字段则尝试解密
  - 支持 401 自动重登（使用本机记住的凭证）

来源证据：
  - Nuitka 还原的 api_client.py（351 行核心代码）
  - API 路径和字段名从抓包数据确认
  - 加密/签名流程从 api_crypto / api_sign 模块确认
"""
from __future__ import annotations

import base64
import json
import logging
import os
import urllib.error
import urllib.parse
import urllib.request
from pathlib import Path
from typing import Any, Dict, List, Optional, Tuple, Union

from .api_crypto import decrypt_json, encrypt_json, try_decrypt_json
from .api_sign import CLIENT_KEY, sign_headers
from .constants import (
    APP_VERSION,
    AUTH_PATH,
    CONFIG_PATH,
    DEFAULT_BASE_URL,
    DEVICE_PATH,
)

# ─────────────────────────────────────────────
# 模块级日志
# ─────────────────────────────────────────────
logger = logging.getLogger(__name__)


# ═════════════════════════════════════════════
# 第一部分：配置文件读写函数
# ═════════════════════════════════════════════

def load_auth(path: Optional[Path] = None) -> Dict[str, Any]:
    """读取本机认证信息文件（auth.json）。

    auth.json 存储登录成功后的 token、用户名等信息，
    路径默认为 ~/.cursor-switch-assistant/auth.json。

    Args:
        path: 自定义路径，默认使用 AUTH_PATH 常量。

    Returns:
        认证信息字典；文件不存在时返回空字典。
    """
    p = path or AUTH_PATH
    if not p.exists():
        return {}
    try:
        return json.loads(p.read_text(encoding="utf-8"))
    except Exception:
        return {}


def save_auth(data: Dict[str, Any], path: Optional[Path] = None) -> Path:
    """写入/更新本机认证信息文件。

    采用合并写入策略：先读取现有内容，再用新数据覆盖更新。
    值为 None 的键不会写入。

    Args:
        data: 要写入的认证数据。
        path: 自定义路径，默认使用 AUTH_PATH 常量。

    Returns:
        写入的文件路径。
    """
    p = path or AUTH_PATH
    p.parent.mkdir(parents=True, exist_ok=True)

    # 读取现有内容并合并
    cur: Dict[str, Any] = {}
    if p.exists():
        try:
            cur = json.loads(p.read_text(encoding="utf-8"))
        except Exception:
            cur = {}

    # 合并新数据（跳过 None 值）
    cur.update({k: v for k, v in data.items() if v is not None})
    p.write_text(json.dumps(cur, ensure_ascii=False, indent=2), encoding="utf-8")
    return p


def load_client_config() -> Dict[str, Any]:
    """读取客户端配置文件（config.json）。

    配置项包括：base_url、client_key、saved_username、saved_password 等。

    Returns:
        配置字典；文件不存在或格式错误时返回空字典。
    """
    if not CONFIG_PATH.exists():
        return {}
    try:
        return json.loads(CONFIG_PATH.read_text(encoding="utf-8"))
    except Exception:
        return {}


def save_client_config(cfg: Dict[str, Any]) -> Path:
    """保存客户端配置（合并写入）。

    Args:
        cfg: 要合并的配置项。

    Returns:
        写入的文件路径。
    """
    CONFIG_PATH.parent.mkdir(parents=True, exist_ok=True)
    cur = load_client_config()
    cur.update(cfg)
    CONFIG_PATH.write_text(
        json.dumps(cur, ensure_ascii=False, indent=2),
        encoding="utf-8",
    )
    return CONFIG_PATH


def save_device_code(device_code: str) -> Path:
    """保存设备码到 device.json，并同步到 config.json。

    Args:
        device_code: 设备码字符串。

    Returns:
        写入的文件路径。
    """
    DEVICE_PATH.parent.mkdir(parents=True, exist_ok=True)
    DEVICE_PATH.write_text(
        json.dumps({"device_code": str(device_code)}, ensure_ascii=False, indent=2),
        encoding="utf-8",
    )
    # 同步到 config.json
    cfg = load_client_config()
    cfg["device_code"] = str(device_code)
    save_client_config(cfg)
    return DEVICE_PATH


def load_device_code() -> str:
    """从多个候选位置加载设备码。

    搜索顺序：
      1. ~/.wuxian-assistant/device.json（原版路径）
      2. ~/.cursor-switch-assistant/device.json（重建路径）
      3. %APPDATA%/WuxianAssistant/device.json（Windows 应用数据路径）
      4. config.json 中的 device_code 字段（兜底）

    Returns:
        设备码字符串；未找到时返回空字符串。
    """
    # 候选路径列表
    candidates: List[Path] = [
        Path.home() / ".wuxian-assistant" / "device.json",
        Path.home() / ".cursor-switch-assistant" / "device.json",
        Path(_get_appdata()) / "WuxianAssistant" / "device.json",
    ]

    for p in candidates:
        if p.exists():
            try:
                d = json.loads(p.read_text(encoding="utf-8"))
                # 尝试多个可能的键名
                for k in ("device_code", "deviceCode", "code", "id"):
                    if d.get(k):
                        return str(d[k])
            except Exception:
                pass

    # 兜底：从 config.json 读取
    cfg = load_client_config()
    if cfg.get("device_code"):
        return str(cfg["device_code"])

    return ""


def load_saved_credentials() -> Tuple[str, str]:
    """从本机 config.json 读取记住的用户名和密码。

    对齐原版「记住密码」功能。密码存储格式为 "b64:<Base64编码>"。

    Returns:
        (username, password) 元组；未保存时返回 ("", "")。
    """
    cfg = load_client_config()

    # 读取用户名（兼容 saved_username 和 username 两种键名）
    user = str(cfg.get("saved_username") or cfg.get("username") or "").strip()

    # 读取密码（支持 b64: 前缀的 Base64 编码格式）
    sp = str(cfg.get("saved_password") or "")
    if sp.startswith("b64:"):
        try:
            pwd = base64.b64decode(sp[4:]).decode("utf-8")
        except Exception:
            pwd = ""
    else:
        pwd = sp

    return user, pwd


def relogin_from_saved(*, force_takeover: bool = False) -> Dict[str, Any]:
    """使用本机记住的账号重新登录并写回 auth.json。

    对齐原版「记住密码」可续会话机制，非自造流程。
    当 API 返回 401 时由 ApiClient._request 自动调用。

    Args:
        force_takeover: 是否强制接管（踢掉其他在线设备）。

    Returns:
        登录结果字典，包含 token、username 等。

    Raises:
        RuntimeError: 如果没有保存的凭证或登录失败。
    """
    user, pwd = load_saved_credentials()
    if not user or not pwd:
        raise RuntimeError(
            "无本机记住的用户名/密码（config.json saved_username/saved_password）"
        )

    # 使用空 token 创建客户端并登录
    resp = ApiClient(token="").login(user, pwd, force_takeover=force_takeover)
    if not isinstance(resp, dict) or not resp.get("success"):
        msg = (resp or {}).get("message") if isinstance(resp, dict) else str(resp)
        raise RuntimeError(f"重登失败: {msg}")

    # 从响应中提取 token
    token = resp.get("token") or resp.get("access_token")
    user_obj = resp.get("user") if isinstance(resp.get("user"), dict) else {}
    if not token and isinstance(user_obj, dict):
        token = user_obj.get("token")
    if not token:
        raise RuntimeError("重登响应无 token")

    # 更新 auth.json
    auth = load_auth()
    auth["token"] = token
    auth["username"] = user_obj.get("username") or user
    for k in (
        "user_id", "license_expires_at", "card_key_masked",
        "license_total_seconds", "is_client_admin",
    ):
        if resp.get(k) is not None:
            auth[k] = resp.get(k)
        elif isinstance(user_obj, dict) and user_obj.get(k) is not None:
            auth[k] = user_obj.get(k)
    save_auth(auth)

    return {
        "success": True,
        "token": token,
        "username": auth.get("username"),
        "user": resp,
    }


# ═════════════════════════════════════════════
# 第二部分：URL 和密钥解析
# ═════════════════════════════════════════════

def resolve_base_url() -> str:
    """解析 API 基础 URL。

    优先从 config.json 读取，支持多个键名：
    base_url > api_base > server_url > proxy_url。
    都没有则使用 DEFAULT_BASE_URL 常量。

    Returns:
        去除末尾斜杠的基础 URL 字符串。
    """
    cfg = load_client_config()
    for k in ("base_url", "api_base", "server_url", "proxy_url"):
        v = cfg.get(k)
        if isinstance(v, str) and v.strip():
            return v.strip().rstrip("/")
    return DEFAULT_BASE_URL


def resolve_client_key() -> str:
    """解析客户端签名密钥。

    优先从 config.json 读取 client_key/clientKey，
    没有则使用 CLIENT_KEY 常量。

    Returns:
        客户端密钥字符串。
    """
    cfg = load_client_config()
    v = cfg.get("client_key") or cfg.get("clientKey")
    if isinstance(v, str) and v.strip():
        return v.strip()
    return CLIENT_KEY


# ═════════════════════════════════════════════
# 第三部分：辅助函数
# ═════════════════════════════════════════════

def _get_appdata() -> str:
    """获取 Windows APPDATA 环境变量值。"""
    return os.environ.get("APPDATA", str(Path.home()))


# ═════════════════════════════════════════════
# 第四部分：ApiClient 核心类
# ═════════════════════════════════════════════

class ApiClient:
    """虚备后端签名加密 HTTP 客户端。

    封装与 cursor-assistant-proxy 服务端的所有 HTTP 通信，
    自动处理签名、加密、时钟同步和 401 自动重登。

    Attributes:
        base_url: API 基础 URL。
        token: 当前认证令牌。
        client_key: 签名用客户端密钥。
        version: 客户端版本号。

    Example:
        >>> client = ApiClient(token="my-token")
        >>> client.ping()
        {...}
    """

    def __init__(
        self,
        base_url: Optional[str] = None,
        token: Optional[str] = None,
        client_key: Optional[str] = None,
        version: str = APP_VERSION,
    ) -> None:
        """初始化 API 客户端。

        Args:
            base_url: API 基础 URL，None 则自动解析。
            token: 认证令牌，空字符串表示未认证。
            client_key: 签名密钥，None 则自动解析。
            version: 客户端版本号，默认 APP_VERSION。
        """
        self.base_url: str = (base_url or resolve_base_url()).rstrip("/")
        self.token: Optional[str] = token
        self.client_key: str = client_key or resolve_client_key()
        self.version: str = version
        self._server_time: Optional[int] = None
        self._relogin_attempted: bool = False

    # ─────────────────────────────────
    # 网络基础方法
    # ─────────────────────────────────

    def ping(self) -> Dict[str, Any]:
        """发送 ping 请求，获取服务器时间。

        GET /api/v1/ping?version=<version>

        用于初始化时钟同步（获取 server_time），
        后续请求签名将使用此时间而非本机时间。

        Returns:
            服务器响应字典，包含 server_time 等字段。
        """
        url = f"{self.base_url}/api/v1/ping?version={self.version}"
        with urllib.request.urlopen(url, timeout=15) as r:
            data = json.loads(r.read().decode("utf-8"))
        # 记录服务器时间用于后续签名
        self._server_time = int(data.get("server_time") or 0) or None
        return data

    def _request(
        self,
        method: str,
        path: str,
        *,
        json_body: Optional[Any] = None,
        encrypt_body: bool = False,
        auth: bool = True,
    ) -> Any:
        """发送签名加密 HTTP 请求（内部核心方法）。

        流程：
          1. 如果尚未同步时钟，先 ping 获取 server_time
          2. 序列化并可选加密请求体
          3. 生成 HMAC 签名头
          4. 发送请求并处理响应
          5. 如果响应包含加密 data 字段，自动解密
          6. 如果收到 401 且带鉴权，自动尝试重登一次

        Args:
            method: HTTP 方法。
            path: API 路径。
            json_body: JSON 请求体。
            encrypt_body: 是否加密请求体。
            auth: 是否需要认证头。

        Returns:
            解析后的响应数据（可能已解密）。

        Raises:
            RuntimeError: HTTP 错误（非 401 或重登失败后）。
        """
        # 确保时钟已同步
        if self._server_time is None:
            self.ping()

        # 序列化请求体
        body = ""
        data_bytes = None
        if json_body is not None:
            if encrypt_body:
                # AES 加密请求体
                payload = encrypt_json(json_body)
                body = json.dumps(payload, ensure_ascii=False, separators=(",", ":"))
            else:
                body = json.dumps(json_body, ensure_ascii=False, separators=(",", ":"))
            data_bytes = body.encode("utf-8")

        # 生成签名头
        headers: Dict[str, str] = {
            "Accept": "application/json",
            "Content-Type": "application/json",
            **sign_headers(
                method,
                path,
                body,
                server_time=self._server_time,
                client_version=self.version,
                secret=self.client_key,
            ),
        }

        # 添加认证头
        if auth and self.token:
            headers["Authorization"] = f"Bearer {self.token}"
            headers["X-User-Token"] = self.token

        # 构建请求
        req = urllib.request.Request(
            self.base_url + path,
            data=data_bytes,
            headers=headers,
            method=method.upper(),
        )

        try:
            with urllib.request.urlopen(req, timeout=45) as r:
                raw = r.read().decode("utf-8")
                # 从响应头更新服务器时间
                if r.headers.get("X-Resp-Timestamp"):
                    try:
                        self._server_time = int(r.headers["X-Resp-Timestamp"])
                    except Exception:
                        pass
        except urllib.error.HTTPError as e:
            err = e.read().decode("utf-8", "ignore")
            # 401 自动重登逻辑
            if e.code == 401 and auth and not self._relogin_attempted:
                try:
                    self._relogin_attempted = True
                    info = relogin_from_saved(force_takeover=False)
                    self.token = str(info.get("token") or "")
                    # 使用新 token 重试
                    return self._request(
                        method, path,
                        json_body=json_body,
                        encrypt_body=encrypt_body,
                        auth=auth,
                    )
                except Exception as re_err:
                    raise RuntimeError(
                        f"HTTP 401 {path}: {err}；自动重登失败: {re_err}"
                    ) from e
                finally:
                    self._relogin_attempted = False
            raise RuntimeError(f"HTTP {e.code} {path}: {err}") from e

        # 解析响应
        if not raw:
            return None
        obj = json.loads(raw)

        # 尝试解密响应体
        if isinstance(obj, dict) and "data" in obj and len(obj) == 1:
            # 纯加密响应
            return decrypt_json(obj)
        if isinstance(obj, dict) and "data" in obj and isinstance(obj["data"], str):
            # 混合载荷：尝试解密，失败则原样返回
            return try_decrypt_json(obj)
        return obj

    # ─────────────────────────────────
    # HTTP 便捷方法
    # ─────────────────────────────────

    def get(self, path: str, *, auth: bool = True) -> Any:
        """发送 GET 请求。

        Args:
            path: API 路径。
            auth: 是否需要认证。

        Returns:
            解析后的响应数据。
        """
        return self._request("GET", path, auth=auth)

    def post(
        self,
        path: str,
        json_body: Any,
        *,
        encrypt_body: bool = True,
        auth: bool = True,
    ) -> Any:
        """发送 POST 请求。

        Args:
            path: API 路径。
            json_body: JSON 请求体。
            encrypt_body: 是否加密请求体，默认 True。
            auth: 是否需要认证。

        Returns:
            解析后的响应数据。
        """
        return self._request(
            "POST", path,
            json_body=json_body,
            encrypt_body=encrypt_body,
            auth=auth,
        )

    # ─────────────────────────────────
    # 业务 API 方法
    # ─────────────────────────────────

    def license(self, device_code: Optional[str] = None) -> Any:
        """查询授权信息。

        GET /api/v1/license?device_code=<code>

        Args:
            device_code: 设备码，None 则自动加载。

        Returns:
            授权信息响应。
        """
        dc = device_code if device_code is not None else load_device_code()
        q = urllib.parse.urlencode({"device_code": dc}) if dc else ""
        path = f"/api/v1/license?{q}" if q else "/api/v1/license"
        return self.get(path)

    def switch(
        self,
        *,
        device_code: Optional[str] = None,
        force_takeover: bool = False,
        extra: Optional[Dict] = None,
    ) -> Any:
        """请求换号（获取新账号）。

        POST /api/v1/switch（请求体加密）

        Args:
            device_code: 设备码，None 则自动加载。
            force_takeover: 是否强制接管。
            extra: 额外请求体字段。

        Returns:
            换号响应（包含新账号信息）。

        Raises:
            ValueError: 如果设备码缺失。
        """
        dc = device_code if device_code is not None else load_device_code()
        if not dc:
            raise ValueError("device_code missing")

        body: Dict[str, Any] = {
            "device_code": dc,
            "force_takeover": bool(force_takeover),
        }
        if extra:
            body.update(extra)
        return self.post("/api/v1/switch", body, encrypt_body=True)

    def ui_config(self) -> Any:
        """获取 UI 配置。

        GET /api/v1/ui-config

        Returns:
            UI 配置响应。
        """
        return self.get("/api/v1/ui-config")

    def notice(self) -> Any:
        """获取公告信息。

        GET /api/v1/notice

        Returns:
            公告响应。
        """
        return self.get("/api/v1/notice")

    def activate_card(
        self,
        card_key: str,
        device_code: Optional[str] = None,
    ) -> Any:
        """激活卡密。

        POST /api/v1/cards/activate（请求体加密）
        字段：card_key（常量证据）

        Args:
            card_key: 卡密字符串。
            device_code: 设备码，None 则自动加载。

        Returns:
            激活响应。
        """
        dc = device_code if device_code is not None else load_device_code()
        body: Dict[str, Any] = {"card_key": str(card_key).strip()}
        if dc:
            body["device_code"] = dc
        return self.post("/api/v1/cards/activate", body, encrypt_body=True)

    def change_password(self, old_password: str, new_password: str) -> Any:
        """修改密码。

        POST /api/v1/auth/change-password（请求体加密）
        字段：old_password / new_password

        Args:
            old_password: 旧密码。
            new_password: 新密码。

        Returns:
            修改结果响应。
        """
        return self.post(
            "/api/v1/auth/change-password",
            {
                "old_password": str(old_password),
                "new_password": str(new_password),
            },
            encrypt_body=True,
        )

    def login(
        self,
        username: str,
        password: str,
        *,
        force_takeover: bool = False,
    ) -> Any:
        """用户登录。

        POST /api/v1/auth/login（请求体加密，无需认证头）

        Args:
            username: 用户名。
            password: 密码。
            force_takeover: 是否强制接管。

        Returns:
            登录响应（包含 token、user 等）。
        """
        body: Dict[str, Any] = {
            "username": str(username).strip(),
            "password": str(password),
            "force_takeover": bool(force_takeover),
        }
        dc = load_device_code()
        if dc:
            body["device_code"] = dc
        return self.post("/api/v1/auth/login", body, encrypt_body=True, auth=False)

    def register(
        self,
        username: str,
        password: str,
        *,
        force_takeover: bool = False,
    ) -> Any:
        """用户注册。

        POST /api/v1/auth/register（请求体加密，无需认证头）
        字段同 login（常量证据）

        Args:
            username: 用户名。
            password: 密码。
            force_takeover: 是否强制接管。

        Returns:
            注册响应。
        """
        body: Dict[str, Any] = {
            "username": str(username).strip(),
            "password": str(password),
            "force_takeover": bool(force_takeover),
        }
        dc = load_device_code()
        if dc:
            body["device_code"] = dc
        return self.post("/api/v1/auth/register", body, encrypt_body=True, auth=False)

    def switch_history(self) -> Any:
        """获取换号历史记录。

        GET /api/v1/switch/history

        Returns:
            换号历史响应，包含 items 列表。
        """
        return self.get("/api/v1/switch/history")

    def notifications_pull(self) -> Any:
        """拉取通知列表。

        GET /api/v1/notifications/pull

        Returns:
            通知列表响应。
        """
        return self.get("/api/v1/notifications/pull")

    def notifications_ack(self, notification_id: Any) -> Any:
        """确认通知（标记已读）。

        POST /api/v1/notifications/ack（请求体加密）

        Args:
            notification_id: 通知 ID。

        Returns:
            确认响应。
        """
        return self.post(
            "/api/v1/notifications/ack",
            {"notification_id": notification_id},
            encrypt_body=True,
        )

    def cursor_version_config(self) -> Any:
        """获取 Cursor 版本配置。

        GET /api/v1/config/cursor-version

        Returns:
            版本配置响应。
        """
        return self.get("/api/v1/config/cursor-version")

    def client_update(self) -> Any:
        """检查客户端更新。

        GET /api/v1/update

        Returns:
            更新信息响应。
        """
        return self.get("/api/v1/update")

    def current_quota_from_history(
        self,
        email: Optional[str] = None,
    ) -> Dict[str, Any]:
        """从换号历史中获取当前额度信息。

        用换号历史匹配当前邮箱，取额度百分比/文案。

        Args:
            email: 当前邮箱地址，None 则取最新一条。

        Returns:
            额度信息字典，包含：
            - email: 邮箱
            - quota_usage_percent: 用量百分比
            - quota_auto_percent: 自动模式百分比
            - remain_label: 剩余量文案
            - should_switch: 是否应换号
            - usage_full / quota_full: 是否已满
        """
        hist = self.switch_history()
        items = (hist or {}).get("items") if isinstance(hist, dict) else None
        if not isinstance(items, list) or not items:
            return {}

        # 尝试按邮箱匹配
        hit = None
        if email:
            hit = next(
                (i for i in items if isinstance(i, dict) and i.get("email") == email),
                None,
            )
        # 未匹配则取最新一条
        if hit is None:
            hit = items[0] if isinstance(items[0], dict) else None
        if not isinstance(hit, dict):
            return {}

        return {
            "email": hit.get("email"),
            "quota_usage_percent": hit.get("quota_usage_percent"),
            "quota_auto_percent": hit.get("quota_auto_percent"),
            "remain_label": hit.get("remain_label"),
            "should_switch": hit.get("should_switch"),
            "usage_full": hit.get("usage_full"),
            "quota_full": hit.get("quota_full"),
        }


# ─────────────────────────────────────────────
# 5. 辅助函数
# ─────────────────────────────────────────────

def create_client(
    token: Optional[str] = None,
    base_url: Optional[str] = None,
) -> ApiClient:
    """创建 API 客户端实例。

    便捷函数，自动从本地配置读取 token 和 base_url。

    Args:
        token: 访问令牌，None 则从 auth.json 读取。
        base_url: API 基础 URL，None 则从 config.json 读取。

    Returns:
        配置好的 ApiClient 实例。
    """
    if token is None:
        auth = load_auth()
        token = auth.get("token", "")
    return ApiClient(base_url=base_url, token=token)


def is_authenticated() -> bool:
    """检查当前是否已登录（有有效 token）。

    Returns:
        True 表示已登录。
    """
    auth = load_auth()
    token = auth.get("token", "")
    return bool(token and len(token) > 10)


def get_current_user() -> Dict[str, Any]:
    """获取当前登录用户信息。

    Returns:
        用户信息字典；未登录返回空字典。
    """
    auth = load_auth()
    return {
        "username": auth.get("username", ""),
        "user_id": auth.get("user_id"),
        "token": auth.get("token", ""),
        "license_expires_at": auth.get("license_expires_at"),
        "is_client_admin": auth.get("is_client_admin", False),
    }


def clear_auth() -> bool:
    """清除本地认证信息。

    Returns:
        True 表示成功清除。
    """
    try:
        auth_path = Path.home() / ".cursor-switch-assistant" / "auth.json"
        if auth_path.exists():
            auth_path.write_text("{}", encoding="utf-8")
        return True
    except Exception:
        return False


def get_device_info() -> Dict[str, Any]:
    """获取设备信息。

    Returns:
        设备信息字典。
    """
    return {
        "device_code": load_device_code(),
        "platform": "windows",
        "arch": "x86_64",
        "client_version": APP_VERSION,
    }
