# -*- coding: utf-8 -*-
"""
虚备（CursorXuBei）HMAC-SHA256 请求签名模块
===============================================

本模块实现与虚备服务端通信时的 HTTP 请求签名机制。

签名流程：
  1. 生成时间戳（timestamp）和随机数（nonce）
  2. 将 method、path、body、timestamp、nonce、secret 按行拼接为签名原文
  3. 使用 HMAC-SHA256 + client_key 计算签名
  4. 将签名信息写入 HTTP 请求头

签名头字段：
  - X-Client-Key: 客户端密钥标识
  - X-Client-Version: 客户端版本号
  - X-Client-Platform: 平台标识（固定 "windows"）
  - X-Client-Arch: 架构标识（固定 "x86_64"）
  - X-Timestamp: 时间戳
  - X-Nonce: 随机数
  - X-Sign: HMAC-SHA256 签名值
  - X-Sign-Alg: 签名算法标识

来源证据：
  - Nuitka 还原的 api_sign.py（58 行核心代码）
  - 密钥 "CxDiscovery2026SignK" 从二进制常量段提取
  - 签名算法 HMAC-SHA256 从 hmac.new(..., hashlib.sha256) 调用确认
  - 签名原文格式从 build_sign_base 函数拼接顺序确认
"""
from __future__ import annotations

import hashlib
import hmac
import logging
import secrets
import time
from typing import Dict, Optional, Union

from .constants import CLIENT_KEY, SIGN_ALG, APP_VERSION

# ─────────────────────────────────────────────
# 模块级日志
# ─────────────────────────────────────────────
logger = logging.getLogger(__name__)


# ─────────────────────────────────────────────
# 1. 签名原文构建
# ─────────────────────────────────────────────

def build_sign_base(
    timestamp: str,
    nonce: str,
    method: str,
    path: str,
    body: str,
    secret: str = CLIENT_KEY,
) -> str:
    """构建签名原文（sign base string）。

    签名原文由以下字段按换行符拼接而成：
      - timestamp:  Unix 时间戳字符串
      - nonce:      随机数（32 位十六进制）
      - method:     HTTP 方法（大写）
      - path:       请求路径（含查询参数）
      - body:       请求体原文（空字符串如果没有 body）
      - secret:     客户端密钥

    Args:
        timestamp: Unix 时间戳字符串。
        nonce: 随机数字符串。
        method: HTTP 方法（GET/POST 等）。
        path: 请求路径。
        body: 请求体原文（可为空字符串）。
        secret: 客户端密钥，默认使用 CLIENT_KEY 常量。

    Returns:
        以换行符分隔的签名原文字符串。

    Example:
        >>> base = build_sign_base("1700000000", "abc123", "POST", "/api/v1/switch", "{}")
        >>> "\\n" in base
        True
    """
    # 确保 method 为大写
    method_upper = method.upper()

    # body 为空时使用空字符串（不是 None）
    body_str = body or ""

    # 按固定顺序用换行符拼接
    parts = [
        str(timestamp),
        str(nonce),
        method_upper,
        path,
        body_str,
        secret,
    ]
    return "\n".join(parts)


# ─────────────────────────────────────────────
# 2. 签名计算
# ─────────────────────────────────────────────

def compute_sign(
    timestamp: str,
    nonce: str,
    method: str,
    path: str,
    body: str = "",
    secret: str = CLIENT_KEY,
) -> str:
    """计算 HMAC-SHA256 签名。

    使用 client_key 作为 HMAC 密钥，对签名原文做 HMAC-SHA256 计算，
    返回十六进制摘要字符串。

    Args:
        timestamp: Unix 时间戳字符串。
        nonce: 随机数字符串。
        method: HTTP 方法。
        path: 请求路径。
        body: 请求体原文，默认空字符串。
        secret: HMAC 密钥（客户端密钥），默认使用 CLIENT_KEY。

    Returns:
        64 位十六进制 HMAC-SHA256 签名字符串。

    Example:
        >>> sig = compute_sign("1700000000", "abc123", "GET", "/api/v1/ping")
        >>> len(sig)
        64
    """
    # 构建签名原文
    sign_base = build_sign_base(timestamp, nonce, method, path, body, secret)

    # HMAC-SHA256 计算
    hmac_obj = hmac.new(
        secret.encode("utf-8"),
        sign_base.encode("utf-8"),
        hashlib.sha256,
    )
    return hmac_obj.hexdigest()


