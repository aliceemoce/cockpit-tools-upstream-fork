# -*- coding: utf-8 -*-
"""
虚备（CursorXuBei）AES-128-CBC 请求体加解密模块
===================================================

本模块实现与虚备服务端通信时的请求体加密与响应体解密。

加密流程：
  1. 将密钥种子（CRYPTO_SECRET）经 SHA-256 哈希后取前 16 字节 → AES-128 密钥
  2. 生成 16 字节随机 IV
  3. 对明文做 PKCS7 填充
  4. AES-128-CBC 加密
  5. 将 IV + 密文拼接后 Base64 编码 → 最终密文字符串

解密流程为上述逆过程。

来源证据：
  - Nuitka 还原的 api_crypto.py（33 行核心代码）
  - 密钥种子 "CxDiscovery2026AesKX" 从二进制常量段提取
  - 加密模式 AES-128-CBC 从 PyCryptodome 调用链确认
"""
from __future__ import annotations

import base64
import hashlib
import json
import logging
from typing import Any, Dict, Optional, Union

from Crypto.Cipher import AES
from Crypto.Util.Padding import pad, unpad

from .constants import CRYPTO_SECRET

# ─────────────────────────────────────────────
# 模块级日志
# ─────────────────────────────────────────────
logger = logging.getLogger(__name__)


# ─────────────────────────────────────────────
# 1. AES 密钥派生
# ─────────────────────────────────────────────

def derive_aes_key(secret: str = CRYPTO_SECRET) -> bytes:
    """从密钥种子派生 AES-128 密钥。

    算法：SHA-256(secret.encode('utf-8'))[:16]
    即取 SHA-256 哈希的前 16 字节（128 位），恰好满足 AES-128 要求。

    Args:
        secret: 密钥种子字符串，默认使用 CRYPTO_SECRET 常量。

    Returns:
        16 字节的 AES 密钥。

    Example:
        >>> key = derive_aes_key()
        >>> len(key)
        16
    """
    digest = hashlib.sha256(secret.encode("utf-8")).digest()
    return digest[:16]


# ─────────────────────────────────────────────
# 2. 底层加密/解密
# ─────────────────────────────────────────────

def aes_encrypt(
    plaintext: bytes,
    secret: str = CRYPTO_SECRET,
) -> str:
    """AES-128-CBC 加密。

    流程：
      1. 生成 16 字节随机 IV（secrets.token_bytes）
      2. 对明文做 PKCS7 填充至 16 字节对齐
      3. AES-128-CBC 加密
      4. 返回 Base64(IV + 密文)

    Args:
        plaintext: 待加密的明文字节。
        secret: 密钥种子，默认使用 CRYPTO_SECRET。

    Returns:
        Base64 编码的密文字符串（IV + 密文拼接后编码）。

    Raises:
        ValueError: 如果 plaintext 为空。
    """
    if not plaintext:
        raise ValueError("plaintext 不能为空")

    # 生成随机初始化向量
    import secrets
    iv: bytes = secrets.token_bytes(16)

    # 派生 AES 密钥
    key: bytes = derive_aes_key(secret)

    # PKCS7 填充 + AES-CBC 加密
    padded = pad(plaintext, AES.block_size)  # block_size = 16
    cipher = AES.new(key, AES.MODE_CBC, iv=iv)
    ciphertext: bytes = cipher.encrypt(padded)

    # IV + 密文 → Base64
    combined = iv + ciphertext
    return base64.b64encode(combined).decode("ascii")


