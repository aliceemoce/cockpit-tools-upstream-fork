# -*- coding: utf-8 -*-
"""
虚备（CursorXuBei）全局常量定义模块
====================================

本模块集中管理所有硬编码常量，包括：
  - 服务器地址与 API 版本
  - 加密/签名密钥
  - 文件路径模板
  - 无感服务端口列表
  - 注入标记（marker）字符串
  - 用量检测阈值
  - UI 按钮映射表

来源证据：
  - Nuitka 还原的 api_client.py / api_crypto.py / api_sign.py
  - 本机 ~/.cursor-switch-assistant/ 目录结构
  - 注入 JS 载荷中的标记注释
"""
from __future__ import annotations

from pathlib import Path
from typing import Any

# ─────────────────────────────────────────────
# 1. 服务器与版本
# ─────────────────────────────────────────────

#: 默认 API 基础地址（从 api_client.py DEFAULT_BASE 提取）
DEFAULT_BASE_URL: str = "http://8.218.192.157:80"

#: 客户端版本号（对齐原版 13.3.7）
APP_VERSION: str = "13.3.7"

#: 注入载荷版本号（从 cursor_injector.py WXV 提取）
INJECT_PAYLOAD_VERSION: str = "13.3.6-re"

# ─────────────────────────────────────────────
# 2. 加密与签名密钥
# ─────────────────────────────────────────────

#: AES-128-CBC 加密密钥种子（从 api_crypto.py CRYPTO_SECRET 提取）
#: 经 SHA-256 哈希后取前 16 字节作为 AES 密钥
CRYPTO_SECRET: str = "CxDiscovery2026AesKX"

#: HMAC-SHA256 签名客户端密钥（从 api_sign.py CLIENT_KEY 提取）
CLIENT_KEY: str = "CxDiscovery2026SignK"

#: 签名算法标识（从 api_sign.py SIGN_ALG 提取）
SIGN_ALG: str = "hmac-sha256"

# ─────────────────────────────────────────────
# 3. 本地文件路径
# ─────────────────────────────────────────────

#: 用户主目录
_HOME: Path = Path.home()

#: 助手配置根目录
CONFIG_DIR: Path = _HOME / ".cursor-switch-assistant"

#: 无限助手数据目录
WUXIAN_DIR: Path = _HOME / ".wuxian-assistant"

#: 客户端配置文件路径
CONFIG_PATH: Path = CONFIG_DIR / "config.json"

#: 设备码文件路径
DEVICE_PATH: Path = CONFIG_DIR / "device.json"

#: 认证信息文件路径
AUTH_PATH: Path = CONFIG_DIR / "auth.json"

#: Cursor 安装偏好文件路径
INSTALL_PREF_PATH: Path = CONFIG_DIR / "cursor_install.json"

#: 无感服务状态文件路径
STATE_PATH: Path = WUXIAN_DIR / "seamless_state.json"

#: 自动换号偏好文件路径
AUTO_SWITCH_PREF_PATH: Path = WUXIAN_DIR / "auto_switch_pref.json"

#: 管家 UI 综合偏好（机器码重置 / 换号后续聊等）
GUI_PREFS_PATH: Path = WUXIAN_DIR / "gui_prefs.json"

#: 自动换号审计日志路径
AUDIT_PATH: Path = WUXIAN_DIR / "auto_switch_audit.jsonl"

#: 聊天备份目录
CHAT_BACKUP_DIR: Path = WUXIAN_DIR / "chat_backups"

#: 网络设置备份路径
NETWORK_BACKUP_PATH: Path = WUXIAN_DIR / "network_settings_backup.json"

# ─────────────────────────────────────────────
# 4. 无感服务端口
# ─────────────────────────────────────────────

#: 无感 HTTP 服务候选端口列表（从 seamless_server.py DEFAULT_PORTS 提取）
#: 按优先级排列：14520-14524 为原版端口，35420-35424 为备用端口
DEFAULT_SEAMLESS_PORTS: list[int] = [
    14520, 14521, 14522, 14523, 14524,
    35420, 35421, 35422, 35423, 35424,
]

# ─────────────────────────────────────────────
# 5. 注入标记（Marker）字符串
# ─────────────────────────────────────────────

#: i0 注入标记 —— 关闭 _showNotification 完整性弹窗
I0_INJECTED: str = "_showNotification(){return;/*i0*/const e="

#: i0 原始干净代码
I0_CLEAN: str = "_showNotification(){const e="

#: i1 注入锚点 —— 在 database.getItems 之后插入 store 绑定 + toast
ANCHOR_I1: str = "this.cache=await this.database.getItems()))"

