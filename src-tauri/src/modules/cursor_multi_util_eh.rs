//! 仅多开安装：复刻续杯 util / ExtHost 注入。
//! 读本实例 `cockpit-seamless/active_token`，禁止写全局家目录，禁止动默认安装。

use std::fs;
use std::path::{Path, PathBuf};

use crate::modules::atomic_write;
use crate::modules::logger;

const UTIL_S: &str = "/*cockpit-util-s*/";
const UTIL_E: &str = "/*cockpit-util-e*/";
const EH_S: &str = "/*cockpit-eh-s*/";
const EH_E: &str = "/*cockpit-eh-e*/";

/// 对齐续杯 util：500ms 读令牌文件，拦截 cursor.sh/com 的 http2/http1 把 Bearer 换成实例号。
/// 路径改为 `--user-data-dir` 下 `cockpit-seamless/`，不是 `~/.cursor-renewal`。
// Cursor 多开安装 package.json 为 type:module，裸 require 不存在；须 createRequire。
const UTIL_BODY: &str = r#"/*cockpit-util-s*/import{createRequire as __ckCR}from"node:module";(function(){try{if(globalThis.__cockpitUtilPatched)return;globalThis.__cockpitUtilPatched=1;var req=typeof require==="function"?require:null;try{if(!req)req=__ckCR(import.meta.url);}catch(_cr){}if(!req)return;var fs=req("fs"),path=req("path"),http2=req("http2"),http=req("http");function ud(){var a=process.argv||[];for(var i=0;i<a.length;i++){var s=String(a[i]||"");if(s==="--user-data-dir"&&a[i+1])return String(a[i+1]);if(s.indexOf("--user-data-dir=")===0)return s.slice(16);}return "";}var base=ud();if(!base)return;var seam=path.join(base,"cockpit-seamless");var tf=path.join(seam,"active_token");var of=path.join(seam,"machine_id_override.json");var lf=path.join(seam,"util_patch.log");function LG(m){try{try{var st=fs.statSync(lf);if(st.size>524288)fs.writeFileSync(lf,"");}catch(_s){}fs.appendFileSync(lf,"["+new Date().toISOString()+"] "+m+"\n");}catch(_e){}}var tk=null,tt=0;function GT(){var n=Date.now();if(n-tt>500){tt=n;try{tk=(fs.readFileSync(tf,"utf8")||"").trim()||null;}catch(e){tk=null;}}return tk;}var mp=null,mt=0;function GM(){var n=Date.now();if(n-mt>500){mt=n;try{var r=JSON.parse(fs.readFileSync(of,"utf8"));mp=Array.isArray(r&&r.mappings)?r.mappings.filter(function(m){return m&&typeof m.old==="string"&&typeof m.new==="string"&&m.old.length>=8;}):[];}catch(e){mp=[];}}return mp||[];}function SR(s){if(typeof s!=="string")return s;var map=GM();if(!map.length)return s;var o=s;for(var i=0;i<map.length;i++){var m=map[i];if(o.indexOf(m.old)!==-1)o=o.split(m.old).join(m.new);}return o;}function PH(h){if(!h||typeof h!=="object")return;try{var keys=Object.keys(h);for(var i=0;i<keys.length;i++){var k=keys[i],v=h[k];if(typeof v==="string"){var nv=SR(v);if(nv!==v)h[k]=nv;}else if(Array.isArray(v)){h[k]=v.map(function(x){return typeof x==="string"?SR(x):x;});}}}catch(e){}}function BR(buf){var map=GM();if(!buf||buf.length<8||!map.length)return buf;var out=buf;for(var i=0;i<map.length;i++){var m=map[i];if(m.old.length!==m.new.length)continue;var ob=Buffer.from(m.old,"utf8"),nb=Buffer.from(m.new,"utf8");if(ob.length!==nb.length)continue;var idx=0,w=null;while(true){var f=out.indexOf(ob,idx);if(f===-1)break;if(w===null)w=Buffer.from(out);nb.copy(w,f);idx=f+ob.length;}if(w!==null)out=w;}return out;}function PB(b){if(b==null)return b;try{if(typeof b==="string")return SR(b);if(Buffer.isBuffer(b))return BR(b);if(b instanceof Uint8Array)return BR(Buffer.from(b.buffer,b.byteOffset,b.byteLength));}catch(e){}return b;}function authOf(sess){try{var syms=Object.getOwnPropertySymbols(sess);for(var i=0;i<syms.length;i++){if(String(syms[i]).indexOf("authority")>=0)return String(sess[syms[i]]||"");} }catch(e){}return "";}function isCurHost(h){h=String(h||"");return h.indexOf("cursor.sh")>=0||h.indexOf("cursor.com")>=0;}try{var proto=null;try{var t=http2.connect("http://127.0.0.1:1");t.on("error",function(){});proto=Object.getPrototypeOf(t);try{t.destroy();}catch(e){}}catch(e){LG("get proto failed: "+e);}if(proto&&typeof proto.request==="function"&&!proto.__ckUtilPatched){proto.__ckUtilPatched=true;var orig=proto.request;proto.request=function(headers){try{var a=authOf(this);var tok=GT();if(headers&&typeof headers==="object"){if(tok&&isCurHost(a||headers[":authority"]||headers.host||"")){if(typeof headers.set==="function")headers.set("authorization","Bearer "+tok);else headers.authorization="Bearer "+tok;}PH(headers);}var rs=orig.apply(this,arguments);try{var ow=rs.write?rs.write.bind(rs):null;if(ow)rs.write=function(c){return ow(PB(c));};var oe=rs.end?rs.end.bind(rs):null;if(oe)rs.end=function(c){if(c==null)return oe();return oe(PB(c));};}catch(e){}return rs;}catch(e){LG("hook err "+e);return orig.apply(this,arguments);}};LG("util patch loaded");}else{LG("util proto unavailable or already patched");}}catch(e){LG("util patch fatal "+e);}try{var OM=http.OutgoingMessage,CR=http.ClientRequest;var isCur=function(rq){try{if(!rq)return false;var cands=[rq.host,rq.getHeader&&rq.getHeader("host"),rq.getHeader&&rq.getHeader(":authority"),rq.path];for(var i=0;i<cands.length;i++){if(cands[i]&&isCurHost(cands[i]))return true;}return false;}catch(e){return false;}};if(OM&&OM.prototype&&!OM.prototype.__ckH1P){OM.prototype.__ckH1P=true;var oSet=OM.prototype.setHeader;OM.prototype.setHeader=function(name,value){try{if(isCur(this)&&typeof name==="string"){if(String(name).toLowerCase()==="authorization"){var tok=GT();if(tok)value="Bearer "+tok;}else if(typeof value==="string")value=SR(value);}}catch(e){}return oSet.call(this,name,value);};}if(CR&&CR.prototype&&!CR.prototype.__ckH1BP){CR.prototype.__ckH1BP=true;var oW=CR.prototype.write,oE=CR.prototype.end;CR.prototype.write=function(chunk){try{if(isCur(this)&&chunk!=null)arguments[0]=PB(chunk);}catch(e){}return oW.apply(this,arguments);};CR.prototype.end=function(chunk){try{if(isCur(this)&&chunk!=null&&typeof chunk!=="function")arguments[0]=PB(chunk);}catch(e){}return oE.apply(this,arguments);};}}catch(e){LG("util h1 patch fatal "+e);}}catch(e){}})();/*cockpit-util-e*/"#;