# ─────────────────────────────────────────────
# 3. 辅助函数
# ─────────────────────────────────────────────

def generate_nonce() -> str:
    """生成 32 位十六进制随机数。

    使用 secrets.token_bytes(16) 生成 16 字节随机数，
    编码为 32 位十六进制字符串。

    Returns:
        32 位十六进制随机数字符串。
    """
    return secrets.token_hex(16)


def get_timestamp(server_time: Optional[Union[int, float]] = None) -> str:
    """获取签名用的时间戳字符串。

    如果提供了服务器时间，则使用服务器时间（用于时钟同步）；
    否则使用本机当前时间。

    Args:
        server_time: 服务器 Unix 时间戳，None 表示使用本机时间。

    Returns:
        整数时间戳的字符串表示。
    """
    if server_time is None:
        return str(int(time.time()))
    return str(int(server_time))


# ─────────────────────────────────────────────
# 4. 签名头生成（主入口）
# ─────────────────────────────────────────────

def sign_headers(
    method: str,
    path: str,
    body: str = "",
    *,
    server_time: Optional[Union[int, float]] = None,
    client_version: str = APP_VERSION,
    secret: str = CLIENT_KEY,
) -> Dict[str, str]:
    """生成完整的请求签名头字典。

    这是本模块的主入口函数，生成可直接合并到 HTTP 请求头的字典。
    包含客户端标识、时间戳、随机数和 HMAC 签名。

    Args:
        method: HTTP 方法（GET/POST 等）。
        path: 请求路径（含查询参数）。
        body: 请求体原文，默认空字符串。
        server_time: 服务器时间戳（用于时钟同步），None 使用本机时间。
        client_version: 客户端版本号，默认使用 APP_VERSION。
        secret: 客户端密钥，默认使用 CLIENT_KEY。

    Returns:
        包含所有签名相关 HTTP 头的字典：
        {
            "X-Client-Key": "<密钥标识>",
            "X-Client-Version": "<版本号>",
            "X-Client-Platform": "windows",
            "X-Client-Arch": "x86_64",
            "X-Timestamp": "<时间戳>",
            "X-Nonce": "<随机数>",
            "X-Sign": "<HMAC-SHA256 签名>",
            "X-Sign-Alg": "hmac-sha256",
        }

    Example:
        >>> headers = sign_headers("GET", "/api/v1/ping")
        >>> "X-Sign" in headers
        True
        >>> headers["X-Client-Platform"]
        'windows'
    """
    # 生成时间戳和随机数
    ts: str = get_timestamp(server_time)
    nonce: str = generate_nonce()

    # 计算 HMAC 签名
    signature: str = compute_sign(ts, nonce, method, path, body, secret)

    # 组装签名头
    return {
        "X-Client-Key": secret,
        "X-Client-Version": client_version,
        "X-Client-Platform": "windows",
        "X-Client-Arch": "x86_64",
        "X-Timestamp": ts,
        "X-Nonce": nonce,
        "X-Sign": signature,
        "X-Sign-Alg": SIGN_ALG,
    }


# ─────────────────────────────────────────────
# 5. 签名验证（调试用）
# ─────────────────────────────────────────────