#: checksum 原始代码
CHECKSUM_CLEAN: str = (
    'header.set("x-cursor-checksum",t===void 0'
    "?`${q}${e}`:`${q}${e}/${t}`)"
)

#: main.js getMachineId 原始代码
MAIN_MID_CLEAN: str = "async getMachineId(){return this._telemetryService.machineId}"

#: main.js getMacMachineId 原始代码
MAIN_MAC_CLEAN: str = "async getMacMachineId(){return this._telemetryService.macMachineId}"

# ─────────────────────────────────────────────
# 6. 用量检测
# ─────────────────────────────────────────────

#: Cursor 用量查询 API 主机名
USAGE_HOST: str = "api2.cursor.sh"

#: Cursor 用量查询 gRPC-Web 路径
USAGE_GRPC_PATH: str = "/aiserver.v1.DashboardService/GetCurrentPeriodUsage"

#: 用量查询完整 URL
USAGE_URL: str = f"https://{USAGE_HOST}{USAGE_GRPC_PATH}"

#: 默认换号阈值（百分比），达到此值触发自动换号
DEFAULT_USAGE_THRESHOLD: float = 90.0

#: 聊天备份文件大小上限（512 MiB），超过则跳过备份
DEFAULT_MAX_BACKUP_BYTES: int = 512 * 1024 * 1024

# ─────────────────────────────────────────────
# 7. Cursor 数据目录
# ─────────────────────────────────────────────

#: Cursor 用户数据根目录（%APPDATA%/Cursor）
CURSOR_APPDATA: Path = Path(
    __import__("os").environ.get("APPDATA", "")
) / "Cursor"

#: Cursor 用户配置目录
CURSOR_USER_DIR: Path = CURSOR_APPDATA / "User"

#: Cursor 全局存储目录
CURSOR_GLOBAL_STORAGE: Path = CURSOR_USER_DIR / "globalStorage"

#: Cursor 设置文件路径
CURSOR_SETTINGS_PATH: Path = CURSOR_USER_DIR / "settings.json"

#: Cursor 状态数据库路径
CURSOR_VSCDB_PATH: Path = CURSOR_GLOBAL_STORAGE / "state.vscdb"

# ─────────────────────────────────────────────
# 8. 网络设置键名
# ─────────────────────────────────────────────

#: Cursor settings.json 中与网络/代理相关的配置键
NETWORK_KEYS: tuple[str, ...] = (
    "http.proxy",
    "http.proxySupport",
    "http.proxyStrictSSL",
    "http.noProxy",
    "http.proxyAuthorization",
)

# ─────────────────────────────────────────────
# 9. 按钮/功能映射表
# ─────────────────────────────────────────────

#: UI 按钮定义列表（从 button_map.py BUTTON_MAP 提取）
#: 每个按钮包含：ui（显示名）、evidence（逆向证据）、action（对应函数）、status（实现状态）
BUTTON_MAP: list[dict[str, Any]] = [
    {
        "ui": "注入（无感 Basic）",
        "evidence": [
            "u注入 JS 代码。pro=False 仅 Basic 无感换号",
            "tu注入成功（无感换号 + ExtHost 指纹），重启 Cursor 后生效",
            "live: /*i0*/ /*i1s*/ /*i2s*//*wxv=*/ /*wxCsum*/ /*wxEhS*/ main.__cs_mid",
        ],
        "action": "xubei_re.cursor_injector.inject",
        "status": "已实现 Basic；Pro 未实现",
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
    },
    {
        "ui": "换号 / 获取账号",
        "evidence": [
            "抓包 POST /api/v1/switch + HMAC/AES",
            "写入 seamless_state / wx_* / storage / vscdb",
        ],
        "action": "api_client.switch + switch_flow.apply_account",
        "status": "已实现并验收",
    },
    {
        "ui": "启动本地无感服务",
        "evidence": [
            "u已启动本地无感服务 (端口",
            "service=wuxian-assistant；注入脚本轮询 14520–14524",
        ],
        "action": "seamless_server.serve",
        "status": "已实现",
    },
    {
        "ui": "查授权 / license",
        "evidence": ["GET /api/v1/license 抓包还原"],
        "action": "api_client.license",
        "status": "已实现",
    },
    {
        "ui": "卡密激活",
        "evidence": ["u激活卡密", "Fu未激活卡密…"],
        "action": None,
        "status": "未实现（缺完整激活 API 流程页）",
    },
    {
        "ui": "Pro 注入",
        "evidence": ["u注入 JS 代码。pro=True 含 Pro 补丁", "Pro 注入检测：Anthropic"],
        "action": None,
        "status": "未实现",
    },
]

# ─────────────────────────────────────────────
# 10. 错误提示文案
# ─────────────────────────────────────────────

