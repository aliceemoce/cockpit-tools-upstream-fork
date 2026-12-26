//! 用「续杯管家」原版代码本体执行换号（不重写、不改写管家代码）。
//!
//! 依据：用户要求换号这件事由管家那份代码自己执行；本程序只负责把它跑起来、把结果接回来。
//!
//! 管家还原代码包（`external/xubei_and_renewal/01_CursorXuBei_无感/decompiled/restored_source`
//! 下的 `xubei_restored`）自带换号回调 `seamless_callbacks.make_switch_callback()`，
//! 这里直接调用它，由它完成：云端要号 → 写 storage / machineId / wx 侧车 / state.vscdb
//! → 机器码重置 → 写审计流水 → 写 seamless_state。
//!
//! 本模块不做任何“按可观测行为另写一套”的实现：要号、写盘、重置、审计全在管家代码里跑。

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use serde_json::{json, Value};

use crate::models::cursor::{CursorAccount, CursorImportPayload};
use crate::modules::{cursor_account, logger};

/// 管家还原代码包所在目录（相对仓库根）。
const PKG_REL: &str = "external/xubei_and_renewal/01_CursorXuBei_无感/decompiled/restored_source";
/// 管家代码包名（`python -m <这个>` 可执行，包内自带 `__main__.py`）。
const PKG_NAME: &str = "xubei_restored";
/// 管家代码把结果 JSON 打在这个前缀之后，避免与它自己的日志混在一起。
const RESULT_PREFIX: &str = "__XUBEI_NATIVE_RESULT__";
/// 进池标签：与既有拉号路径保持一致，便于界面按标签筛选。
const TAG: &str = "续杯拉号";
/// 换号全过程（云端要号 + 写盘 + 机器码重置）的日志上限，避免异常时靠猜。
const LOG_TAIL_CHARS: usize = 1200;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

fn no_window(cmd: &mut Command) -> &mut Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

/// 找管家代码包目录：先看环境变量，再从进程所在目录与当前目录逐级向上找仓库相对路径。
pub fn resolve_pkg_dir() -> Result<PathBuf, String> {
    if let Ok(p) = std::env::var("COCKPIT_XUBEI_PKG_DIR") {
        let p = PathBuf::from(p);
        if p.join(PKG_NAME).is_dir() {
            return Ok(p);
        }
        return Err(format!(
            "COCKPIT_XUBEI_PKG_DIR 指向的目录里没有 {PKG_NAME} 包: {}",
            p.display()
        ));
    }

    // 程序随安装包分发的管家代码包：<exedir>/resources/xubei_restored
    // 设计上这份代码就是程序的一部分，需在打包时一并带入（见 tauri.conf.json 的 bundle.resources）。
    // 优先级：环境变量 > 自带 resources > 从 exe/cwd 向上找仓库相对路径（开发目录兼容）。
    if let Ok(exe) = std::env::current_exe() {
        if let Some(d) = exe.parent() {
            let res = d.join("resources");
            if res.join(PKG_NAME).is_dir() {
                return Ok(res);
            }
        }
    }

    let mut roots: Vec<PathBuf> = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(d) = exe.parent() {
            roots.push(d.to_path_buf());
        }
    }
    if let Ok(cwd) = std::env::current_dir() {
        roots.push(cwd);
    }

    for root in roots {
        let mut cur: Option<&Path> = Some(root.as_path());
        while let Some(c) = cur {
            let cand = c.join(PKG_REL);
            if cand.join(PKG_NAME).is_dir() {
                return Ok(cand);
            }
            cur = c.parent();
        }
    }

    Err(format!(
        "未找到管家代码包目录（应包含 {PKG_NAME} 子目录）；可用环境变量 COCKPIT_XUBEI_PKG_DIR 指定"
    ))
}

/// 候选 Python 运行环境：环境变量 → 已装依赖的隔离环境 → 本机 Python 安装 → PATH 上的 python。
fn python_candidates() -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = Vec::new();

    if let Ok(p) = std::env::var("COCKPIT_XUBEI_PYTHON") {
        out.push(PathBuf::from(p));
    }

    if let Some(home) = dirs::home_dir() {
        out.push(
            home.join(".workbuddy")
                .join("binaries")
                .join("python")
                .join("envs")
                .join("default")
                .join("Scripts")
                .join("python.exe"),
        );
    }

    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        let base = PathBuf::from(&local).join("Programs").join("Python");
        if let Ok(entries) = std::fs::read_dir(&base) {
            let mut found: Vec<PathBuf> = entries
                .filter_map(|e| e.ok())
                .map(|e| e.path().join("python.exe"))
                .filter(|p| p.is_file())
                .collect();
            found.sort();
            found.reverse();
            out.extend(found);
        }
    }

    if let Ok(path_var) = std::env::var("PATH") {
        for dir in std::env::split_paths(&path_var) {
            let cand = dir.join("python.exe");
            if cand.is_file() {
                out.push(cand);
            }
        }
    }

    out
}