def verify_sign(
    method: str,
    path: str,
    body: str,
    timestamp: str,
    nonce: str,
    expected_sign: str,
    secret: str = CLIENT_KEY,
) -> bool:
    """验证请求签名是否正确（调试/测试用）。

    Args:
        method: HTTP 方法。
        path: 请求路径。
        body: 请求体原文。
        timestamp: 请求中的时间戳。
        nonce: 请求中的随机数。
        expected_sign: 待验证的签名值。
        secret: 客户端密钥。

    Returns:
        True 如果签名验证通过。
    """
    computed = compute_sign(timestamp, nonce, method, path, body, secret)
    return hmac.compare_digest(computed, expected_sign)


# ─────────────────────────────────────────────
# 6. 签名工具类
# ─────────────────────────────────────────────

class SignHelper:
    """签名操作辅助类。

    提供便捷的签名方法，可预配置客户端密钥和版本。
    """
    
    def __init__(
        self,
        secret: str = CLIENT_KEY,
        client_version: str = APP_VERSION,
    ):
        """初始化签名助手。
        
        Args:
            secret: 客户端密钥，默认使用 CLIENT_KEY。
            client_version: 客户端版本号，默认使用 APP_VERSION。
        """
        self.secret = secret
        self.client_version = client_version
    
    def sign_request(
        self,
        method: str,
        path: str,
        body: str = "",
    ) -> Dict[str, str]:
        """签名 HTTP 请求。
        
        Args:
            method: HTTP 方法。
            path: 请求路径。
            body: 请求体原文。
            
        Returns:
            签名头字典。
        """
        return sign_headers(
            method,
            path,
            body,
            secret=self.secret,
            client_version=self.client_version,
        )
    
    def verify_request(
        self,
        method: str,
        path: str,
        body: str,
        headers: Dict[str, str],
    ) -> bool:
        """验证 HTTP 请求签名。
        
        Args:
            method: HTTP 方法。
            path: 请求路径。
            body: 请求体原文。
            headers: HTTP 请求头字典。
            
        Returns:
            True 表示签名验证通过。
        """
        timestamp = headers.get("X-Timestamp", "")
        nonce = headers.get("X-Nonce", "")
        expected_sign = headers.get("X-Sign", "")
        if not timestamp or not nonce or not expected_sign:
            return False
        return verify_sign(
            method,
            path,
            body,
            timestamp,
            nonce,
            expected_sign,
            secret=self.secret,
        )
    
    def get_client_info(self) -> Dict[str, str]:
        """获取客户端标识信息。
        
        Returns:
            客户端信息字典。
        """
        return {
            "client_key": self.secret,
            "client_version": self.client_version,
            "platform": "windows",
            "arch": "x86_64",
        }


# ─────────────────────────────────────────────
# 7. 常量与配置
# ─────────────────────────────────────────────

#: 签名头字段名称
SIGN_HEADER_FIELDS: tuple[str, ...] = (
    "X-Client-Key",
    "X-Client-Version",
    "X-Client-Platform",
    "X-Client-Arch",
    "X-Timestamp",
    "X-Nonce",
    "X-Sign",
    "X-Sign-Alg",
)

#: Nonce 长度（字节）
NONCE_BYTES: int = 16

#: 签名长度（十六进制字符）
SIGN_LENGTH: int = 64


def validate_sign_headers(headers: Dict[str, str]) -> bool:
    """验证签名头是否包含所有必需字段。
    
    Args:
        headers: HTTP 请求头字典。
        
    Returns:
        True 表示包含所有必需字段。
    """
    for field in SIGN_HEADER_FIELDS:
        if field not in headers or not headers[field]:
            return False
    return True


def get_sign_info() -> Dict[str, Any]:
    """获取签名配置信息。
    
    Returns:
        签名信息字典。
    """
    return {
        "algorithm": SIGN_ALG,
        "client_key": CLIENT_KEY,
        "nonce_length": NONCE_BYTES * 2,
        "sign_length": SIGN_LENGTH,
        "header_fields": list(SIGN_HEADER_FIELDS),
    }