#: Cursor 运行时拒绝写盘提示
LIVE_WRITE_REFUSED_MSG: str = (
    "检测到 Cursor 仍在运行：拒绝在运行中热改安装目录 JS（那会弄挂全部窗口）。"
    "对齐原版：仅首次注入会关程序后再写盘；已注入后的无感换号走热替换，不再改 workbench。"
    "请先完全退出 Cursor 后再点注入/还原（首次注入）；或只用无感换号。"
)

# ─────────────────────────────────────────────
# 11. 环境变量键名
# ─────────────────────────────────────────────

#: 保留控制台的环境变量标志（调试用）
ENV_KEEP_CONSOLE: str = "XUBEI_GUI_KEEP_CONSOLE"

#: 无控制台模式标志
ENV_NO_CONSOLE: str = "XUBEI_GUI_NO_CONSOLE"

#: 聊天备份大小限制环境变量
ENV_BACKUP_MAX_BYTES: str = "WUXIAN_CHAT_BACKUP_MAX_BYTES"

# ─────────────────────────────────────────────
# 12. API 路径常量
# ─────────────────────────────────────────────

#: API 版本前缀
API_VERSION_PREFIX: str = "/api/v1"

#: ping 接口路径
API_PING_PATH: str = f"{API_VERSION_PREFIX}/ping"

#: license 接口路径
API_LICENSE_PATH: str = f"{API_VERSION_PREFIX}/license"

#: switch 接口路径
API_SWITCH_PATH: str = f"{API_VERSION_PREFIX}/switch"

#: 登录接口路径
API_LOGIN_PATH: str = f"{API_VERSION_PREFIX}/auth/login"

#: 注册接口路径
API_REGISTER_PATH: str = f"{API_VERSION_PREFIX}/auth/register"

#: 修改密码接口路径
API_CHANGE_PASSWORD_PATH: str = f"{API_VERSION_PREFIX}/auth/change-password"

#: 卡密激活接口路径
API_ACTIVATE_CARD_PATH: str = f"{API_VERSION_PREFIX}/cards/activate"

#: UI 配置接口路径
API_UI_CONFIG_PATH: str = f"{API_VERSION_PREFIX}/ui-config"

#: 公告接口路径
API_NOTICE_PATH: str = f"{API_VERSION_PREFIX}/notice"

#: 换号历史接口路径
API_SWITCH_HISTORY_PATH: str = f"{API_VERSION_PREFIX}/switch/history"

#: 通知拉取接口路径
API_NOTIFICATIONS_PULL_PATH: str = f"{API_VERSION_PREFIX}/notifications/pull"

#: 通知确认接口路径
API_NOTIFICATIONS_ACK_PATH: str = f"{API_VERSION_PREFIX}/notifications/ack"

#: Cursor 版本配置接口路径
API_CURSOR_VERSION_CONFIG_PATH: str = f"{API_VERSION_PREFIX}/config/cursor-version"

#: 客户端更新接口路径
API_CLIENT_UPDATE_PATH: str = f"{API_VERSION_PREFIX}/update"

# ─────────────────────────────────────────────
# 13. 无感服务 API 路径
# ─────────────────────────────────────────────

#: 无感服务 ping 路径
SEAMLESS_PING_PATH: str = "/api/ping"

#: 无感服务获取 token 路径
SEAMLESS_GET_TOKEN_PATH: str = "/api/get-token"

#: 无感服务确认新账号路径
SEAMLESS_ACK_NEW_PATH: str = "/api/ack-new"

#: 无感服务限流检查路径
SEAMLESS_RATELIMIT_CHECK_PATH: str = "/api/ratelimit-check"

#: 无感服务用量检查路径
SEAMLESS_CHECK_USAGE_PATH: str = "/api/check-usage"

#: 无感服务自动换号路径
SEAMLESS_AUTO_SWITCH_PATH: str = "/api/auto-switch"

# ─────────────────────────────────────────────
# 14. 文件扩展名和标记
# ─────────────────────────────────────────────

#: 备份文件扩展名
BACKUP_EXTENSION: str = ".bak"

#: 临时文件扩展名
TEMP_EXTENSION: str = ".tmp"

#: 注入标记前缀
INJECT_MARKER_PREFIX: str = "/*"

#: 注入标记后缀
INJECT_MARKER_SUFFIX: str = "*/"

#: workbench 注入标记集合
WORKBENCH_MARKERS: tuple[str, ...] = (
    "/*i0*/",
    "/*i1s*/",
    "/*i1e*/",
    "/*i2s*/",
    "/*i2e*/",
    "/*wxCsum*/",
)

