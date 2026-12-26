# -*- coding: utf-8 -*-
"""GUI 应用入口模块（规范名 gui_app）。

实现主体在 ``gui.py``（Tk + layout_measured + 已有业务模块接线）。
本文件提供稳定导入名：``from xubei_restored.gui_app import main, PageApp``。

按钮接线（摘要）：
  - 卡密激活 → ``api_client.activate_card``（对话框）
  - 无感换号 → ``api_client.switch`` + ``switch_flow.apply_account``
  - 激活无感 / 注入 Basic → ``cursor_injector.inject`` + ``seamless_server.serve``
  - 偏好四开关 → ``prefs`` / ``seamless_server``
  - Pro 注入 → ``cursor_injector.inject(pro=True)``（载荷自 14.3.5 exe；写盘靠 Pro 标记验收）
"""
from __future__ import annotations

from .gui import PageApp, main

__all__ = ["PageApp", "main"]


if __name__ == "__main__":
    main()