/// 对齐续杯 ExtHost：同样读实例目录令牌，拦 fetch/https/http2。
const EH_BODY: &str = r#"/*cockpit-eh-s*/import{createRequire as __ckCR}from"node:module";(function(){try{if(globalThis.__cockpitEhPatched)return;globalThis.__cockpitEhPatched=1;var req=typeof require==="function"?require:null;try{if(!req)req=__ckCR(import.meta.url);}catch(_cr){}if(!req)return;var fs=req("fs"),path=req("path"),http2=req("http2"),https=req("https"),http=req("http");function ud(){var a=process.argv||[];for(var i=0;i<a.length;i++){var s=String(a[i]||"");if(s==="--user-data-dir"&&a[i+1])return String(a[i+1]);if(s.indexOf("--user-data-dir=")===0)return s.slice(16);}try{if(process.env.VSCODE_CWD){}}catch(_e){}return "";}var base=ud();if(!base)return;var seam=path.join(base,"cockpit-seamless");var tf=path.join(seam,"active_token");var of=path.join(seam,"machine_id_override.json");var lf=path.join(seam,"eh_patch.log");function LG(m){try{try{var st=fs.statSync(lf);if(st.size>524288)fs.writeFileSync(lf,"");}catch(_s){}fs.appendFileSync(lf,"["+new Date().toISOString()+"] "+m+"\n");}catch(_e){}}var tk=null,tt=0;function GT(){var n=Date.now();if(n-tt>500){tt=n;try{tk=(fs.readFileSync(tf,"utf8")||"").trim()||null;}catch(e){tk=null;}}return tk;}var mp=null,mt=0;function GM(){var n=Date.now();if(n-mt>500){mt=n;try{var r=JSON.parse(fs.readFileSync(of,"utf8"));mp=Array.isArray(r&&r.mappings)?r.mappings.filter(function(m){return m&&typeof m.old==="string"&&typeof m.new==="string"&&m.old.length>=8;}):[];}catch(e){mp=[];}}return mp||[];}function SR(s){if(typeof s!=="string")return s;var map=GM();if(!map.length)return s;var o=s;for(var i=0;i<map.length;i++){var m=map[i];if(o.indexOf(m.old)!==-1)o=o.split(m.old).join(m.new);}return o;}function PH(h){if(!h||typeof h!=="object")return;try{var keys=Object.keys(h);for(var i=0;i<keys.length;i++){var k=keys[i],v=h[k];if(typeof v==="string"){var nv=SR(v);if(nv!==v)h[k]=nv;}else if(Array.isArray(v)){h[k]=v.map(function(x){return typeof x==="string"?SR(x):x;});}}}catch(e){}}function BR(buf){var map=GM();if(!buf||buf.length<8||!map.length)return buf;var out=buf;for(var i=0;i<map.length;i++){var m=map[i];if(m.old.length!==m.new.length)continue;var ob=Buffer.from(m.old,"utf8"),nb=Buffer.from(m.new,"utf8");if(ob.length!==nb.length)continue;var idx=0,w=null;while(true){var f=out.indexOf(ob,idx);if(f===-1)break;if(w===null)w=Buffer.from(out);nb.copy(w,f);idx=f+ob.length;}if(w!==null)out=w;}return out;}function PB(b){if(b==null)return b;try{if(typeof b==="string"){var t=b.trim();if(t.charAt(0)==="{"||t.charAt(0)==="["){try{return SR(JSON.stringify(JSON.parse(b)));}catch(e){}}return SR(b);}if(Buffer.isBuffer(b))return BR(b);if(b instanceof Uint8Array)return BR(Buffer.from(b.buffer,b.byteOffset,b.byteLength));}catch(e){}return b;}function isCurU(u){u=String(u||"");return u.indexOf("cursor.sh")>=0||u.indexOf("cursor.com")>=0;}function wrapReq(rq){try{var ow=rq.write?rq.write.bind(rq):null;if(ow)rq.write=function(c){return ow(PB(c));};var oe=rq.end?rq.end.bind(rq):null;if(oe)rq.end=function(c){if(c==null)return oe();return oe(PB(c));};}catch(e){}}try{var oC=http2.connect;http2.connect=function(a){var s=oC.apply(http2,arguments);if(typeof a==="string"&&isCurU(a)){var oR=s.request.bind(s);s.request=function(h){var tok=GT();if(tok&&h){if(typeof h.set==="function")h.set("authorization","Bearer "+tok);else h.authorization="Bearer "+tok;}PH(h);var rs=oR.apply(s,arguments);wrapReq(rs);return rs;};}return s;};}catch(e){}try{var oR=https.request;https.request=function(o){var ish=o&&typeof o==="object"&&o.hostname&&isCurU(o.hostname);if(ish){if(!o.headers)o.headers={};var tok=GT();if(tok)o.headers.authorization="Bearer "+tok;PH(o.headers);}var rq=oR.apply(https,arguments);if(ish)wrapReq(rq);return rq;};}catch(e){}try{var OM=http.OutgoingMessage,CR=http.ClientRequest;var isCur=function(rq){try{if(!rq)return false;var cands=[rq.host,rq.getHeader&&rq.getHeader("host"),rq.path];for(var i=0;i<cands.length;i++){if(cands[i]&&isCurU(cands[i]))return true;}return false;}catch(e){return false;}};if(OM&&OM.prototype&&!OM.prototype.__ckEhH1){OM.prototype.__ckEhH1=true;var oS=OM.prototype.setHeader;OM.prototype.setHeader=function(n,v){try{if(isCur(this)&&typeof n==="string"){if(String(n).toLowerCase()==="authorization"){var tok=GT();if(tok)v="Bearer "+tok;}else if(typeof v==="string")v=SR(v);}}catch(e){}return oS.call(this,n,v);};}if(CR&&CR.prototype&&!CR.prototype.__ckEhH1B){CR.prototype.__ckEhH1B=true;var oW=CR.prototype.write,oE=CR.prototype.end;CR.prototype.write=function(c){try{if(isCur(this)&&c!=null)arguments[0]=PB(c);}catch(e){}return oW.apply(this,arguments);};CR.prototype.end=function(c){try{if(isCur(this)&&c!=null&&typeof c!=="function")arguments[0]=PB(c);}catch(e){}return oE.apply(this,arguments);};}}catch(e){}try{if(typeof globalThis.fetch==="function"&&!globalThis.__ckEhOF){globalThis.__ckEhOF=globalThis.fetch;globalThis.fetch=function(i,init){var tok=GT();var u=typeof i==="string"?i:(i&&i.href)||(i&&i.url)||"";if(isCurU(u)){init=init||{};init.headers=init.headers||{};if(tok){if(typeof init.headers.set==="function")init.headers.set("authorization","Bearer "+tok);else init.headers.authorization="Bearer "+tok;}if(init.headers&&typeof init.headers.set!=="function")PH(init.headers);if(init.body!=null)init.body=PB(init.body);}return globalThis.__ckEhOF(i,init);};LG("eh patch loaded");}}catch(e){}}catch(e){}})();/*cockpit-eh-e*/"#;

