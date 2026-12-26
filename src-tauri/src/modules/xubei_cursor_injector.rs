//! 续杯管家注入（对齐原版 `cursor_injector.inject`）。
//! alone：workbench i0/i1/i2/wxCsum + exthost 头钩 + main 动态 machineId。
//!
//! Pro 物料（`_pro_patches.json` / `i3_membership.js` / `i_pro_exthost_wx.js`）随包入库，
//! 对齐原版 payloads 目录；**不提供写盘 Pro 注入、无 UI/换号接线**（与原版「换号不跑 Pro」一致）。

use std::fs;
use std::path::{Path, PathBuf};

use crate::modules::{cursor_instance, logger};

const WXV: &str = "13.3.6-re";
/// WP-6 / E3：`TOAST_BOOTSTRAP` 的落盘标记，用于判定「这段兜底是否已经在 workbench 里」。
const TOAST_MARKER: &str = "/*csToast*/";
/// WP-6 / E3：Cursor 侧 toast 兜底引导。
///
/// 背景（本轮实读资源得出，非转述）：
/// - `$csSuccess` / `$csError` 等 helper 定义在 `i1_block.js` 里，但它被包在
///   `if(!window.store && e && typeof e.get==='function' && typeof e.set==='function')` 守卫内。
///   一旦 `window.store` 已存在，或锚点处的 `this` 不满足 get/set，**helper 根本不会被定义**。
/// - i2（`_inject_payloads_318_body.txt`）的换号轮询用 `if(window.$csSuccess){window.$csSuccess('账号已切换: '+email)}`
///   调用，helper 缺失时这一段会被静默跳过 —— 表现就是「换号成功但 Cursor 里没有 toast」。
///
/// 本兜底把 helper 定义**移出** store 绑定守卫：幂等（已存在则直接 return）、
/// 不覆盖既有定义、不读写 `window.store`。它只消除「helper 未定义」这一个失败模式；
/// toast 最终能否出现仍取决于注入是否生效、token 是否被应用、email 是否相对上次发生变化。
const TOAST_BOOTSTRAP: &str = "/*csToast*/;!function(){try{if(window.$csSuccess)return;var c=null,i=0;function ic(){if(c)return c;c=document.createElement('div');c.id='cs-notifications';c.style.cssText='position:fixed;top:20px;right:20px;z-index:999999;display:flex;flex-direction:column;gap:8px;max-width:400px';document.body.appendChild(c);return c}function rm(id){if(!c)return;var n=c.querySelector('[data-id=\"'+id+'\"]');if(n&&n.parentNode)n.parentNode.removeChild(n);if(c&&c.children.length===0&&c.parentNode){c.parentNode.removeChild(c);c=null}}function mk(m,t){try{var k=ic(),id=++i,n=document.createElement('div');n.dataset.id=id;n.style.cssText='background:#ffffff;border:1px solid #e2e8f0;border-left:3px solid '+(t==='error'?'#f48771':t==='warning'?'#cca700':'#4ec9b0')+';padding:12px 16px;border-radius:6px;box-shadow:0 4px 12px rgba(15,23,42,.08);color:#1e293b;font-size:13px;line-height:1.4;font-family:-apple-system,BlinkMacSystemFont,\"Segoe UI\",Roboto,sans-serif;min-width:320px';n.textContent=m;k.appendChild(n);setTimeout(function(){rm(id)},5000);return id}catch(_e){return 0}}window.$csSuccess=function(m){return mk(m,'success')};window.$csError=function(m){return mk(m,'error')};window.$csWarning=function(m){return mk(m,'warning')};window.$csInfo=function(m){return mk(m,'info')};window.$csLoading=function(m){return mk(m,'info')};window.$csHideLoading=function(id){rm(id)}}catch(_e){}}();";
const I0_CLEAN: &str = "_showNotification(){const e=";
const I0_INJECTED: &str = "_showNotification(){return;/*i0*/const e=";
const ANCHOR_I1: &str = "this.cache=await this.database.getItems()))";
const CHECKSUM_CLEAN: &str =
    "header.set(\"x-cursor-checksum\",t===void 0?`${q}${e}`:`${q}${e}/${t}`)";
