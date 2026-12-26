use anyhow::{Context, Result};
use std::fs;
use std::path::Path;

/// 对 Kiro (Amazon Q / CodeWhisperer) 进行 main.js 补丁注入
pub fn patch_kiro_main_js(main_js_path: &Path) -> Result<bool> {
    if !main_js_path.exists() {
        return Err(anyhow::anyhow!("Kiro main.js not found at {:?}", main_js_path));
    }

    let content = fs::read_to_string(main_js_path)
        .context(format!("Failed to read {:?}", main_js_path))?;

    if content.contains("/* NIRVANA_KIRO_PATCH_V1_BEGIN */") {
        return Ok(false);
    }

    let bak_path = main_js_path.with_extension("js.kiro_bak");
    if !bak_path.exists() {
        fs::write(&bak_path, &content)?;
    }

    let patch = r#"
/* NIRVANA_KIRO_PATCH_V1_BEGIN */
try {
  process.env.NIRVANA_KIRO_PROXY = "1";
} catch(e) {}
/* NIRVANA_KIRO_PATCH_V1_END */
"#;
    let mut new_content = content;
    new_content.push_str(patch);
    fs::write(main_js_path, new_content)?;
    Ok(true)
}

/// 恢复 Kiro main.js
pub fn restore_kiro_main_js(main_js_path: &Path) -> Result<bool> {
    let bak_path = main_js_path.with_extension("js.kiro_bak");
    if bak_path.exists() {
        fs::copy(&bak_path, main_js_path)?;
        let _ = fs::remove_file(&bak_path);
        Ok(true)
    } else {
        Ok(false)
    }
}
