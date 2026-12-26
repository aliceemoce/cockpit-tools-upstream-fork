# -*- coding: utf-8 -*-
"""
虚备（CursorXuBei）Tkinter GUI 入口
====================================

按 layout_measured.json（原图像素布局）放置真控件，接线到：
  - ApiClient（登录/卡密/换号/授权/公告/更新）
  - cursor_injector（注入/还原）
  - seamless_server（本地无感 HTTP）
  - switch_flow（热换账号 + 机器码）
  - prefs（自动换号 / 重置机器码 / 换号后继续）

启动：python -m xubei_restored
"""
from __future__ import annotations

import ctypes
import json
import queue
import threading
import time
import webbrowser
from pathlib import Path
from tkinter import BooleanVar, Canvas, Checkbutton, Frame, Label, Tk, filedialog, messagebox, simpledialog
from typing import Any, Callable, Dict, Optional

try:
    ctypes.windll.shcore.SetProcessDpiAwareness(2)
except Exception:
    try:
        ctypes.windll.user32.SetProcessDPIAware()
    except Exception:
        pass

from .api_client import (
    ApiClient,
    load_auth,
    load_device_code,
    save_auth,
)
from .constants import APP_VERSION, AUTH_PATH
from .cursor_injector import inject, restore, status_dict
from .prefs import (
    get_auto_reset_machine_id,
    get_send_continue_after_switch,
    load_gui_prefs,
    save_gui_prefs,
    set_auto_reset_machine_id,
    set_send_continue_after_switch,
)
from .seamless_callbacks import make_switch_callback
from .seamless_server import (
    load_auto_switch_pref,
    load_state,
    pick_port,
    save_auto_switch_pref,
    save_state,
    serve,
)
from .switch_flow import (
    apply_account,
    extract_account_from_switch_response,
    gen_machine_ids,
    write_machine_id_file,
)
from .usage_check import check_usage_callback
from .win_no_console import hide_own_console, reexec_as_pythonw_if_needed

HERE = Path(__file__).resolve().parent
LAYOUT_PATH = HERE / "assets" / "layout_measured.json"
LAYOUT = json.loads(LAYOUT_PATH.read_text(encoding="utf-8"))
W, H = LAYOUT["client_size"]
COLORS = LAYOUT["colors"]


def _c(key: str) -> str:
    if key.startswith("#"):
        return key
    return COLORS.get(key, key)