const MAIN_MID_CLEAN: &str = "async getMachineId(){return this._telemetryService.machineId}";
const MAIN_MAC_CLEAN: &str = "async getMacMachineId(){return this._telemetryService.macMachineId}";

const I1_BLOCK: &str = include_str!("../../resources/xubei_inject/i1_block.js");
const I2_BODY: &str = include_str!("../../resources/xubei_inject/_inject_payloads_318_body.txt");
const EXTHOST_BLOCK: &str = include_str!("../../resources/xubei_inject/exthost_block.js");
const CHECKSUM_INJECTED: &str = include_str!("../../resources/xubei_inject/checksum_injected.js");
const MAIN_MID: &str = include_str!("../../resources/xubei_inject/main_getMachineId.js");
const MAIN_MAC: &str = include_str!("../../resources/xubei_inject/main_getMacMachineId.js");
/// 原版 Pro 物料随包（只作资源对齐；无写盘入口）。
const PRO_PATCHES_JSON: &str = include_str!("../../resources/xubei_inject/_pro_patches.json");
const I3_MEMBERSHIP: &str = include_str!("../../resources/xubei_inject/i3_membership.js");
const I_PRO_EXTHOST_WX: &str = include_str!("../../resources/xubei_inject/i_pro_exthost_wx.js");

/// WP-6 / E3：workbench 是否已带 toast 兜底引导落盘标记（纯字符串判定，便于单测）。
pub fn workbench_has_toast_bootstrap(text: &str) -> bool {
    text.contains(TOAST_MARKER)
}

/// WP-6 / E3：把 toast 兜底引导插入到 workbench 文本（幂等；已存在则原样返回）。
///
/// 只做纯文本变换，不做任何 IO —— IO 留给 `inject_basic`，这样这段行为可以单测。
fn ensure_toast_bootstrap(text: &str) -> (String, bool) {
    if workbench_has_toast_bootstrap(text) {
        return (text.to_string(), false);
    }
    (format!("{TOAST_BOOTSTRAP}{text}"), true)
}

fn i2_block(wxv: &str) -> String {
    let mut body = I2_BODY.trim_end().to_string();
    if !body.ends_with("/*i2e*/") {
        body.push_str("/*i2e*/");
    }
    format!("/*i2s*//*wxv={wxv}*/{body}")
}

fn resolve_app_paths(cursor_exe: &Path) -> Result<(PathBuf, PathBuf, PathBuf), String> {
    let root = cursor_exe
        .parent()
        .ok_or_else(|| "无法解析 Cursor 安装根".to_string())?;
    let app = root.join("resources").join("app");
    let workbench = app.join("out/vs/workbench/workbench.desktop.main.js");
    let exthost = app.join("out/vs/workbench/api/node/extensionHostProcess.js");
    let main_js = app.join("out/main.js");
    if !workbench.is_file() {
        return Err(format!("缺少 workbench: {}", workbench.display()));
    }
    if !exthost.is_file() {
        return Err(format!("缺少 exthost: {}", exthost.display()));
    }
    if !main_js.is_file() {
        return Err(format!("缺少 main.js: {}", main_js.display()));
    }
    Ok((workbench, exthost, main_js))
}

fn backup_once(path: &Path) -> Result<(), String> {
    let bak = PathBuf::from(format!("{}.bak", path.display()));
    if !bak.exists() {
        fs::copy(path, &bak).map_err(|e| format!("备份 {} 失败: {e}", path.display()))?;
    }
    Ok(())
}

fn cursor_exe_running() -> bool {
    #[cfg(windows)]
    {
        let out = std::process::Command::new("tasklist")
            .args(["/FI", "IMAGENAME eq Cursor.exe", "/NH"])
            .output();
        if let Ok(o) = out {
            let s = String::from_utf8_lossy(&o.stdout).to_lowercase();
            return s.contains("cursor.exe");
        }
    }
    false
}