def aes_decrypt(
    ciphertext_b64: str,
    secret: str = CRYPTO_SECRET,
) -> bytes:
    """AES-128-CBC 解密。

    流程：
      1. Base64 解码 → 提取前 16 字节为 IV，其余为密文
      2. AES-128-CBC 解密
      3. PKCS7 去填充

    Args:
        ciphertext_b64: Base64 编码的密文字符串。
        secret: 密钥种子，默认使用 CRYPTO_SECRET。

    Returns:
        解密后的明文字节。

    Raises:
        ValueError: 如果密文格式无效。
        Exception: 如果解密失败（密钥错误 / 填充错误等）。
    """
    # Base64 解码
    raw: bytes = base64.b64decode(ciphertext_b64)
    if len(raw) < 32:
        raise ValueError("密文太短，格式无效")

    # 拆分 IV 和密文
    iv: bytes = raw[:16]
    ct: bytes = raw[16:]

    # 派生密钥并解密
    key: bytes = derive_aes_key(secret)
    cipher = AES.new(key, AES.MODE_CBC, iv=iv)
    padded_pt: bytes = cipher.decrypt(ct)

    # PKCS7 去填充
    return unpad(padded_pt, AES.block_size)


# ─────────────────────────────────────────────
# 3. JSON 级别加密/解密
# ─────────────────────────────────────────────

def encrypt_json(
    data: Any,
    secret: str = CRYPTO_SECRET,
) -> Dict[str, str]:
    """将任意 JSON 可序列化对象加密为 {"data": "<b64>"} 格式。

    流程：
      1. 将 data 序列化为紧凑 JSON（无空格、无 ASCII 转义）
      2. 编码为 UTF-8 字节
      3. 调用 aes_encrypt 加密
      4. 返回 {"data": "<加密后的 Base64 字符串>"}

    Args:
        data: 任意 JSON 可序列化对象。
        secret: 密钥种子。

    Returns:
        包含 "data" 键的字典，值为 Base64 密文。

    Example:
        >>> result = encrypt_json({"username": "test"})
        >>> "data" in result
        True
    """
    # 紧凑序列化 → UTF-8 字节
    raw_json = json.dumps(data, ensure_ascii=False, separators=(",", ":"))
    raw_bytes = raw_json.encode("utf-8")

    # 加密
    encrypted_b64 = aes_encrypt(raw_bytes, secret)

    return {"data": encrypted_b64}


def decrypt_json(
    payload: Union[Dict[str, Any], str],
    secret: str = CRYPTO_SECRET,
) -> Any:
    """解密 {"data": "<b64>"} 格式的加密 JSON 载荷。

    支持两种输入：
      - 字典：从 "data" 键提取 Base64 密文
      - 字符串：直接作为 Base64 密文

    Args:
        payload: 加密的载荷（字典或 Base64 字符串）。
        secret: 密钥种子。

    Returns:
        解密并反序列化后的 Python 对象。

    Raises:
        ValueError: 如果 payload 中缺少 "data" 字段。
        Exception: 如果解密或 JSON 解析失败。
    """
    # 确定 Base64 密文字符串
    if isinstance(payload, str):
        b64_text = payload
    else:
        if "data" not in payload:
            raise ValueError("missing encrypted data field")
        b64_text = payload["data"]

    # 解密 → 解析 JSON
    decrypted_bytes = aes_decrypt(b64_text, secret)
    decrypted_str = decrypted_bytes.decode("utf-8")
    return json.loads(decrypted_str)


# ─────────────────────────────────────────────
# 4. 辅助函数
# ─────────────────────────────────────────────

def try_decrypt_json(
    payload: Union[Dict[str, Any], str],
    secret: str = CRYPTO_SECRET,
) -> Any:
    """安全地尝试解密 JSON 载荷，失败时返回原始数据。

    用于处理「混合载荷」场景：服务端有时返回加密数据，
    有时返回明文 JSON。本函数先尝试解密，失败则原样返回。

    Args:
        payload: 可能是加密的载荷。
        secret: 密钥种子。

    Returns:
        解密后的对象，或原始 payload（如果解密失败）。
    """
    try:
        return decrypt_json(payload, secret)
    except Exception:
        return payload