class RoundButton(Canvas):
    def __init__(
        self,
        master,
        text: str,
        bg: str,
        fg: str,
        command=None,
        radius: int = 10,
        font=("Microsoft YaHei UI", -13, "bold"),
        **kw,
    ):
        super().__init__(
            master,
            highlightthickness=0,
            bd=0,
            relief="flat",
            cursor="hand2",
            **kw,
        )
        self._text = text
        self._bg = bg
        self._fg = fg
        self._cmd = command
        self._radius = radius
        self._font = font
        self.bind("<Configure>", self._paint)
        self.bind("<Button-1>", lambda _e: self._cmd() if self._cmd else None)

    def _paint(self, _event=None) -> None:
        self.delete("all")
        w, h = max(self.winfo_width(), 2), max(self.winfo_height(), 2)
        r = min(self._radius, w // 2, h // 2)
        self.create_oval(0, 0, 2 * r, 2 * r, fill=self._bg, outline=self._bg)
        self.create_oval(w - 2 * r, 0, w, 2 * r, fill=self._bg, outline=self._bg)
        self.create_oval(0, h - 2 * r, 2 * r, h, fill=self._bg, outline=self._bg)
        self.create_oval(w - 2 * r, h - 2 * r, w, h, fill=self._bg, outline=self._bg)
        self.create_rectangle(r, 0, w - r, h, fill=self._bg, outline=self._bg)
        self.create_rectangle(0, r, w, h - r, fill=self._bg, outline=self._bg)
        self.create_text(w // 2, h // 2, text=self._text, fill=self._fg, font=self._font)


class Toggle(Canvas):
    def __init__(self, master, command=None, **kw):
        super().__init__(master, highlightthickness=0, bd=0, relief="flat", cursor="hand2", **kw)
        self._on = False
        self._cmd = command
        self.bind("<Configure>", lambda _e: self.paint())
        self.bind("<Button-1>", self._click)

    def _click(self, _e=None) -> None:
        self._on = not self._on
        self.paint()
        if self._cmd:
            self._cmd(self._on)

    def set(self, on: bool) -> None:
        self._on = bool(on)
        self.paint()

    def get(self) -> bool:
        return self._on

    def paint(self) -> None:
        self.delete("all")
        w, h = max(self.winfo_width(), 2), max(self.winfo_height(), 2)
        color = _c("toggle_on") if self._on else _c("toggle_off")
        self.create_oval(0, 0, h, h, fill=color, outline=color)
        self.create_oval(w - h, 0, w, h, fill=color, outline=color)
        self.create_rectangle(h // 2, 0, w - h // 2, h, fill=color, outline=color)
        kn = max(h - 6, 10)
        kx = w - kn - 3 if self._on else 3
        self.create_oval(kx, 3, kx + kn, 3 + kn, fill="#FFFFFF", outline="#FFFFFF")


class PageApp(Tk):
    def __init__(self) -> None:
        super().__init__()
        try:
            self.tk.call("tk", "scaling", 1.0)
        except Exception:
            pass
        self.title(f"Cursor续杯管家[{APP_VERSION}-re]")
        self.geometry(f"{W}x{H}")
        self.minsize(W, H)
        self.maxsize(W, H)
        self.resizable(False, False)
        self.configure(bg=_c("bg"))

        self.client: Optional[ApiClient] = None
        self.httpd = None
        self.seamless_port: Optional[int] = None
        self._cache: Dict[str, Any] = {}
        self._live: Dict[str, Label] = {}
        self._toggles: Dict[str, Toggle] = {}
        self._notice_lbl: Optional[Label] = None
        self._refresh_done = False
        self._ui_q: queue.Queue = queue.Queue()
        self._prefs = load_gui_prefs()
        try:
            act = bool(status_dict().get("basic_ok"))
        except Exception:
            act = False
        self._activate_on = act or bool(self._prefs.get("seamless_activate_intent"))
        self._auto_on = load_auto_switch_pref()
        self._reset_machine_on = get_auto_reset_machine_id()
        self._send_continue_on = get_send_continue_after_switch()

        self._handlers: Dict[str, Callable[[], None]] = {
            "notify": self.on_notice,
            "support": self.on_support,
            "issues": self.on_issues,
            "other": self.on_other,
            "xianyu": self.on_shop,
            "input_card": self.on_card,
            "change_pwd": self.on_change_pwd,
            "logout": self.on_logout,
            "inject": self.on_inject,
            "pro_inject": self.on_pro_inject,
            "restore": self.on_restore,
            "tutorial": self.on_tutorial,
            "seamless": self.on_seamless,
            "cursor_path": self.on_cursor_path,
            "recommend": self.on_recommend,
            "reset_machine": self.on_reset_machine,
            "check_update": self.on_check_update,
        }

        self._build()
        self.after(50, self._pump_ui)
        self.after(200, self._fix_client_size)
        self.after(300, self._boot_services)
        self.after(500, self.refresh)
        self.protocol("WM_DELETE_WINDOW", self.on_close)

    def _fix_client_size(self) -> None:
        self.update_idletasks()
        try:
            if abs(int(self.winfo_width()) - W) > 2 or abs(int(self.winfo_height()) - H) > 2:
                self.geometry(f"{W}x{H}")
        except Exception:
            return

    def _build(self) -> None:
        root = Frame(self, bg=_c("bg"), width=W, height=H)
        root.place(x=0, y=0, width=W, height=H)

        Frame(root, bg=_c("card"), width=640, height=420).place(x=360, y=110)
        Frame(root, bg=_c("left_card"), width=320, height=780).place(x=20, y=100)

        for item in LAYOUT.get("left_copy", []):
            Label(
                root,
                text=item["text"],
                bg=_c("left_card"),
                fg=_c(item["fg"]),
                font=("Microsoft YaHei UI", int(item["px"]), "bold" if item.get("bold") else "normal"),
                anchor="w",
                justify="left",
                wraplength=280,
            ).place(x=item["x"], y=item["y"])

        self._notice_lbl = Label(
            root,
            text="",
            bg=_c("left_card"),
            fg=_c("muted"),
            font=("Microsoft YaHei UI", -12, "normal"),
            anchor="nw",
            justify="left",
            wraplength=280,
        )
        self._notice_lbl.place(x=40, y=440, width=280, height=240)

        # 额外偏好（布局图未含的两项，放在左侧卡底部）
        self._var_reset = BooleanVar(value=self._reset_machine_on)
        self._var_continue = BooleanVar(value=self._send_continue_on)
        Checkbutton(
            root,
            text="自动重置机器码",
            variable=self._var_reset,
            command=self._on_reset_pref_changed,
            bg=_c("left_card"),
            fg=_c("title"),
            activebackground=_c("left_card"),
            selectcolor=_c("left_card"),
            font=("Microsoft YaHei UI", -12),
            anchor="w",
        ).place(x=40, y=700, width=280, height=24)
        Checkbutton(
            root,
            text="换号后自动发送继续",
            variable=self._var_continue,
            command=self._on_continue_pref_changed,
            bg=_c("left_card"),
            fg=_c("title"),
            activebackground=_c("left_card"),
            selectcolor=_c("left_card"),
            font=("Microsoft YaHei UI", -12),
            anchor="w",
        ).place(x=40, y=728, width=280, height=24)

        for lab in LAYOUT["labels"]:
            fg = _c(lab["fg"])
            bg = _c("card") if lab["x"] >= 360 else _c("bg")
            if lab["id"] in ("title", "ver_badge", "check_update") or lab["x"] < 200:
                bg = _c("bg")
            if lab["id"].startswith("lbl_") or lab["id"] in (
                "lbl_act",
                "lbl_auto",
                "lbl_acc",
                "lbl_user",
                "lbl_version",
                "lbl_quota",
                "lbl_expire",
            ):
                bg = _c("card")
            if lab["id"] in (
                "user",
                "version",
                "inject_status",
                "quota",
                "expire",
                "account",
                "sw_activate_lbl",
                "sw_auto_lbl",
                "cursor_quota",
            ):
                bg = _c("card")
            font = ("Microsoft YaHei UI", int(lab["px"]), "bold" if lab.get("bold") else "normal")
            text = lab.get("text", "")
            if lab["id"] == "ver_badge":
                text = f"v{APP_VERSION}-re"
            widget = Label(
                root,
                text=text,
                bg=bg,
                fg=fg,
                font=font,
                anchor="w",
            )
            widget.place(x=lab["x"], y=lab["y"], width=lab["w"], height=lab["h"])
            if lab.get("live"):
                self._live[lab["id"]] = widget
            if lab.get("click"):
                widget.configure(cursor="hand2", fg=_c(lab["fg"]))
                widget.bind("<Button-1>", lambda _e, cid=lab["click"]: self._handlers.get(cid, lambda: None)())

        for btn in LAYOUT["buttons"]:
            font_px = -15 if btn["h"] >= 50 else -13
            RoundButton(
                root,
                text=btn["text"],
                bg=_c(btn["bg"]),
                fg=_c(btn["fg"]),
                command=self._handlers.get(btn["id"]),
                radius=12 if btn["h"] >= 50 else 8,
                font=("Microsoft YaHei UI", font_px, "bold"),
            ).place(x=btn["x"], y=btn["y"], width=btn["w"], height=btn["h"])

        for tg in LAYOUT["toggles"]:
            t = Toggle(
                root,
                command=(
                    self._on_activate_changed
                    if tg["id"] == "sw_activate"
                    else self._on_auto_changed
                ),
                width=tg["w"],
                height=tg["h"],
                bg=_c("card"),
            )
            t.place(x=tg["x"], y=tg["y"], width=tg["w"], height=tg["h"])
            self._toggles[tg["id"]] = t
        self._toggles["sw_activate"].set(self._activate_on)
        self._toggles["sw_auto"].set(self._auto_on)
        self._sync_toggle_labels()

    def _on_reset_pref_changed(self) -> None:
        set_auto_reset_machine_id(bool(self._var_reset.get()))
        self._reset_machine_on = bool(self._var_reset.get())

    def _on_continue_pref_changed(self) -> None:
        set_send_continue_after_switch(bool(self._var_continue.get()))
        self._send_continue_on = bool(self._var_continue.get())

    def _sync_toggle_labels(self) -> None:
        if "sw_activate_lbl" in self._live:
            on = self._activate_on
            self._live["sw_activate_lbl"].configure(
                text="已开启" if on else "已关闭",
                fg=_c("green_text") if on else _c("muted"),
            )
        if "sw_auto_lbl" in self._live:
            on = self._auto_on
            self._live["sw_auto_lbl"].configure(
                text="已开启" if on else "已关闭",
                fg=_c("green_text") if on else _c("muted"),
            )

    def _set(self, key: str, text: str, fg: Optional[str] = None) -> None:
        w = self._live.get(key)
        if not w:
            return
        w.configure(text=(text or "")[:48])
        if fg:
            w.configure(fg=fg)

    def _client(self) -> ApiClient:
        if self.client is None:
            self.client = ApiClient(token=load_auth().get("token") or "")
        return self.client

    def _ui(self, fn) -> None:
        self._ui_q.put(fn)

    def _pump_ui(self) -> None:
        try:
            while True:
                fn = self._ui_q.get_nowait()
                try:
                    fn()
                except Exception:
                    pass
        except queue.Empty:
            pass
        try:
            self.after(50, self._pump_ui)
        except Exception:
            pass

    def pump_once(self) -> None:
        try:
            while True:
                fn = self._ui_q.get_nowait()
                try:
                    fn()
                except Exception:
                    pass
        except queue.Empty:
            return

    def _boot_services(self) -> None:
        def work() -> None:
            try:
                st = status_dict()
                if st.get("basic_ok") and self.httpd is None:
                    self._start_seamless()
                    self._activate_on = True
                    save_gui_prefs({"seamless_activate_intent": True})
                    self._ui(lambda: (self._toggles["sw_activate"].set(True), self._sync_toggle_labels()))
            except Exception as e:
                self._ui(lambda: messagebox.showerror("启动无感服务", str(e)))

        threading.Thread(target=work, daemon=True).start()

    def refresh(self) -> None:
        self._refresh_done = False

        def work() -> None:
            try:
                auth = load_auth()
                user = str(auth.get("username") or auth.get("email") or "—")
                st = load_state() or {}
                email = str(st.get("email") or "—")
                inj = status_dict()
                ver = str(inj.get("version") or "—")
                if inj.get("basic_ok"):
                    inj_txt = "无感注入已就绪，「还原」可恢复 Cursor 原始文件"
                    inj_fg = _c("green_text")
                    self._activate_on = True
                else:
                    inj_txt = "未注入或不完整"
                    inj_fg = _c("muted")

                quota, expire = "无限额度", "—"
                notice_txt = ""
                try:
                    lic = self._client().license(load_device_code() or "")
                    self._cache["license"] = lic
                    user_obj = lic.get("user") if isinstance(lic, dict) else None
                    if isinstance(user_obj, dict):
                        user = str(user_obj.get("username") or user)
                        expire = str(
                            user_obj.get("license_expires_at_local")
                            or user_obj.get("license_expires_at")
                            or expire
                        )
                        if user_obj.get("shop_url"):
                            self._cache["shop_url"] = user_obj.get("shop_url")
                    if isinstance(lic, dict):
                        quota = str(
                            lic.get("plan")
                            or lic.get("quota")
                            or lic.get("message")
                            or ("无限额度" if lic.get("success") else quota)
                        )
                except Exception as e:
                    quota = "—"
                    self._cache["license_error"] = str(e)

                try:
                    ui = self._client().ui_config()
                    self._cache["ui_config"] = ui
                    u = (ui or {}).get("ui") if isinstance(ui, dict) else None
                    if isinstance(u, dict):
                        if u.get("shop_url"):
                            self._cache["shop_url"] = u.get("shop_url")
                        if u.get("support_qq"):
                            self._cache["support_qq"] = u.get("support_qq")
                except Exception as e:
                    self._cache["ui_config_error"] = str(e)

                try:
                    n = self._client().notice()
                    self._cache["notice"] = n
                    notice = n.get("notice") if isinstance(n, dict) else None
                    if isinstance(notice, dict):
                        notice_txt = str(notice.get("content") or "")
                except Exception as e:
                    self._cache["notice_error"] = str(e)

                def apply() -> None:
                    self._set("user", user)
                    self._set("version", ver)
                    self._set("inject_status", inj_txt, inj_fg)
                    self._set("quota", quota[:20], _c("green_text"))
                    self._set("expire", expire[:22], _c("orange_text"))
                    self._set("account", email[:36])
                    if self._notice_lbl is not None:
                        self._notice_lbl.configure(text=notice_txt[:1200])
                    self._toggles["sw_activate"].set(self._activate_on)
                    self._toggles["sw_auto"].set(self._auto_on)
                    self._sync_toggle_labels()
                    self._refresh_done = True

                self._ui(apply)
            except Exception as e:
                err = str(e)
                self._ui(lambda: (messagebox.showerror("刷新", err or ""), setattr(self, "_refresh_done", True)))

        threading.Thread(target=work, daemon=True).start()

    def wait_refresh(self, timeout_ms: int = 8000) -> bool:
        t0 = time.time()
        while not self._refresh_done and (time.time() - t0) * 1000 < timeout_ms:
            self.pump_once()
            try:
                self.update()
            except Exception:
                pass
            time.sleep(0.05)
        self.pump_once()
        return self._refresh_done

    def _on_activate_changed(self, on: bool) -> None:
        self._activate_on = on
        self._sync_toggle_labels()
        save_gui_prefs({"seamless_activate_intent": bool(on)})
        if not on:
            return

        def work() -> None:
            try:
                st = status_dict()
                if not st.get("basic_ok"):
                    r = inject()
                    if not r.get("ok"):
                        self._activate_on = False
                        self._ui(
                            lambda: (
                                self._toggles["sw_activate"].set(False),
                                self._sync_toggle_labels(),
                                messagebox.showerror("激活无感换号", r.get("error") or "失败"),
                            )
                        )
                        return
                if self.httpd is None:
                    self._start_seamless()
                self._ui(
                    lambda: messagebox.showinfo("激活无感换号", f"已就绪，无感端口 {self.seamless_port}")
                )
                self.refresh()
            except Exception as e:
                self._activate_on = False
                self._ui(
                    lambda: (
                        self._toggles["sw_activate"].set(False),
                        self._sync_toggle_labels(),
                        messagebox.showerror("激活无感换号", str(e)),
                    )
                )

        threading.Thread(target=work, daemon=True).start()

    def _on_auto_changed(self, on: bool) -> None:
        self._auto_on = on
        self._sync_toggle_labels()
        save_auto_switch_pref(bool(on))

    def on_notice(self) -> None:
        n = self._cache.get("notice") or {}
        notice = n.get("notice") if isinstance(n, dict) else None
        if isinstance(notice, dict) and notice.get("content"):
            messagebox.showinfo("通知", str(notice.get("content"))[:2000])
        else:
            messagebox.showinfo("通知", self._cache.get("notice_error") or "暂无通知")
            self.refresh()

    def on_support(self) -> None:
        qq = self._cache.get("support_qq") or "554295334"
        messagebox.showinfo("联系售后", f"售后 QQ：{qq}")

    def on_issues(self) -> None:
        n = self._cache.get("notice") or {}
        notice = n.get("notice") if isinstance(n, dict) else None
        body = ""
        if isinstance(notice, dict):
            body = str(notice.get("popup_content") or notice.get("content") or "")
        messagebox.showinfo("异常问题处理", body[:2000] if body else "公告未拉取到")
        if not body:
            self.refresh()

    def on_shop(self) -> None:
        url = self._cache.get("shop_url")
        if not url:
            self.refresh()
            url = self._cache.get("shop_url")
        if url:
            webbrowser.open(str(url))
        else:
            messagebox.showinfo("闲鱼店铺", "店铺链接未取到")

    def on_check_update(self) -> None:
        def work() -> None:
            try:
                p = self._client().ping()
                latest = p.get("latest_version") or "?"
                url = p.get("download_url") or ""
                msg = f"当前 {APP_VERSION}-re\n最新 {latest}"
                if url:
                    msg += f"\n{url}"

                def done() -> None:
                    if url and messagebox.askyesno("检查更新", msg + "\n\n打开下载链接？"):
                        webbrowser.open(str(url))
                    else:
                        messagebox.showinfo("检查更新", msg)

                self._ui(done)
            except Exception as e:
                self._ui(lambda: messagebox.showerror("检查更新", str(e)))

        threading.Thread(target=work, daemon=True).start()

    def on_card(self) -> None:
        card = simpledialog.askstring("输入卡密", "请输入卡密（将调用 /api/v1/cards/activate）：", parent=self)
        if not card:
            return

        def work() -> None:
            try:
                resp = self._client().activate_card(card_key=card, device_code=load_device_code())
                ok = bool(resp.get("success")) if isinstance(resp, dict) else False
                msg = str((resp or {}).get("message") or resp)

                def done() -> None:
                    if ok:
                        messagebox.showinfo("卡密激活", msg[:1500] or "激活成功")
                    else:
                        messagebox.showerror("卡密激活", msg[:1500] or "激活失败")
                    self.refresh()

                self._ui(done)
            except Exception as e:
                self._ui(lambda: messagebox.showerror("卡密激活", str(e)))

        threading.Thread(target=work, daemon=True).start()

    def on_tutorial(self) -> None:
        n = self._cache.get("notice") or {}
        notice = n.get("notice") if isinstance(n, dict) else None
        tip = str(notice.get("content") or "") if isinstance(notice, dict) else ""
        messagebox.showinfo(
            "查看使用教程",
            tip[:1500]
            if tip
            else "1. 输入卡密激活\n2. 开启「激活无感换号」（首次注入后重启 Cursor）\n3. 点「无感换号」热替换 Token",
        )

    def on_change_pwd(self) -> None:
        old = simpledialog.askstring("修改密码", "旧密码：", show="*", parent=self)
        if old is None:
            return
        new = simpledialog.askstring("修改密码", "新密码：", show="*", parent=self)
        if new is None:
            return

        def work() -> None:
            try:
                resp = self._client().change_password(old, new)
                ok = bool(resp.get("success")) if isinstance(resp, dict) else False
                msg = str((resp or {}).get("message") or resp)
                self._ui(
                    lambda: messagebox.showinfo("修改密码", msg[:1500])
                    if ok
                    else messagebox.showerror("修改密码", msg[:1500])
                )
            except Exception as e:
                self._ui(lambda: messagebox.showerror("修改密码", str(e)))

        threading.Thread(target=work, daemon=True).start()

    def on_logout(self) -> None:
        if not messagebox.askyesno("退出登录", "清除本机登录会话（auth.json token）？"):
            return
        self.client = None
        try:
            auth = load_auth()
            auth["token"] = ""
            save_auth(auth)
        except Exception:
            pass
        messagebox.showinfo("退出登录", f"已清除内存会话。磁盘 auth：{'存在' if AUTH_PATH.exists() else '无'}")
        self.refresh()

    def on_inject(self) -> None:
        def work() -> None:
            try:
                r = inject()
                ok = bool(r.get("ok"))

                def done() -> None:
                    if ok:
                        messagebox.showinfo("注入", "注入完成（未结束 Cursor）")
                        if self.httpd is None:
                            self._start_seamless()
                            self._activate_on = True
                            self._toggles["sw_activate"].set(True)
                            self._sync_toggle_labels()
                    else:
                        messagebox.showerror("注入", r.get("error") or "失败")
                    self.refresh()

                self._ui(done)
            except Exception as e:
                self._ui(lambda: messagebox.showerror("注入", str(e)))

        threading.Thread(target=work, daemon=True).start()

    def on_pro_inject(self) -> None:
        """Pro 超集注入：Basic + i3/Anthropic/isPure/tab/ext_verify。"""

        def work() -> None:
            try:
                r = inject(pro=True)
                ok = bool(r.get("ok"))

                def done() -> None:
                    if ok:
                        messagebox.showinfo(
                            "Pro注入",
                            "Pro 注入完成（未结束 Cursor）\n"
                            f"basic_ok={r.get('basic_ok')} pro_ok={r.get('pro_ok')}",
                        )
                        if self.httpd is None:
                            self._start_seamless()
                            self._activate_on = True
                            self._toggles["sw_activate"].set(True)
                            self._sync_toggle_labels()
                    else:
                        err = r.get("error") or "失败"
                        miss = r.get("pro_missing") or []
                        if miss:
                            err = f"{err}\n缺标记: {', '.join(miss)}"
                        messagebox.showerror("Pro注入", err)
                    self.refresh()

                self._ui(done)
            except Exception as e:
                self._ui(lambda: messagebox.showerror("Pro注入", str(e)))

        threading.Thread(target=work, daemon=True).start()

    def on_restore(self) -> None:
        def work() -> None:
            try:
                r = restore()

                def done() -> None:
                    if r.get("ok"):
                        messagebox.showinfo("还原", "还原完成")
                    else:
                        messagebox.showerror("还原", r.get("error") or "失败")
                    self.refresh()

                self._ui(done)
            except Exception as e:
                self._ui(lambda: messagebox.showerror("还原", str(e)))

        threading.Thread(target=work, daemon=True).start()

    def on_cursor_path(self) -> None:
        from .cursor_injector import save_preferred_install

        inj = status_dict()
        cur = inj.get("install") or "未检测到"
        path = filedialog.askdirectory(title="指定 Cursor 安装目录", initialdir=str(cur) if cur != "未检测到" else None)
        if path:
            save_preferred_install(Path(path))
            messagebox.showinfo("指定Cursor路径", f"已保存：\n{path}")
            self.refresh()
        else:
            messagebox.showinfo("指定Cursor路径", f"当前检测安装：\n{cur}")

    def on_recommend(self) -> None:
        n = self._cache.get("notice") or {}
        notice = n.get("notice") if isinstance(n, dict) else None
        tip = "推荐 Cursor 3.5.33 + Auto 模型"
        if isinstance(notice, dict) and notice.get("popup_content"):
            tip = str(notice.get("popup_content"))[:1500]
        try:
            cfg = self._client().get("/api/v1/config/cursor-version")
            if isinstance(cfg, dict) and cfg.get("version"):
                tip = f"服务端推荐：{cfg.get('version')}\n{tip}"
        except Exception:
            pass
        messagebox.showinfo("推荐Cursor版本", tip)

    def on_reset_machine(self) -> None:
        if not messagebox.askyesno("\u91cd\u7f6e\u673a\u5668\u7801", "\u751f\u6210\u672c\u673a\u65b0 machineId \u5e76\u5199\u5165 Cursor \u76ee\u5f55\uff1f\n\u540c\u65f6\u91cd\u7f6e storage.json / state.vscdb / \u7cfb\u7edf\u7ea7 MachineGuid\u3002\n\u4e0d\u4f1a\u5173\u95ed Cursor\u3002"):
            return

        def work() -> None:
            try:
                from .machine_reset import reset_machine_ids
                from .switch_flow import write_machine_id_file

                ok, mids, diag = reset_machine_ids()
                if not mids.get("machineId"):
                    raise RuntimeError(f"machine_reset 未生成 machineId: {diag}")
                write_machine_id_file(mids)
                st = load_state() or {}
                st["machineIds"] = mids
                st["machineIdsRev"] = int(st.get("machineIdsRev") or 0) + 1
                st["machine_reset_diagnostics"] = diag
                save_state(st)
                guid_msg = ""
                if diag.get("system_guid"):
                    guid_msg = f"\n注意：系统级 MachineGuid：{diag.get('system_guid')}"
                elif not ok:
                    guid_msg = "\n注意：部分写盘步骤未全部成功，见 diagnostics"
                mid_preview = mids["machineId"][:16]
                self._ui(
                    lambda: messagebox.showinfo(
                        "重置机器码",
                        f"已写入（MachineIDResetter）\nmachineId={mid_preview}…{guid_msg}",
                    )
                )
            except Exception as e:
                self._ui(lambda: messagebox.showerror("重置机器码", str(e)))

        threading.Thread(target=work, daemon=True).start()

    def on_other(self) -> None:
        from .other_features import backup_all_chats, list_chat_backups, reset_session_network

        inj = status_dict()
        choice = messagebox.askyesnocancel(
            "其他功能",
            f"注入 basic_ok={inj.get('basic_ok')} pro_ok={inj.get('pro_ok')} wxv={inj.get('wxv')}\n"
            f"Cursor {inj.get('version')}\n无感端口 {self.seamless_port or '—'}\n"
            f"自动换号 {self._auto_on}\n重置机器码偏好 {self._reset_machine_on}\n"
            f"换号后继续 {self._send_continue_on}\n备份数 {len(list_chat_backups())}\n\n"
            "是=备份对话  否=重置会话网络  取消=关闭",
        )
        if choice is True:
            r = backup_all_chats()
            messagebox.showinfo("对话备份", r.get("message") or r.get("error") or str(r))
        elif choice is False:
            r = reset_session_network()
            messagebox.showinfo("网络重置", r.get("message") or r.get("error") or str(r))

    def _start_seamless(self) -> None:
        port = pick_port()
        self.httpd = serve(
            port,
            switch_callback=make_switch_callback(),
            usage_callback=check_usage_callback,
        )
        self.seamless_port = port

    def _apply_switch_response(self, resp: Dict[str, Any]) -> Dict[str, Any]:
        if not resp.get("success"):
            return {"ok": False, "message": resp.get("message") or resp}
        acc = extract_account_from_switch_response(resp)
        mids = acc.get("machineIds") if isinstance(acc.get("machineIds"), dict) else None
        # 自动重置且账号未带 machineIds → 传 None，由 apply_account 内 MachineIDResetter 一次完成
        if self._reset_machine_on and not mids:
            mids = None
        apply_account(
            acc["email"],
            acc["accessToken"],
            acc.get("refreshToken"),
            mids,
        )
        # 偏好：换号后继续 —— 写入 state 供注入侧/外部读取（真实编辑器发送依赖注入载荷）
        if self._send_continue_on:
            st = load_state() or {}
            st["pending_resume"] = True
            st["resume_text"] = "继续"
            save_state(st)
        return {"ok": True, "email": acc["email"]}

    def on_seamless(self) -> None:
        if not messagebox.askyesno("无感换号", "云端拉号并热替换 Token（不关闭 Cursor）？"):
            return

        def work() -> None:
            try:
                if self.httpd is None:
                    self._start_seamless()
                c = self._client()
                c.ping()
                resp = c.switch(device_code=load_device_code(), force_takeover=False)
                result = self._apply_switch_response(resp if isinstance(resp, dict) else {"success": False, "message": resp})
                if not result.get("ok"):
                    self._ui(lambda: messagebox.showerror("无感换号", str(result.get("message"))))
                    return

                def done() -> None:
                    self._set("account", str(result.get("email") or "")[:28])
                    messagebox.showinfo("无感换号", f"已热替换：{result.get('email')}")
                    self.refresh()

                self._ui(done)
            except Exception as e:
                self._ui(lambda: messagebox.showerror("无感换号", str(e)))

        threading.Thread(target=work, daemon=True).start()

    def on_close(self) -> None:
        if self.httpd is not None:
            try:
                self.httpd.shutdown()
            except Exception:
                pass
        self.destroy()


def main() -> None:
    """GUI 主入口。"""
    try:
        reexec_as_pythonw_if_needed()
    except Exception:
        pass
    try:
        hide_own_console()
    except Exception:
        pass
    PageApp().mainloop()


if __name__ == "__main__":
    main()