fn inject_workbench(text: &str, wxv: &str) -> Result<(String, Vec<String>), String> {
    let mut logs = Vec::new();
    let mut text = text.to_string();
    if text.contains("/*i1s*/")
        && text.contains("/*i2s*/")
        && text.contains("/*i0*/")
        && text.contains("/*wxCsum*/")
    {
        let refreshed = regex_lite_replace_wxv(&text, wxv);
        logs.push("workbench 已注入，仅刷新 wxv".into());
        // WP-6 / E3：旧产物里没有 toast 兜底，这里补打一次（幂等，不改既有 helper）。
        let (patched, added) = ensure_toast_bootstrap(&refreshed);
        if added {
            logs.push("已补 toast 兜底引导".into());
        }
        return Ok((patched, logs));
    }
    if !text.contains(ANCHOR_I1) {
        return Err("未找到注入点 i1 锚点（database.getItems），Cursor 版本可能不兼容".into());
    }
    if !text.contains(CHECKSUM_CLEAN) && !text.contains("/*wxCsum*/") {
        return Err("未找到注入点 checksum 原文，Cursor 版本可能不兼容".into());
    }
    if !text.contains(I0_CLEAN) && !text.contains("/*i0*/") {
        return Err("未找到注入点 i0（_showNotification），Cursor 版本可能不兼容".into());
    }
    if !text.contains("/*i0*/") {
        text = text.replacen(I0_CLEAN, I0_INJECTED, 1);
        logs.push("已打 i0".into());
    }
    if !text.contains("/*i1s*/") {
        let block = format!("{}{}", I1_BLOCK, i2_block(wxv));
        text = text.replacen(ANCHOR_I1, &format!("{ANCHOR_I1}{block}"), 1);
        logs.push("已打 i1+i2".into());
    } else if !text.contains("/*i2s*/") {
        text = text.replacen("/*i1e*/", &format!("/*i1e*/{}", i2_block(wxv)), 1);
        logs.push("已补 i2".into());
    }
    if !text.contains("/*wxCsum*/") {
        let inj = format!("{}/*wxCsum*/", CHECKSUM_INJECTED.trim_end());
        text = text.replacen(CHECKSUM_CLEAN, &inj, 1);
        logs.push("已打 wxCsum".into());
    }
    // WP-6 / E3：新注入产物同样带 toast 兜底（幂等）。
    let (text, added) = ensure_toast_bootstrap(&text);
    if added {
        logs.push("已打 toast 兜底引导".into());
    }
    Ok((text, logs))
}

fn regex_lite_replace_wxv(text: &str, wxv: &str) -> String {
    // 仅替换 /*wxv=...*/ 出现的前两处（与原版 count=2 对齐意图）
    let mut out = String::with_capacity(text.len() + 16);
    let mut rest = text;
    let mut n = 0usize;
    let needle_start = "/*wxv=";
    while n < 2 {
        if let Some(i) = rest.find(needle_start) {
            out.push_str(&rest[..i]);
            out.push_str(&format!("/*wxv={wxv}*/"));
            let after = &rest[i + needle_start.len()..];
            if let Some(j) = after.find("*/") {
                rest = &after[j + 2..];
                n += 1;
                continue;
            }
            // 畸形标记：原样拼回并停止
            out.push_str(needle_start);
            out.push_str(after);
            return out;
        }
        break;
    }
    out.push_str(rest);
    out
}

fn inject_exthost(text: &str, wxv: &str) -> (String, Vec<String>) {
    if text.contains("/*wxEhS*/") {
        return (regex_lite_replace_wxv(text, wxv), vec!["exthost 已注入，仅刷新 wxv".into()]);
    }
    let block = regex_lite_replace_wxv(EXTHOST_BLOCK, wxv);
    (format!("{block}{text}"), vec!["已打 exthost 头钩".into()])
}

fn inject_main(text: &str) -> Result<(String, Vec<String>), String> {
    if text.contains("global.__cs_mid") {
        return Ok((text.to_string(), vec!["main.js 已动态 patch".into()]));
    }
    if !text.contains(MAIN_MID_CLEAN) {
        return Err("main.js 未找到原始 getMachineId，版本可能不兼容".into());
    }
    if !text.contains(MAIN_MAC_CLEAN) {
        return Err("main.js 未找到原始 getMacMachineId，版本可能不兼容".into());
    }
    let mut t = text.replacen(MAIN_MID_CLEAN, MAIN_MID.trim_end(), 1);
    t = t.replacen(MAIN_MAC_CLEAN, MAIN_MAC.trim_end(), 1);
    Ok((t, vec!["已打 main.js getMachineId/getMacMachineId".into()]))
}

