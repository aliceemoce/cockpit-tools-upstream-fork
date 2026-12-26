"""重置 Cursor 机器标识 — 复用登录助手(totally_reset_cursor1.py)逻辑"""
from __future__ import annotations

import json
import os
import re
import sys
import tempfile
import time
import uuid
import hashlib
import sqlite3

# NOTE: 此文件从 .pyc 重建，中文注释/字符串从 bytecode 常量恢复。
# 原始反编译文件(machine_reset.py)因 UTF-16 编码损坏无法自动修复。


def _cursor_data_root() -> str:
    """返回 Cursor 应用数据根目录"""
    if sys.platform == 'win32':
        appdata = os.getenv('APPDATA')
        if not appdata:
            raise EnvironmentError('APPDATA 环境变量未设置')
        return os.path.join(appdata, 'Cursor')
    if sys.platform == 'darwin':
        return os.path.abspath(os.path.expanduser('~/Library/Application Support/Cursor'))
    if sys.platform.startswith('linux'):
        return os.path.abspath(os.path.expanduser('~/.config/Cursor'))
    raise EnvironmentError(f'不支持的操作系统: {sys.platform}')


def _storage_json_path() -> str:
    """storage.json 路径"""
    return os.path.join(_cursor_data_root(), 'storage.json')


def _machine_id_file_path() -> str:
    """machineId 文件路径"""
    return os.path.join(_cursor_data_root(), 'machineId')


def _override_mid_path() -> str:
    """我们自建的指纹覆盖文件 wx_mid.json（位于 Cursor userData 根目录）。"""
    return os.path.join(_cursor_data_root(), 'wx_mid.json')


def _eh_map_path() -> str:
    """ExtHost 指纹 hook 用的 old->new 映射表（与 wx_mid.json 同目录）。"""
    return os.path.join(_cursor_data_root(), 'wx_eh_map.json')


def _token_file_path() -> str:
    """ExtHost token 覆盖文件 wx_token.txt"""
    return os.path.join(_cursor_data_root(), 'wx_token.txt')


def _ratelimit_flag_path() -> str:
    """ExtHost 限流标记文件 wx_ratelimit.flag"""
    return os.path.join(_cursor_data_root(), 'wx_ratelimit.flag')


def _vscdb_path() -> str:
    """state.vscdb 路径"""
    return os.path.join(_cursor_data_root(), 'User', 'globalStorage', 'state.vscdb')


def write_token_file(token: str) -> bool:
    """把当前账号 accessToken 写进 wx_token.txt"""
    try:
        path = _token_file_path()
        _atomic_write(path, token.encode('utf-8'))
        return True
    except Exception:
        return False


def clear_token_file() -> bool:
    """删除 wx_token.txt（还原 Cursor / 关闭无感换号时调用）"""
    try:
        path = _token_file_path()
        if os.path.exists(path):
            os.remove(path)
        return True
    except Exception:
        return False


def read_ratelimit_flag_age() -> float | None:
    """返回限流标记写入距今的秒数；无标记 / 读取失败返回 None。"""
    try:
        path = _ratelimit_flag_path()
        if not os.path.exists(path):
            return None
        mtime = os.path.getmtime(path)
        return time.time() - mtime
    except Exception:
        return None


def clear_ratelimit_flag() -> None:
    """消费掉限流标记（换号触发后调用，避免重复触发）"""
    try:
        path = _ratelimit_flag_path()
        if os.path.exists(path):
            os.remove(path)
    except Exception:
        pass


_EH_MAP_MAX = 200

# 污染检测：Cursor 某些版本/外部工具会把 auth0|user_xxx 的 hex 编码写进 machineId
_POLLUTION_PREFIX_HEX = '61757468307c757365725f'  # hex("auth0|user_")
_CLEAN_MID_RE = re.compile(r'^[0-9a-f]{64}$')

# 5 维 ID 键（与 switch_flow.gen_machine_ids 对应）
_FINGERPRINT_KEYS = (
    'telemetry.devDeviceId',
    'telemetry.macMachineId',
    'telemetry.machineId',
    'telemetry.sqmId',
    'storage.serviceMachineId',
)


def _generate_ids() -> dict:
    """生成 5 维新机器标识符（与 switch_flow.gen_machine_ids 同源）"""
    return {
        'telemetry.devDeviceId': str(uuid.uuid4()),
        'telemetry.macMachineId': hashlib.sha512(os.urandom(64)).hexdigest(),
        'telemetry.machineId': hashlib.sha256(os.urandom(32)).hexdigest(),
        'telemetry.sqmId': '{' + str(uuid.uuid4()).upper() + '}',
        'storage.serviceMachineId': str(uuid.uuid4()),
    }