#: exthost 注入标记集合
EXTHOST_MARKERS: tuple[str, ...] = (
    "/*wxEhS*/",
    "/*wxEhE*/",
)

# ─────────────────────────────────────────────
# 15. 默认值和限制
# ─────────────────────────────────────────────

#: HTTP 请求默认超时（秒）
DEFAULT_HTTP_TIMEOUT: float = 45.0

#: ping 请求超时（秒）
PING_TIMEOUT: float = 15.0

#: SQLite 连接超时（秒）
SQLITE_TIMEOUT: float = 2.0

#: 端口探测超时（秒）
PORT_PROBE_TIMEOUT: float = 0.2

#: 服务启动验证超时（秒）
SERVICE_VERIFY_TIMEOUT: float = 2.0

#: 审计日志默认读取行数
DEFAULT_AUDIT_LINES: int = 100

#: 换号历史默认条数
DEFAULT_HISTORY_LIMIT: int = 10

# ─────────────────────────────────────────────
# 16. 日志与调试
# ─────────────────────────────────────────────

#: 日志格式
LOG_FORMAT: str = "%(asctime)s [%(name)s] %(levelname)s: %(message)s"

#: 日志日期格式
LOG_DATE_FORMAT: str = "%Y-%m-%d %H:%M:%S"

#: 默认日志级别
DEFAULT_LOG_LEVEL: str = "INFO"

# ─────────────────────────────────────────────
# 17. 文件权限与属性
# ─────────────────────────────────────────────

#: JSON 文件编码
JSON_ENCODING: str = "utf-8"

#: JSON 缩进空格数
JSON_INDENT: int = 2

#: 是否确保 ASCII 编码
JSON_ENSURE_ASCII: bool = False

# ─────────────────────────────────────────────
# 18. 版本信息
# ─────────────────────────────────────────────

#: 重建版本号
RESTORED_VERSION: str = "13.3.6-re"

#: 原版版本号
ORIGINAL_VERSION: str = "13.3.6"

#: 重建日期
RESTORED_DATE: str = "2026-09-07"

#: 重建来源
RESTORED_SOURCE: str = "Nuitka reverse engineering"

# ─────────────────────────────────────────────
# 19. 错误消息模板
# ─────────────────────────────────────────────

#: 加密失败消息
ERR_CRYPTO_ENCRYPT_FAILED: str = "加密失败: 无法生成有效的 AES 密文"

#: 解密失败消息
ERR_CRYPTO_DECRYPT_FAILED: str = "解密失败: 数据损坏或密钥不匹配"

#: 签名验证失败消息
ERR_SIGN_VERIFY_FAILED: str = "签名验证失败: 请求可能被篡改"

#: API 请求超时消息
ERR_API_TIMEOUT: str = "API 请求超时: 服务器无响应"

#: 注入文件未找到消息
ERR_INJECT_FILE_NOT_FOUND: str = "注入失败: 未找到目标 JS 文件"

#: 无感服务启动失败消息
ERR_SEAMLESS_START_FAILED: str = "无感服务启动失败: 端口可能被占用"

#: 换号失败消息
ERR_SWITCH_FAILED: str = "自动换号失败: 请检查网络连接"

#: 数据库备份失败消息
ERR_DB_BACKUP_FAILED: str = "数据库备份失败: 文件可能被锁定"

# ─────────────────────────────────────────────
# 20. Cursor 域名与 URL 模式
# ─────────────────────────────────────────────

#: Cursor API 主域名
CURSOR_API_DOMAIN: str = "api2.cursor.sh"

#: Cursor 官网域名
CURSOR_WEB_DOMAIN: str = "www.cursor.com"

#: Cursor 认证域名列表
CURSOR_AUTH_DOMAINS: tuple[str, ...] = (
    "cursor.sh",
    "cursor.com",
    "cursor.so",
    "api2.cursor.sh",
)

#: 用量检测相关的 URL 路径模式
USAGE_URL_PATTERNS: tuple[str, ...] = (
    "aiserver",
    "chat",
    "completion",
    "agent",
    "/api/auth",
    "/api/usage",
)

# ─────────────────────────────────────────────
# 21. HTTP 状态码常量
# ─────────────────────────────────────────────

#: 成功
HTTP_OK: int = 200

#: 已创建
HTTP_CREATED: int = 201

#: 未授权
HTTP_UNAUTHORIZED: int = 401

#: 禁止访问
HTTP_FORBIDDEN: int = 403

#: 未找到
HTTP_NOT_FOUND: int = 404

#: 请求过多（限速）
HTTP_TOO_MANY_REQUESTS: int = 429

#: 服务器内部错误
HTTP_INTERNAL_ERROR: int = 500

#: 服务不可用
HTTP_UNAVAILABLE: int = 503