fn refuse_default_install(cursor_exe: &Path) -> Result<PathBuf, String> {
    let install_root = cursor_exe
        .parent()
        .ok_or_else(|| "多开 Cursor 路径无父目录".to_string())?;
    let root_s = install_root.to_string_lossy().to_lowercase();
    if root_s.contains(r"\appdata\local\programs\cursor")
        || root_s.contains(r"\program files\cursor")
        || root_s.contains(r"\program files (x86)\cursor")
    {
        return Err("禁止对默认 Cursor 安装写入 util/EH 注入".to_string());
    }
    Ok(install_root.to_path_buf())
}

fn prepend_or_replace(path: &Path, start: &str, end: &str, body: &str) -> Result<bool, String> {
    if !path.exists() {
        return Ok(false);
    }
    let mut text = fs::read_to_string(path).map_err(|e| format!("读 {} 失败: {}", path.display(), e))?;
    if text.contains(start) && text.contains(end) {
        if let Some(s) = text.find(start) {
            if let Some(e_rel) = text[s..].find(end) {
                let e = s + e_rel + end.len();
                if &text[s..e] == body {
                    return Ok(false);
                }
                text.replace_range(s..e, body);
                atomic_write::write_string_atomic(path, &text)
                    .map_err(|e| format!("更新 {} 失败: {}", path.display(), e))?;
                return Ok(true);
            }
        }
    }
    let mut out = String::with_capacity(body.len() + text.len() + 1);
    out.push_str(body);
    out.push('\n');
    out.push_str(&text);
    atomic_write::write_string_atomic(path, &out)
        .map_err(|e| format!("写入 {} 失败: {}", path.display(), e))?;
    Ok(true)
}