def _detect_pollution(data: dict) -> tuple:
    """检测 telemetry.machineId 是否被外部工具污染（如 auth0|user_ 前缀）。

    Returns:
        (is_polluted: bool, message: str)
    """
    mid = data.get('telemetry.machineId')
    if not isinstance(mid, str):
        return (True, 'telemetry.machineId 字段缺失')
    if not _CLEAN_MID_RE.match(mid):
        sample = mid[:64]
        if sample.startswith(_POLLUTION_PREFIX_HEX):
            return (True, f'telemetry.machineId 含 "auth0|user_" 污染前缀 (前 32 字符: {mid[:32]})')
        return (True, f'telemetry.machineId 不是 64 位小写 hex (长度 {len(mid)}, 前 16 字符: {mid[:16]!r})')
    return (False, '')


class MachineIDResetter:
    """复用登录助手 totally_reset_cursor1.py 的 MachineIDResetter

    完整能力（来自 machine_reset_320.pyc 反编译 + switch_flow.py 交叉恢复）：
    - 5 维 ID 生成（devDeviceId / macMachineId / machineId / sqmId / serviceMachineId）
    - 污染检测（auth0|user_ 前缀 / 非 64 位 hex）
    - 旧指纹读取 → eh_map 累积映射（5 维）
    - storage.json + machineId 文件 + state.vscdb + 系统级 MachineGuid
    - 写后回读校验
    """

    _CLEAN_MID_RE = _CLEAN_MID_RE
    _EH_MAP_MAX = _EH_MAP_MAX
    _POLLUTION_KEYS = _FINGERPRINT_KEYS

    def __init__(self, allow_system_guid_uac: bool = False):
        self.storage_path = _storage_json_path()
        self._machine_id_path = _machine_id_file_path()
        self._sqlite_path = _vscdb_path()
        self._override_path = _override_mid_path()
        self._allow_system_guid_uac = allow_system_guid_uac
        self.last_ids: dict | None = None
        self.last_diagnostics: dict = {}

    # ── 旧指纹读取（供 ExtHost 出站替换映射） ──

    def _read_old_fingerprint_ids(self) -> dict:
        """读取重置前的全部设备指纹 id（供 ExtHost 出网替换映射表用）。

        覆盖 5 维 id，与 _generate_ids 一一对应。
        来源优先级：wx_mid.json（machineId/macMachineId/devDeviceId）
                  → storage.json（补齐 sqmId / serviceMachineId 及前面缺的项）。
        任何一项读不到就留 None，写映射时按 None 跳过。
        """
        old: dict = {k: None for k in _FINGERPRINT_KEYS}

        def _s(v):
            return v if isinstance(v, str) and v else None

        # wx_mid.json
        try:
            if os.path.exists(self._override_path):
                with open(self._override_path, 'r', encoding='utf-8') as f:
                    wx = json.load(f)
                old['telemetry.machineId'] = _s(wx.get('machineId'))
                old['telemetry.macMachineId'] = _s(wx.get('macMachineId'))
                old['telemetry.devDeviceId'] = _s(wx.get('devDeviceId'))
        except Exception:
            pass

        # storage.json 补齐
        try:
            if os.path.exists(self.storage_path):
                with open(self.storage_path, 'r', encoding='utf-8') as f:
                    st = json.load(f)
                for k in _FINGERPRINT_KEYS:
                    if old[k] is None:
                        old[k] = _s(st.get(k))
        except Exception:
            pass

        return old

    # ── eh_map 累积映射 ──

    def _update_eh_fingerprint_map(self, old_ids: dict, new_ids: dict) -> None:
        """把 old→new 指纹对追加进 wx_eh_map.json，供 ExtHost hook 替换请求里的 id。"""
        map_path = _eh_map_path()
        existing: list = []
        try:
            if os.path.exists(map_path):
                with open(map_path, 'r', encoding='utf-8') as f:
                    doc = json.load(f)
                if isinstance(doc, dict) and isinstance(doc.get('mappings'), list):
                    existing = doc['mappings']
        except Exception:
            existing = []

        for k in _FINGERPRINT_KEYS:
            o = old_ids.get(k)
            n = new_ids.get(k)
            if o and n and o != n and len(o) == len(n):
                entry = {'old': o, 'new': n}
                if entry not in existing:
                    existing.append(entry)

        # 截断到 _EH_MAP_MAX 条（保留最新）
        if len(existing) > self._EH_MAP_MAX:
            existing = existing[-self._EH_MAP_MAX:]

        os.makedirs(os.path.dirname(map_path), exist_ok=True)
        _atomic_write(map_path, json.dumps({'mappings': existing}, ensure_ascii=False).encode('utf-8'))

    # ── 污染检测 ──

    @classmethod
    def detect_pollution(cls, data: dict) -> tuple:
        """检测 storage.json 数据是否被外部工具污染。"""
        return _detect_pollution(data)

    # ── state.vscdb 全量同步 ──

    def _update_sqlite_db(self, new_ids: dict) -> bool:
        """将 telemetry ID 同步写入 state.vscdb（与登录助手 totally_reset 一致）"""
        if not os.path.exists(self._sqlite_path):
            return True
        conn = None
        try:
            conn = sqlite3.connect(self._sqlite_path)
            for k, v in new_ids.items():
                if v:
                    conn.execute(
                        "INSERT OR REPLACE INTO ItemTable (key, value) VALUES (?, ?)",
                        (k, v)
                    )
            conn.commit()
            return True
        except Exception:
            return False
        finally:
            if conn:
                conn.close()

    # ── 主 reset 流程 ──

    def reset(self) -> bool:
        """重置机器标识：machineId 文件 + storage.json + state.vscdb + 系统级 GUID。

        v2.4.0 新增：
        * 写 storage.json 前检测 telemetry.machineId 是否被外部工具污染
          （例如 cursor-auto-icloud 把 hex("auth0|user_xxx...") 写进来），
          命中则清空 telemetry/storage 命名空间下的所有 key 再写新值。
        * 写盘后回读校验：再读一次 storage.json / machineId 文件，对比新值；
          若旧值仍然位（如被 Cursor 进程后续覆盖、写到了缓存层未刷盘），
          标记为「半成功」放入 last_diagnostics。
        """
        old_ids = self._read_old_fingerprint_ids()
        new_ids = _generate_ids()
        self.last_ids = new_ids
        self.last_diagnostics = {}
        results = []

        # ── 1. storage.json ──
        try:
            data = {}
            if os.path.exists(self.storage_path):
                with open(self.storage_path, 'r', encoding='utf-8') as f:
                    data = json.load(f)
                if not isinstance(data, dict):
                    data = {}

            # 污染检测：命中则清空 telemetry 命名空间
            polluted, msg = _detect_pollution(data)
            if polluted:
                self.last_diagnostics['pollution'] = msg
                for k in list(data.keys()):
                    if k.startswith('telemetry.') or k.startswith('storage.'):
                        data[k] = new_ids.get(k, '')
            else:
                for k, v in new_ids.items():
                    data[k] = v

            _atomic_write(self.storage_path, json.dumps(data, indent='\t').encode('utf-8'))
            results.append(True)
        except Exception as e:
            self.last_diagnostics['storage_json'] = str(e)
            results.append(False)

        # ── 2. machineId 文件 ──
        try:
            mid_val = new_ids.get('telemetry.machineId', '')
            _atomic_write(self._machine_id_path, mid_val.encode('utf-8'))
            results.append(True)
        except Exception as e:
            self.last_diagnostics['machine_id_file'] = str(e)
            results.append(False)

        # ── 3. wx_mid.json 覆盖文件 ──
        try:
            wx_doc = {
                'machineId': new_ids.get('telemetry.machineId'),
                'macMachineId': new_ids.get('telemetry.macMachineId'),
                'devDeviceId': new_ids.get('telemetry.devDeviceId'),
            }
            _atomic_write(self._override_path, json.dumps(wx_doc, ensure_ascii=False).encode('utf-8'))
            results.append(True)
        except Exception as e:
            self.last_diagnostics['wx_mid_json'] = str(e)
            results.append(False)

        # ── 4. eh_map 累积映射 ──
        try:
            self._update_eh_fingerprint_map(old_ids, new_ids)
            results.append(True)
        except Exception as e:
            self.last_diagnostics['eh_map'] = str(e)
            results.append(False)

        # ── 5. state.vscdb ──
        results.append(self._update_sqlite_db(new_ids))

        # ── 6. 系统级 MachineGuid ──
        results.append(self._reset_windows_system_guid())

        # ── 7. 写后回读校验 ──
        try:
            if os.path.exists(self.storage_path):
                with open(self.storage_path, 'r', encoding='utf-8') as f:
                    verify = json.load(f)
                for k, v in new_ids.items():
                    if v and verify.get(k) != v:
                        self.last_diagnostics[f'verify_{k}'] = (
                            f'回读不一致: 写 {v[:16]}... 读 {str(verify.get(k, ""))[:16]}...'
                        )
        except Exception:
            pass

        return any(results)

    # ── 系统级 GUID ──

    def _reset_windows_system_guid(self) -> bool:
        """改 HKLM\\SOFTWARE\\Microsoft\\Cryptography\\MachineGuid。

        需要管理员权限，会弹 UAC；用户拒绝时该步骤记入 last_diagnostics，不阻断其余步骤。
        macOS / Linux 没有等价稳定可写硬件 UUID，不做此步。
        """
        if sys.platform != 'win32':
            return True
        try:
            import winreg
            new_guid = str(uuid.uuid4())
            key = winreg.OpenKey(
                winreg.HKEY_LOCAL_MACHINE,
                r'SOFTWARE\Microsoft\Cryptography',
                0,
                winreg.KEY_SET_VALUE | winreg.KEY_WOW64_64KEY
            )
            try:
                winreg.SetValueEx(key, 'MachineGuid', 0, winreg.REG_SZ, new_guid)
            finally:
                winreg.CloseKey(key)
            return True
        except PermissionError:
            self.last_diagnostics['system_guid'] = 'UAC 拒绝或无管理员权限'
            return False
        except Exception as e:
            self.last_diagnostics['system_guid'] = str(e)
            return False

    # ── 兼容旧接口 ──

    def reset_all(self) -> bool:
        """机器标识重置（调用 reset()）"""
        return self.reset()

    def ids_for_switch_flow(self) -> dict:
        """把 last_ids（telemetry.*）转成 switch_flow.gen_machine_ids 同形字典。"""
        ids = self.last_ids or {}
        return {
            "machineId": ids.get("telemetry.machineId") or "",
            "macMachineId": ids.get("telemetry.macMachineId") or "",
            "devDeviceId": ids.get("telemetry.devDeviceId") or "",
            "sqmId": ids.get("telemetry.sqmId") or "",
        }