/// 该 Python 是否能跑管家代码（管家代码需要这两个运行库）。
fn python_can_run(py: &Path) -> bool {
    let mut cmd = Command::new(py);
    cmd.args(["-c", "import Crypto, requests"]);
    no_window(&mut cmd);
    matches!(cmd.output(), Ok(o) if o.status.success())
}

/// 挑一个能跑管家代码的 Python。
pub fn resolve_python() -> Result<PathBuf, String> {
    let candidates = python_candidates();
    for c in &candidates {
        if c.is_file() && python_can_run(c) {
            return Ok(c.clone());
        }
    }
    Err(format!(
        "没有找到能运行管家代码的 Python 运行环境（需要能 import Crypto 与 requests）。\n候选: {}",
        candidates
            .iter()
            .map(|p| p.display().to_string())
            .collect::<Vec<_>>()
            .join(", ")
    ))
}

/// 供界面/日志展示：代码包目录、Python 路径、能否就绪。
pub fn preflight() -> Value {
    let pkg = resolve_pkg_dir();
    let py = resolve_python();
    json!({
        "pkg_dir": pkg.as_ref().map(|p| p.display().to_string()).ok(),
        "pkg_error": pkg.as_ref().err().cloned(),
        "python": py.as_ref().map(|p| p.display().to_string()).ok(),
        "python_error": py.as_ref().err().cloned(),
        "app_version": resolve_app_version(),
        "ready": pkg.is_ok() && py.is_ok(),
        "executor": "管家原版代码（xubei_restored.seamless_callbacks）",
    })
}

/// 交给管家代码的客户端版本号。
///
/// 管家代码里的版本号是打包当时的快照（`constants.APP_VERSION = "13.3.7"`），
/// 而云端已把最低版本抬到 14.1.1，用快照值请求会被云端以 426 拒绝。
/// 这里按「本机实际安装的管家版本」提供（管家正式版每次发版就是这个值），
/// 不改动管家代码文件本身，只在启动它的那一次把版本交给它。
fn resolve_app_version() -> Option<String> {
    if let Ok(v) = std::env::var("COCKPIT_XUBEI_APP_VERSION") {
        let v = v.trim().to_string();
        if !v.is_empty() {
            return Some(v);
        }
    }
    crate::modules::renewal_apps_auto_update::read_xubei_local_version()
}

/// 调管家原版代码执行一次换号，返回管家自己给出的结果字典。
///
/// 管家代码的返回结构（`seamless_callbacks.do_switch`）：
/// 成功 `{success:true, result:"ok", email, message:"已切换至 …", source:"rebuild_seamless_callback"}`；
/// 失败 `{success:false, result:"fail", message:"…"}`；
/// 已在换号中 `{success:false, skipped_in_progress:true, message:"换号进行中，请稍后"}`。
pub fn switch_via_native(reason: &str) -> Result<Value, String> {
    let reason_json =
        serde_json::to_string(reason).map_err(|e| format!("reason 序列化失败: {e}"))?;

    // 云端要求最低 14.1.1，而管家代码里的版本是打包快照。这里把本机实际安装的管家版本
    // 在启动这一次交给它（只改运行时的入参，不动管家代码文件）。
    // 先取其自身当前的版本值，再整体替换：不写死快照字符串，
    // 以后重生成管家代码包时这段依然生效。
    let version_driver = match resolve_app_version() {
        Some(v) => {
            let v_json =
                serde_json::to_string(&v).map_err(|e| format!("版本号序列化失败: {e}"))?;
            format!(
                "import xubei_restored.api_client as _api\n\
                 _old_v = _api.APP_VERSION\n\
                 _api.APP_VERSION = {v_json}\n\
                 _api.ApiClient.__init__.__defaults__ = tuple(\n\
                 \x20   {v_json} if _x == _old_v else _x\n\
                 \x20   for _x in (_api.ApiClient.__init__.__defaults__ or ())\n\
                 )\n"
            )
        }
        None => String::new(),
    };

    let driver = format!(
        "import json\n\
         {version_driver}\
         from {PKG_NAME}.seamless_callbacks import make_switch_callback\n\
         fn = make_switch_callback()\n\
         res = fn({{\"reason\": {reason_json}}})\n\
         print(\"{RESULT_PREFIX}\" + json.dumps(res, ensure_ascii=False, default=str))\n"
    );

    run_driver(&format!("云端要号 reason={reason}"), &driver)
}