/// workbench 是否已含 CursorSeamless（i2）。
pub fn workbench_has_basic_i2(cursor_exe: &Path) -> bool {
    resolve_app_paths(cursor_exe)
        .ok()
        .and_then(|(wb, _, _)| fs::read_to_string(wb).ok())
        .map(|t| t.contains("/*i2s*/") && t.contains("__csSeamlessRunning"))
        .unwrap_or(false)
}

pub fn basic_inject_status_ok(cursor_exe: &Path) -> bool {
    let Ok((wb, eh, main_js)) = resolve_app_paths(cursor_exe) else {
        return false;
    };
    let Ok(wt) = fs::read_to_string(wb) else {
        return false;
    };
    let Ok(et) = fs::read_to_string(eh) else {
        return false;
    };
    let Ok(mt) = fs::read_to_string(main_js) else {
        return false;
    };
    wt.contains("/*i0*/")
        && wt.contains("/*i1s*/")
        && wt.contains("/*i2s*/")
        && wt.contains("/*wxCsum*/")
        && et.contains("/*wxEhS*/")
        && mt.contains("global.__cs_mid")
}

/// Pro 物料是否已随包（对齐原版 payloads；`enabled=false` 表示本进程不提供写盘 Pro 注入）。
pub fn pro_assets_status() -> serde_json::Value {
    serde_json::json!({
        "bundled": !PRO_PATCHES_JSON.is_empty()
            && !I3_MEMBERSHIP.is_empty()
            && !I_PRO_EXTHOST_WX.is_empty(),
        "files": [
            "_pro_patches.json",
            "i3_membership.js",
            "i_pro_exthost_wx.js"
        ],
        "patches_bytes": PRO_PATCHES_JSON.len(),
        "i3_bytes": I3_MEMBERSHIP.len(),
        "exthost_pro_bytes": I_PRO_EXTHOST_WX.len(),
        "enabled": false,
        "note": "物料在仓；无 Pro 写盘入口、无 UI/换号接线"
    })
}

/// 只读：当前 Cursor 安装是否已带 Pro 标记（不写盘）。
pub fn workbench_has_pro_markers(cursor_exe: &Path) -> bool {
    resolve_app_paths(cursor_exe)
        .ok()
        .and_then(|(wb, eh, _)| {
            let wt = fs::read_to_string(wb).ok()?;
            let et = fs::read_to_string(eh).ok()?;
            Some(
                wt.contains("/*i3s*/")
                    && wt.contains("/*i3e*/")
                    && (wt.contains("/*wxPure*/") || wt.contains("/*wxTab*/"))
                    && (et.contains("/*wxFetchIntercept*/") || et.contains("/*wxExtV*/")),
            )
        })
        .unwrap_or(false)
}