def is_encrypted_payload(obj: Any) -> bool:
    """判断一个对象是否为加密载荷格式。

    加密载荷特征：字典类型，包含 "data" 键，且 "data" 值为
    看起来像 Base64 的字符串（长度 >= 32 且仅含 Base64 字符）。

    Args:
        obj: 待检查的对象。

    Returns:
        True 如果看起来像加密载荷。
    """
    if not isinstance(obj, dict):
        return False
    data = obj.get("data")
    if not isinstance(data, str) or len(data) < 32:
        return False
    # 简单检查：是否只包含 Base64 合法字符
    import re
    return bool(re.match(r'^[A-Za-z0-9+/=]+$', data))


# ─────────────────────────────────────────────
# 5. 加密工具类
# ─────────────────────────────────────────────

class CryptoHelper:
    """加密操作辅助类。

    提供便捷的加密/解密方法，可预配置密钥。
    """
    
    def __init__(self, secret: str = CRYPTO_SECRET):
        """初始化加密助手。
        
        Args:
            secret: 密钥种子，默认使用 CRYPTO_SECRET。
        """
        self.secret = secret
        self._key: Optional[bytes] = None
    
    @property
    def key(self) -> bytes:
        """获取派生的 AES 密钥（懒加载）。"""
        if self._key is None:
            self._key = derive_aes_key(self.secret)
        return self._key
    
    def encrypt_bytes(self, plaintext: bytes) -> str:
        """加密字节数据。
        
        Args:
            plaintext: 明文字节。
            
        Returns:
            Base64 编码的密文。
        """
        return aes_encrypt(plaintext, self.secret)
    
    def decrypt_bytes(self, ciphertext_b64: str) -> bytes:
        """解密字节数据。
        
        Args:
            ciphertext_b64: Base64 密文。
            
        Returns:
            解密后的明文字节。
        """
        return aes_decrypt(ciphertext_b64, self.secret)
    
    def encrypt_json(self, data: Any) -> Dict[str, str]:
        """加密 JSON 数据。
        
        Args:
            data: JSON 可序列化对象。
            
        Returns:
            加密后的字典 {"data": "<b64>"}。
        """
        return encrypt_json(data, self.secret)
    
    def decrypt_json(self, payload: Union[Dict[str, Any], str]) -> Any:
        """解密 JSON 载荷。
        
        Args:
            payload: 加密的载荷。
            
        Returns:
            解密后的对象。
        """
        return decrypt_json(payload, self.secret)
    
    def encrypt_string(self, text: str) -> str:
        """加密字符串。
        
        Args:
            text: 明文字符串。
            
        Returns:
            Base64 编码的密文。
        """
        return self.encrypt_bytes(text.encode("utf-8"))
    
    def decrypt_string(self, ciphertext_b64: str) -> str:
        """解密字符串。
        
        Args:
            ciphertext_b64: Base64 密文。
            
        Returns:
            解密后的字符串。
        """
        return self.decrypt_bytes(ciphertext_b64).decode("utf-8")


# ─────────────────────────────────────────────
# 6. 常量与配置
# ─────────────────────────────────────────────

#: AES 块大小（字节）
AES_BLOCK_SIZE: int = 16

#: Base64 编码字符集
BASE64_CHARS: str = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/"

#: 最小密文长度（Base64 编码后）
MIN_CIPHERTEXT_LENGTH: int = 32


def validate_base64(text: str) -> bool:
    """验证字符串是否为有效的 Base64 编码。
    
    Args:
        text: 待验证的字符串。
        
    Returns:
        True 表示有效。
    """
    if not text or len(text) < MIN_CIPHERTEXT_LENGTH:
        return False
    import re
    return bool(re.match(r'^[A-Za-z0-9+/=]+$', text))


def get_key_info(secret: str = CRYPTO_SECRET) -> Dict[str, Any]:
    """获取密钥信息。
    
    Args:
        secret: 密钥种子。
        
    Returns:
        密钥信息字典。
    """
    key = derive_aes_key(secret)
    return {
        "secret": secret,
        "key_length": len(key),
        "key_hex": key.hex(),
        "algorithm": "AES-128-CBC",
        "block_size": AES_BLOCK_SIZE,
    }