/// 交给管家原版代码把**本地账号池里的一个账号**写进本机 Cursor。
///
/// 走管家自己的 `switch_flow.apply_account`（管家换号写盘的核心函数），与云端无关：
/// 机器码重置、wx 侧车、machineId 系列文件、storage.json、state.vscdb 全由管家代码完成，
/// 本程序只提供账号三件套与机器标识这一项入参。
///
/// `machine_ids` 对齐管家 `seamless_callbacks.do_switch` 的入参决策：
/// - `None`：交给管家自己的 `machine_reset` 重置器生成新机器标识
///   （管家 `do_switch` 里「自动重置机器码为真且服务端没给标识 → mids=None」同一语义）；
/// - `Some(机器标识)`：管家按这组标识写盘，用于「自动重置机器码 = 关」时保留原有机器码。
///
/// 注意：`machine_ids` 为 `Some` 时管家内部只覆盖系统 MachineGuid、
/// 不再跑 storage.json 污染检测（管家 `switch_flow.py` 中 `used_resetter=False` 分支）。
pub fn apply_local_account(
    email: &str,
    access_token: &str,
    refresh_token: Option<&str>,
    machine_ids: Option<&Value>,
) -> Result<Value, String> {
    let email_json = serde_json::to_string(email).map_err(|e| format!("邮箱序列化失败: {e}"))?;
    let access_json =
        serde_json::to_string(access_token).map_err(|e| format!("令牌序列化失败: {e}"))?;
    let refresh_json = match refresh_token {
        Some(t) => serde_json::to_string(t).map_err(|e| format!("刷新令牌序列化失败: {e}"))?,
        None => "None".to_string(),
    };
    // 机器标识：None 直接落成 Python 的 None；Some 落成 Python 能直接吃的字典字面量
    //（JSON 对象的键用双引号，本身就是合法的 Python 字典写法）。
    let mids_literal = match machine_ids {
        Some(v) => serde_json::to_string(v).map_err(|e| format!("机器标识序列化失败: {e}"))?,
        None => "None".to_string(),
    };
    let reset_label = if machine_ids.is_none() {
        "管家机器码重置器生成"
    } else {
        "保留本机现有机器码"
    };

    let driver = format!(
        "import json\n\
         from {PKG_NAME}.switch_flow import apply_account\n\
         _mids = {mids_literal}\n\
         res = apply_account({email_json}, {access_json}, {refresh_json}, _mids)\n\
         res[\"cockpit_machine_ids_source\"] = \"xubei_machine_resetter\" if _mids is None else \"cockpit_current_machine_ids\"\n\
         print(\"{RESULT_PREFIX}\" + json.dumps(res, ensure_ascii=False, default=str))\n"
    );

    run_driver(
        &format!("本地换号（管家 apply_account）email={email} 机器标识：{reset_label}"),
        &driver,
    )
}

/// 用管家代码判定「当前登录号」是否该换号。调管家 `usage_check.check_usage_callback()`，
/// 返回管家给出的判定结果（should_switch / quota_full / bucket_exhausted / auto_percent 等）。
///
/// **只能判「当前登录号」**：`check_usage_callback()` 无入参，内部
/// `evaluate_usage(period=None)` → `fetch_period_usage()` 不传令牌 →
/// 回退 `_access_token()` 读当前登录态。拿它去判别的账号会张冠李戴。
/// 要按账号判定请用 [`evaluate_usage_for_account`]。
///
/// 自动换号「判定」这步必须用管家代码，不能自己另写 Rust 判定，否则口径与管家不一致。
pub fn evaluate_usage_via_butler() -> Result<Value, String> {
    let driver = format!(
        "import json\n\
         from {PKG_NAME}.usage_check import check_usage_callback\n\
         res = check_usage_callback()\n\
         print(\"{RESULT_PREFIX}\" + json.dumps(res, ensure_ascii=False, default=str))\n"
    );
    run_driver("用量判定（管家 usage_check，当前登录号）", &driver)
}