def reset_and_export_switch_ids(*, allow_system_guid_uac: bool = False) -> dict:
    """权威重置入口：跑 MachineIDResetter.reset，返回 switch_flow 形 machineIds。

    Returns:
        {
          "machineId", "macMachineId", "devDeviceId", "sqmId",
          "reset_ok": bool,
          "guid_ok": bool,
          "diagnostics": dict,
        }
    失败时仍可能带部分 ids；调用方须检查 reset_ok。
    """
    resetter = MachineIDResetter(allow_system_guid_uac=allow_system_guid_uac)
    ok = resetter.reset()
    mids = resetter.ids_for_switch_flow()
    diag = dict(resetter.last_diagnostics or {})
    guid_ok = "system_guid" not in diag
    return {
        **mids,
        "reset_ok": bool(ok),
        "guid_ok": guid_ok,
        "diagnostics": diag,
    }


def reset_machine_ids(*, allow_system_guid_uac: bool = False) -> tuple:
    """换号/GUI 调用约定：(ok, switch_flow 短键 mids, diagnostics)。"""
    out = reset_and_export_switch_ids(allow_system_guid_uac=allow_system_guid_uac)
    mids = {
        "machineId": out.get("machineId") or "",
        "macMachineId": out.get("macMachineId") or "",
        "devDeviceId": out.get("devDeviceId") or "",
        "sqmId": out.get("sqmId") or "",
    }
    diag = dict(out.get("diagnostics") or {})
    ok = bool(out.get("reset_ok")) and bool(mids.get("machineId"))
    return ok, mids, diag


def _atomic_write(path: str, data: bytes) -> None:
    """原子写文件：临时文件 -> fsync -> os.replace"""
    dir_name = os.path.dirname(path)
    os.makedirs(dir_name, exist_ok=True)
    fd, tmp_path = tempfile.mkstemp(dir=dir_name)
    try:
        os.write(fd, data)
        os.fsync(fd)
        os.close(fd)
        os.replace(tmp_path, path)
    except Exception:
        try:
            os.close(fd)
        except OSError:
            pass
        if os.path.exists(tmp_path):
            os.remove(tmp_path)
        raise