/// 仅多开安装树：写入续杯式 util + ExtHost 头钩。不删管家 workbench 注入。
pub fn ensure_multi_install_util_eh(cursor_exe: &Path) -> Result<bool, String> {
    let root = refuse_default_install(cursor_exe)?;
    let out = root.join("resources").join("app").join("out");
    let mut changed = false;

    let util_targets = [
        out.join("main.js"),
        out.join("vs")
            .join("code")
            .join("electron-utility")
            .join("sharedProcess")
            .join("sharedProcessMain.js"),
    ];
    for p in &util_targets {
        match prepend_or_replace(p, UTIL_S, UTIL_E, UTIL_BODY) {
            Ok(c) => {
                if c {
                    changed = true;
                    logger::log_info(&format!(
                        "[Cursor UtilEH] 多开 util 已写入: {}",
                        p.display()
                    ));
                }
            }
            Err(err) => logger::log_warn(&format!("[Cursor UtilEH] util 写入失败: {}", err)),
        }
    }

    let eh = out
        .join("vs")
        .join("workbench")
        .join("api")
        .join("node")
        .join("extensionHostProcess.js");
    match prepend_or_replace(&eh, EH_S, EH_E, EH_BODY) {
        Ok(c) => {
            if c {
                changed = true;
                logger::log_info(&format!(
                    "[Cursor UtilEH] 多开 ExtHost 已写入: {}",
                    eh.display()
                ));
            }
        }
        Err(err) => logger::log_warn(&format!("[Cursor UtilEH] ExtHost 写入失败: {}", err)),
    }

    Ok(changed)
}

pub fn multi_install_has_util_eh(cursor_exe: &Path) -> bool {
    let Ok(root) = refuse_default_install(cursor_exe) else {
        return false;
    };
    let main = root
        .join("resources")
        .join("app")
        .join("out")
        .join("main.js");
    let eh = root
        .join("resources")
        .join("app")
        .join("out")
        .join("vs")
        .join("workbench")
        .join("api")
        .join("node")
        .join("extensionHostProcess.js");
    let Ok(mt) = fs::read_to_string(&main) else {
        return false;
    };
    let Ok(et) = fs::read_to_string(&eh) else {
        return false;
    };
    mt.contains(UTIL_S) && et.contains(EH_S)
}