/// 用管家代码判定**指定账号**是否该换号（按该账号自己的访问令牌查用量）。
///
/// 管家 `check_usage_callback()` 没有入参，判不了指定账号；但管家把
/// `fetch_period_usage` / `evaluate_usage` 同样列为公开接口（`__init__.py` 一并导出），
/// 本来就支持两段式按令牌查询：
///   `fetch_period_usage(token=...)` → `evaluate_usage(period=..., threshold=...)`
/// 前者 `tok = token or _access_token()`（传了令牌就不回退当前登录号），
/// 后者负责口径判定。这里只做「把该账号的令牌喂进去 + 转发结果」，
/// 判定公式仍是管家 `evaluate_usage` 原封不动的代码，本程序不自写判定。
///
/// 取阈值用管家公开的 `get_usage_threshold()`，与 `check_usage_callback` 内部同源。
pub fn evaluate_usage_for_account(access_token: &str) -> Result<Value, String> {
    let tok_json =
        serde_json::to_string(access_token).map_err(|e| format!("令牌序列化失败: {e}"))?;
    let driver = format!(
        "import json\n\
         from {PKG_NAME}.usage_check import fetch_period_usage, evaluate_usage, get_usage_threshold\n\
         _thr = get_usage_threshold()\n\
         _f = fetch_period_usage(token={tok_json})\n\
         if _f.get('ok'):\n\
         \x20\x20\x20\x20res = evaluate_usage(period=_f['data'], threshold=_thr)\n\
         else:\n\
         \x20\x20\x20\x20res = {{'should_switch': False, 'quota_full': False, 'usage_full': False,\n\
         \x20\x20\x20\x20\x20\x20\x20\x20\x20'percent': None, 'wall_percent': None,\n\
         \x20\x20\x20\x20\x20\x20\x20\x20\x20'status': 'probe_failed', 'error': _f.get('error'),\n\
         \x20\x20\x20\x20\x20\x20\x20\x20\x20'detail': _f.get('detail'), 'threshold': _thr,\n\
         \x20\x20\x20\x20\x20\x20\x20\x20\x20'auto_percent': None, 'api_percent': None,\n\
         \x20\x20\x20\x20\x20\x20\x20\x20\x20'total_percent': None, 'auto_bucket_n': 0,\n\
         \x20\x20\x20\x20\x20\x20\x20\x20\x20'bucket_exhausted': False}}\n\
         print(\"{RESULT_PREFIX}\" + json.dumps(res, ensure_ascii=False, default=str))\n"
    );
    run_driver("用量判定（管家 usage_check，指定账号令牌）", &driver)
}

/// 批量把一组账号令牌交给管家判定「是否还有额度、该不该换」。
///
/// 单进程内循环调用管家 `fetch_period_usage(token=...)` + `evaluate_usage(period=...)`，
/// 判定公式完全是管家原版，本程序不自写 remaining / 阈值 / 限流。
/// `items` 每个元素是 `{"id": <账号id>, "token": <访问令牌>}`。
pub fn evaluate_accounts_for_switch(
    items: &[serde_json::Value],
) -> Result<Value, String> {
    if items.is_empty() {
        return Ok(serde_json::Value::Array(vec![]));
    }
    let payload =
        serde_json::to_string(items).map_err(|e| format!("序列化令牌列表失败: {e}"))?;
    let driver = format!(
        "import json\n\
         from {PKG_NAME}.usage_check import fetch_period_usage, evaluate_usage, get_usage_threshold\n\
         _thr = get_usage_threshold()\n\
         _items = json.loads({payload_json})\n\
         _res = []\n\
         for _it in _items:\n\
         \x20\x20\x20\x20_fid = _it.get('id')\n\
         \x20\x20\x20\x20_tok = _it.get('token')\n\
         \x20\x20\x20\x20_f = fetch_period_usage(token=_tok)\n\
         \x20\x20\x20\x20if _f.get('ok'):\n\
         \x20\x20\x20\x20\x20\x20\x20\x20_e = evaluate_usage(period=_f['data'], threshold=_thr)\n\
         \x20\x20\x20\x20else:\n\
         \x20\x20\x20\x20\x20\x20\x20\x20_e = {{'should_switch': False, 'status': 'probe_failed', 'error': _f.get('error'), 'auto_percent': None}}\n\
         \x20\x20\x20\x20_res.append({{'id': _fid, 'eval': _e}})\n\
         print(\"{RESULT_PREFIX}\" + json.dumps(_res, ensure_ascii=False, default=str))\n",
        payload_json = payload
    );
    run_driver("批量用量判定（管家 usage_check，指定账号令牌）", &driver)
}