/// Basic 注入入口。默认 Cursor 在跑则拒绝写盘（与原版一致）。
pub fn inject_basic(allow_live_write: bool) -> Result<String, String> {
    if !allow_live_write && cursor_exe_running() {
        return Err(
            "Cursor 正在运行，已拒绝写盘注入。请先关闭 Cursor 后再点「注入」（或允许热写）。"
                .into(),
        );
    }
    let exe = cursor_instance::resolve_cursor_launch_path()
        .map_err(|_| "未找到 Cursor 安装路径".to_string())?;
    let (wb, eh, main_js) = resolve_app_paths(&exe)?;
    let mut steps: Vec<String> = Vec::new();

    backup_once(&wb)?;
    let (wb_text, logs) = inject_workbench(&fs::read_to_string(&wb).map_err(|e| e.to_string())?, WXV)?;
    steps.extend(logs);
    fs::write(&wb, wb_text).map_err(|e| format!("写 workbench 失败: {e}"))?;

    backup_once(&eh)?;
    let (eh_text, logs) = inject_exthost(&fs::read_to_string(&eh).map_err(|e| e.to_string())?, WXV);
    steps.extend(logs);
    fs::write(&eh, eh_text).map_err(|e| format!("写 exthost 失败: {e}"))?;

    backup_once(&main_js)?;
    let (main_text, logs) =
        inject_main(&fs::read_to_string(&main_js).map_err(|e| e.to_string())?)?;
    steps.extend(logs);
    fs::write(&main_js, main_text).map_err(|e| format!("写 main.js 失败: {e}"))?;

    if !basic_inject_status_ok(&exe) {
        return Err(format!(
            "注入后 Basic 状态检查未全绿。steps={}",
            steps.join(" | ")
        ));
    }
    let msg = format!("Basic 注入成功\n{}", steps.join("\n"));
    logger::log_info(&format!("[Xubei Inject Basic] {msg}"));
    Ok(msg)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn toast_bootstrap_is_idempotent() {
        // 前置条件必须成立，否则是恒真绿测。
        assert!(
            workbench_has_toast_bootstrap(TOAST_BOOTSTRAP),
            "前置失败：TOAST_BOOTSTRAP 自身必须带落盘标记"
        );
        let (first, added1) = ensure_toast_bootstrap("var a=1;");
        assert!(added1, "首次插入必须返回 added=true");
        assert!(workbench_has_toast_bootstrap(&first));
        let (second, added2) = ensure_toast_bootstrap(&first);
        assert!(!added2, "重复插入必须返回 added=false（幂等）");
        assert_eq!(first, second, "幂等要求文本不再变化");
    }

    #[test]
    fn toast_bootstrap_defines_helper_outside_store_guard() {
        // i2 的调用形态是 `if(window.$csSuccess){window.$csSuccess(...)}`；
        // 兜底必须真的定义 $csSuccess，且不含 window.store 守卫。
        assert!(TOAST_BOOTSTRAP.contains("window.$csSuccess="));
        assert!(
            !TOAST_BOOTSTRAP.contains("window.store"),
            "兜底不得依赖 window.store，否则仍会在 store 已存在时失效"
        );
        assert!(TOAST_BOOTSTRAP.contains("cs-notifications"));
    }

    #[test]
    fn toast_bootstrap_does_not_overwrite_existing_helper() {
        assert!(
            TOAST_BOOTSTRAP.contains("if(window.$csSuccess)return;"),
            "已存在 helper 时必须直接 return，不覆盖既有定义"
        );
    }

    /// 造一份满足 `inject_workbench` 三个锚点的最小 workbench 文本。
    fn fake_clean_workbench() -> String {
        format!(
            "var x=1;{I0_CLEAN}return e._show();}};{CHECKSUM_CLEAN};\
             async f(){{(this.cache=await this.database.getItems()))}}"
        )
    }

    #[test]
    fn fresh_inject_carries_toast_bootstrap() {
        let (out, logs) = inject_workbench(&fake_clean_workbench(), WXV)
            .expect("前置失败：最小 workbench 文本必须能注入成功");
        assert!(
            workbench_has_toast_bootstrap(&out),
            "新注入产物必须带 toast 兜底；logs={:?}",
            logs
        );
        assert!(logs.iter().any(|l| l.contains("toast")), "logs={:?}", logs);
    }

    #[test]
    fn already_injected_workbench_gets_toast_backfilled() {
        // 模拟历史产物：四个注入标记都在，但没有 toast 兜底。
        let legacy = format!(
            "{}{}{}/*i2s*//*i0*//*wxCsum*//*wxv=13.3.6-re*/var x=1;",
            "/*i1s*/", I0_INJECTED, CHECKSUM_CLEAN
        );
        assert!(
            !workbench_has_toast_bootstrap(&legacy),
            "前置失败：构造的 legacy 文本本就不该带 toast 标记"
        );
        let (out, logs) =
            inject_workbench(&legacy, WXV).expect("前置失败：已注入态应走刷新分支");
        assert!(
            workbench_has_toast_bootstrap(&out),
            "历史产物补打后必须带 toast 兜底；logs={:?}",
            logs
        );
        // 幂等：再走一次不应重复插入
        let (again, logs2) = inject_workbench(&out, WXV).expect("二次刷新应成功");
        assert!(!logs2.iter().any(|l| l.contains("toast")), "logs2={:?}", logs2);
        assert_eq!(out, again);
    }
}
