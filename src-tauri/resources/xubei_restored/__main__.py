# -*- coding: utf-8 -*-
"""python -m xubei_restored 入口。

子命令：
  (默认) gui     — 启动 Tk 界面
  serve          — 仅启动本地无感 HTTP（无 GUI）
  status         — 打印注入/偏好状态 JSON
"""
from __future__ import annotations

import json
import sys


def _cmd_gui() -> int:
    from .gui_app import main

    main()
    return 0


def _cmd_serve() -> int:
    from .seamless_callbacks import make_switch_callback
    from .seamless_server import pick_port, serve
    from .usage_check import check_usage_callback

    port = pick_port()
    httpd = serve(port, switch_callback=make_switch_callback(), usage_callback=check_usage_callback)
    print(json.dumps({"ok": True, "port": port, "service": "wuxian-assistant"}, ensure_ascii=False))
    try:
        httpd.serve_forever()
    except KeyboardInterrupt:
        httpd.shutdown()
    return 0


def _cmd_status() -> int:
    from .cursor_injector import status_dict
    from .prefs import load_gui_prefs
    from .seamless_server import load_auto_switch_pref, load_state

    out = {
        "inject": status_dict(),
        "auto_switch": load_auto_switch_pref(),
        "prefs": load_gui_prefs(),
        "seamless_state_keys": sorted((load_state() or {}).keys()),
    }
    print(json.dumps(out, ensure_ascii=False, indent=2, default=str))
    return 0


def main(argv: list[str] | None = None) -> int:
    args = list(argv if argv is not None else sys.argv[1:])
    cmd = (args[0] if args else "gui").lower()
    if cmd in ("-h", "--help", "help"):
        print(__doc__)
        return 0
    if cmd == "gui":
        return _cmd_gui()
    if cmd == "serve":
        return _cmd_serve()
    if cmd == "status":
        return _cmd_status()
    print(f"unknown command: {cmd}", file=sys.stderr)
    print(__doc__, file=sys.stderr)
    return 2


if __name__ == "__main__":
    raise SystemExit(main())