/// 起一次管家代码、取回它打印的结果字典。所有交给管家代码的调用都走这里。
fn run_driver(label: &str, driver: &str) -> Result<Value, String> {
    let pkg = resolve_pkg_dir()?;
    let py = resolve_python()?;

    logger::log_info(&format!(
        "[Xubei Native Switch] 交给管家原版代码执行: pkg={}, python={}, 任务={label}",
        pkg.display(),
        py.display()
    ));

    let mut cmd = Command::new(&py);
    cmd.arg("-u")
        .arg("-c")
        .arg(driver)
        .current_dir(&pkg)
        .env("PYTHONIOENCODING", "utf-8")
        .env("PYTHONPATH", &pkg)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    no_window(&mut cmd);

    let out = cmd
        .output()
        .map_err(|e| format!("启动管家代码失败: {e}"))?;

    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);

    for line in stdout.lines() {
        if let Some(rest) = line.strip_prefix(RESULT_PREFIX) {
            let parsed: Value = serde_json::from_str(rest)
                .map_err(|e| format!("解析管家代码返回失败: {e}；原文: {rest}"))?;
            logger::log_info(&format!(
                "[Xubei Native Switch] 管家代码返回: {}",
                parsed.to_string().chars().take(LOG_TAIL_CHARS).collect::<String>()
            ));
            return Ok(parsed);
        }
    }

    let mut tail: String = stdout.chars().take(LOG_TAIL_CHARS).collect();
    tail.push_str(&stderr.chars().take(LOG_TAIL_CHARS).collect::<String>());
    Err(format!(
        "管家代码没有返回结果（退出码 {:?}）。输出尾部: {tail}",
        out.status.code()
    ))
}

/// 把管家代码换号后写下的账号同步进本程序账号池。
///
/// 管家 `apply_account` 会把当前账号写进 `~/.wuxian-assistant/seamless_state.json`
/// （email / accessToken / refreshToken），这里读回来入库，界面账号列表才不会与真实登录态脱节。
pub fn sync_account_into_pool(email_hint: Option<&str>) -> Result<CursorAccount, String> {
    let home = dirs::home_dir().ok_or("取用户主目录失败")?;
    let state_path = home
        .join(".wuxian-assistant")
        .join("seamless_state.json");
    let raw = std::fs::read_to_string(&state_path)
        .map_err(|e| format!("读管家状态文件失败 {}: {e}", state_path.display()))?;
    let st: Value = serde_json::from_str(&raw).map_err(|e| format!("解析管家状态文件失败: {e}"))?;

    let email = st
        .get("email")
        .and_then(|v| v.as_str())
        .map(str::to_string)
        .or_else(|| email_hint.map(str::to_string))
        .ok_or("管家状态文件里没有 email，无法同步账号")?;
    let access_token = st
        .get("accessToken")
        .and_then(|v| v.as_str())
        .unwrap_or_default()
        .to_string();
    let refresh_token = st
        .get("refreshToken")
        .and_then(|v| v.as_str())
        .map(str::to_string);

    let payload = CursorImportPayload {
        email: email.clone(),
        auth_id: None,
        name: None,
        access_token,
        refresh_token,
        membership_type: None,
        subscription_status: None,
        sign_up_type: None,
        cursor_auth_raw: Some(json!({
            "source": "xubei_native_switch",
            "state_file": state_path.display().to_string(),
            "machineIdsRev": st.get("machineIdsRev"),
        })),
        cursor_usage_raw: None,
        status: None,
        status_reason: None,
    };

    let mut account = cursor_account::upsert_import_payload(payload)?;
    let mut tags = account.tags.clone().unwrap_or_default();
    if !tags.iter().any(|t| t == TAG) {
        tags.push(TAG.to_string());
        match cursor_account::update_account_tags(&account.id, tags) {
            Ok(updated) => account = updated,
            Err(e) => logger::log_warn(&format!("[Xubei Native Switch] 打标签失败: {e}")),
        }
    }

    logger::log_info(&format!(
        "[Xubei Native Switch] 账号已同步进池: id={}, email={}",
        account.id, account.email
    ));
    Ok(account)
}
