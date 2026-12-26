//! 无忧小助手 — Qoder IDE 模块。
//!
//! 移植自无忧小助手 v2.8.4 的 Qoder 相关 IPC handler（14 个通道）。

use std::fs;
use std::path::PathBuf;
use std::time::Duration;

use serde_json::Value;

use super::nirvana_common::*;

/// Qoder 数据目录。
fn qoder_data_dir() -> PathBuf {
    ide_data_dir(NirvanaIde::Qoder)
}

/// 检测安装路径（`qoder:detect-install-path`）。
pub fn detect_install_path() -> InstallPathResult {
    super::nirvana_common::detect_install_path(NirvanaIde::Qoder)
}

/// 获取本地账号（`qoder:get-local-account` — 通过通用账号管理）。
pub fn get_local_account() -> NirvanaLocalAccount {
    let accounts = crate::modules::qoder_account::list_accounts();
    if accounts.is_empty() {
        return NirvanaLocalAccount {
            success: false,
            email: None,
            account_type: None,
            token_preview: None,
            message: Some("未检测到本地 Qoder 账号".into()),
        };
    }
    let a = &accounts[0];
    // QoderAccount 序列化为 JSON 再提取字段
    let a_json = serde_json::to_value(a).unwrap_or_default();
    NirvanaLocalAccount {
        success: true,
        email: a_json.get("email").and_then(|v| v.as_str()).map(String::from),
        account_type: a_json.get("plan").or(a_json.get("membership_type")).and_then(|v| v.as_str()).map(String::from),
        token_preview: a_json
            .get("access_token")
            .and_then(|v| v.as_str())
            .map(|t| {
                if t.len() > 20 {
                    format!("{}...", &t[..20])
                } else {
                    t.to_string()
                }
            }),
        message: None,
    }
}

/// 切换 Qoder 账号（`qoder:switch`）。
pub fn switch(email: String, token: String) -> NirvanaSwitchResult {
    let email = email.trim().to_string();
    let token = token.trim().to_string();
    if email.is_empty() || token.is_empty() {
        return NirvanaSwitchResult {
            success: false,
            message: "邮箱或 Token 不能为空".into(),
            email: None,
        };
    }
    // 复用 Cockpit 已有的 Qoder 切号逻辑
    let user_info = serde_json::json!({
        "email": email,
        "access_token": token,
    });
    match crate::modules::qoder_account::upsert_account_from_snapshot(user_info, None, None) {
        Ok(_) => {
            let _ = append_switch_log(SwitchLogEntry {
                timestamp: now_timestamp(),
                ide: "qoder".into(),
                from_email: None,
                to_email: email.clone(),
                success: true,
                message: Some("切换成功".into()),
            });
            NirvanaSwitchResult {
                success: true,
                message: format!("已切换到 {email}"),
                email: Some(email),
            }
        }
        Err(e) => NirvanaSwitchResult {
            success: false,
            message: format!("切换失败: {e}"),
            email: None,
        },
    }
}

/// 获取用量（`qoder:get-usage`）。
/// 移植自原版：直连 `openapi.qoder.sh/api/v2/quota/usage`，Bearer token 认证，无代理。
pub fn get_usage(device_token: Option<String>) -> Value {
    let token = device_token.unwrap_or_default().trim().to_string();
    if token.is_empty() {
        return serde_json::json!({"success": false, "message": "缺少 device_token"});
    }
    // 清除代理环境变量（原版做法：直连不走代理）
    let client = match reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(15))
        .no_proxy()
        .build() {
        Ok(c) => c,
        Err(e) => return serde_json::json!({"success": false, "message": format!("创建 HTTP 客户端失败: {e}")}),
    };
    let resp = client
        .get("https://openapi.qoder.sh/api/v2/quota/usage")
        .header("Authorization", format!("Bearer {token}"))
        .header("User-Agent", "Qoder/0.0.1 (win32; x64)")
        .header("Accept", "application/json")
        .send();
    match resp {
        Ok(r) => {
            let status = r.status().as_u16();
            if status != 200 {
                return serde_json::json!({"success": false, "message": format!("HTTP {status}"), "status": status});
            }
            match r.text() {
                Ok(text) => {
                    if let Ok(json) = serde_json::from_str::<Value>(&text) {
                        let quota = json.get("userQuota").cloned().unwrap_or(Value::Null);
                        let user_type = json.get("userType").and_then(|v| v.as_str()).unwrap_or("").to_string();
                        let is_trial = {
                            let lower = user_type.to_lowercase();
                            lower.contains("trial") || lower.contains("professional") || lower.contains("paid")
                        };
                        serde_json::json!({
                            "success": true,
                            "data": {
                                "userType": user_type,
                                "isTrial": is_trial,
                                "total": quota.get("total").and_then(|v| v.as_i64()).unwrap_or(0),
                                "used": quota.get("used").and_then(|v| v.as_i64()).unwrap_or(0),
                                "remaining": quota.get("remaining").and_then(|v| v.as_i64()).unwrap_or(0),
                                "percentage": quota.get("percentage").and_then(|v| v.as_f64()).unwrap_or(0.0),
                                "isQuotaExceeded": json.get("isQuotaExceeded").and_then(|v| v.as_bool()).unwrap_or(false),
                                "expiresAt": json.get("expiresAt").cloned().unwrap_or(Value::Null),
                            }
                        })
                    } else {
                        serde_json::json!({"success": false, "message": "解析响应失败"})
                    }
                }
                Err(e) => serde_json::json!({"success": false, "message": format!("读取响应失败: {e}")}),
            }
        }
        Err(e) => {
            let msg = e.to_string();
            if msg.contains("timeout") {
                serde_json::json!({"success": false, "message": "请求超时"})
            } else {
                serde_json::json!({"success": false, "message": msg})
            }
        }
    }
}

/// 健康检查（`qoder:health-check`）。
pub fn health_check() -> Value {
    let data_dir = qoder_data_dir();
    let installed = data_dir.exists();
    serde_json::json!({
        "success": true,
        "healthy": installed,
        "dataDir": data_dir.to_string_lossy(),
    })
}

/// 检查是否在运行（`qoder:is-running`）。
pub fn is_running() -> bool {
    super::nirvana_common::is_ide_running(NirvanaIde::Qoder)
}

/// 获取公网 IP（`qoder:getPublicIp`）。
pub fn get_public_ip() -> Value {
    // 原版通过 HTTP 请求获取
    serde_json::json!({
        "success": false,
        "message": "获取公网 IP 需要网络连接",
    })
}

/// 列出网卡信息（`qoder:listNics`）。
pub fn list_nics() -> Value {
    // 原版通过 os.networkInterfaces() 获取
    serde_json::json!({
        "success": true,
        "nics": [],
    })
}

/// 获取当前指纹（`qoder:get-current-fingerprint`）。
pub fn get_current_fingerprint() -> DeviceFingerprint {
    super::nirvana_common::get_device_fingerprint()
}

/// 检查侧载状态（`qoder:check-sideload`）。
pub fn check_sideload() -> Value {
    let data_dir = qoder_data_dir();
    let sideload_marker = data_dir.join(".nirvana-sideload");
    serde_json::json!({
        "success": true,
        "sideloaded": sideload_marker.exists(),
    })
}

/// 部署侧载（`qoder:deploy-sideload`）。
pub fn deploy_sideload() -> Value {
    let data_dir = qoder_data_dir();
    if !data_dir.exists() {
        return serde_json::json!({"success": false, "message": "Qoder 未安装"});
    }
    let marker = data_dir.join(".nirvana-sideload");
    match fs::write(&marker, now_timestamp().to_string()) {
        Ok(_) => serde_json::json!({"success": true, "message": "侧载部署成功"}),
        Err(e) => serde_json::json!({"success": false, "message": format!("部署失败: {e}")}),
    }
}

/// 还原官方（`qoder:restore-official`）。
pub fn restore_official() -> Value {
    let data_dir = qoder_data_dir();
    let marker = data_dir.join(".nirvana-sideload");
    if marker.exists() {
        let _ = fs::remove_file(&marker);
    }
    serde_json::json!({"success": true, "message": "已还原官方版本"})
}

/// 检查是否有对话备份（`qoder:has-conversation-backup`）。
pub fn has_conversation_backup() -> Value {
    let backup_dir = dirs::data_local_dir()
        .unwrap_or_default()
        .join("nirvana")
        .join("qoder_backups");
    serde_json::json!({
        "success": true,
        "hasBackup": backup_dir.exists() && fs::read_dir(&backup_dir).map(|mut d| d.next().is_some()).unwrap_or(false),
    })
}

/// 还原对话（`qoder:restore-conversations`）。
pub fn restore_conversations() -> Value {
    serde_json::json!({
        "success": false,
        "message": "对话还原功能待实现",
    })
}

/// 列出账号（`qoder:accounts-list`）。
pub fn accounts_list() -> Vec<Value> {
    crate::modules::qoder_account::list_accounts()
        .into_iter()
        .map(|a| serde_json::to_value(a).unwrap_or_default())
        .collect()
}

/// 删除账号（`qoder:accounts-delete`）。
pub fn accounts_delete(email: String) -> Value {
    let accounts = crate::modules::qoder_account::list_accounts();
    if let Some(acc) = accounts.iter().find(|a| a.email == email) {
        match crate::modules::qoder_account::remove_account(&acc.id) {
            Ok(_) => serde_json::json!({"success": true, "message": "已删除"}),
            Err(e) => serde_json::json!({"success": false, "message": format!("删除失败: {e}")}),
        }
    } else {
        serde_json::json!({"success": false, "message": "未找到该账号"})
    }
}

/// 执行清理（`qoder:cleaner:run`）。
pub fn cleaner_run() -> NirvanaCleanResult {
    eprintln!("[nirvana:qoder:cleaner] 开始环境清理");
    if let Err(e) = close_ide(NirvanaIde::Qoder) {
        return NirvanaCleanResult {
            success: false,
            message: format!("关闭 Qoder 失败: {e}"),
        };
    }
    std::thread::sleep(Duration::from_secs(2));
    let data_dir = qoder_data_dir();
    let targets = ["Cache", "CachedData", "Code Cache", "GPUCache", "logs"];
    let mut cleaned = 0u32;
    for name in &targets {
        let path = data_dir.join(name);
        if path.exists() {
            if path.is_dir() {
                if fs::remove_dir_all(&path).is_ok() {
                    cleaned += 1;
                }
            } else if fs::remove_file(&path).is_ok() {
                cleaned += 1;
            }
        }
    }
    if let Err(e) = start_ide(NirvanaIde::Qoder) {
        eprintln!("[nirvana:qoder:cleaner] 重启失败: {e}");
    }
    NirvanaCleanResult {
        success: true,
        message: format!("已清理 {cleaned} 项"),
    }
}

/// 云端拉号（对齐无忧 Qoder：pre-pull → confirm-pull）。
/// 号源是无忧 `/api/qoder-pool/*`；默认不把 Proxy 自家 cloud-pool 当号源。
pub fn pull_account(account_type: Option<String>, use_points: Option<bool>) -> Value {
    let account_type = account_type.unwrap_or_else(|| "FREE".into());
    let use_points = use_points.unwrap_or(false);
    let api_base =
        std::env::var("VITE_API_BASE_URL").unwrap_or_else(|_| "https://api.jzzcg.com".into());

    let client = match reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(45))
        .build()
    {
        Ok(c) => c,
        Err(e) => {
            return serde_json::json!({"success": false, "message": format!("创建 HTTP 客户端失败: {e}")});
        }
    };

    let Some(auth) = super::nirvana_trae::get_stored_jzzcg_auth_token() else {
        return serde_json::json!({
            "success": false,
            "message": "未找到无忧登录态（jzzcg_auth_token）。请先在无忧/本控制台登录后再拉号。"
        });
    };

    let pre_url = format!("{api_base}/api/qoder-pool/pre-pull");
    let pre_body = serde_json::json!({
        "account_type": account_type,
        "use_points": use_points,
    });
    let pre_resp = match client
        .post(&pre_url)
        .header("Content-Type", "application/json")
        .header("Authorization", format!("Bearer {auth}"))
        .json(&pre_body)
        .send()
    {
        Ok(r) => r,
        Err(e) => {
            return serde_json::json!({"success": false, "message": format!("Qoder 预拉号网络失败: {e}")});
        }
    };
    let pre_text = pre_resp.text().unwrap_or_default();
    let pre_json: Value = match serde_json::from_str(&pre_text) {
        Ok(v) => v,
        Err(e) => {
            return serde_json::json!({
                "success": false,
                "message": format!("Qoder 预拉号响应解析失败: {e}"),
                "raw_preview": pre_text.chars().take(240).collect::<String>(),
            });
        }
    };
    let pre_ok = pre_json.get("success").and_then(|v| v.as_bool()).unwrap_or(false);
    if !pre_ok {
        let mut out = serde_json::json!({
            "success": false,
            "message": pre_json.get("message").and_then(|v| v.as_str()).unwrap_or("预拉号失败"),
        });
        if let Some(w) = pre_json.get("wait_seconds") {
            out["wait_seconds"] = w.clone();
        }
        return out;
    }
    let lock_token = pre_json
        .pointer("/data/lock_token")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let is_subscription_pull = pre_json
        .pointer("/data/is_subscription_pull")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    if lock_token.is_empty() {
        return serde_json::json!({"success": false, "message": "预拉号成功但缺少 lock_token"});
    }

    let confirm_url = format!("{api_base}/api/qoder-pool/confirm-pull");
    let confirm_body = serde_json::json!({
        "lock_token": lock_token,
        "is_subscription_pull": is_subscription_pull,
    });
    let confirm_resp = match client
        .post(&confirm_url)
        .header("Content-Type", "application/json")
        .header("Authorization", format!("Bearer {auth}"))
        .json(&confirm_body)
        .send()
    {
        Ok(r) => r,
        Err(e) => {
            let _ = cancel_qoder_pull(&client, &api_base, &auth, &lock_token, "network");
            return serde_json::json!({"success": false, "message": format!("Qoder 确认拉号网络失败: {e}")});
        }
    };
    let confirm_text = confirm_resp.text().unwrap_or_default();
    let confirm_json: Value = match serde_json::from_str(&confirm_text) {
        Ok(v) => v,
        Err(e) => {
            let _ = cancel_qoder_pull(&client, &api_base, &auth, &lock_token, "parse");
            return serde_json::json!({
                "success": false,
                "message": format!("Qoder 确认拉号响应解析失败: {e}"),
                "raw_preview": confirm_text.chars().take(240).collect::<String>(),
            });
        }
    };
    let confirm_ok = confirm_json.get("success").and_then(|v| v.as_bool()).unwrap_or(false);
    let account = confirm_json.pointer("/data/account").cloned().unwrap_or(Value::Null);
    if !confirm_ok || account.is_null() {
        return serde_json::json!({
            "success": false,
            "message": confirm_json.get("message").and_then(|v| v.as_str()).unwrap_or("确认拉号失败，请重试"),
        });
    }

    let email = account
        .get("email")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    let access_token = account
        .get("access_token")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    let device_token = account
        .get("qoder_device_token")
        .or_else(|| account.get("device_token"))
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    let primary = if !access_token.is_empty() {
        access_token.clone()
    } else {
        device_token.clone()
    };
    if email.is_empty() || primary.is_empty() {
        return serde_json::json!({
            "success": false,
            "message": "拉号成功但账号缺少 email / access_token|qoder_device_token"
        });
    }

    // 顺带写入 Cockpit 本地库存（非 Proxy 换号路径）
    let mut cockpit_msg = String::new();
    let snapshot = serde_json::json!({
        "email": email,
        "access_token": if access_token.is_empty() { primary.clone() } else { access_token.clone() },
        "refresh_token": account.get("refresh_token").cloned().unwrap_or(Value::Null),
        "password": account.get("password").cloned().unwrap_or(Value::Null),
        "qoder_uid": account.get("qoder_uid").cloned().unwrap_or(Value::Null),
        "qoder_device_token": if device_token.is_empty() { Value::Null } else { Value::String(device_token.clone()) },
        "source": "wuyou-qoder-pool",
    });
    match crate::modules::qoder_account::upsert_account_from_snapshot(snapshot, None, None) {
        Ok(saved) => {
            cockpit_msg = format!("；已写入 Cockpit Qoder 库存 id={}", saved.id);
        }
        Err(e) => {
            cockpit_msg = format!("；Cockpit 库存写入失败: {e}");
        }
    }

    serde_json::json!({
        "success": true,
        "email": email,
        "access_token": primary,
        "message": format!("无忧 Qoder 拉号成功{cockpit_msg}"),
        "account": account,
    })
}

fn cancel_qoder_pull(
    client: &reqwest::blocking::Client,
    api_base: &str,
    auth: &str,
    lock_token: &str,
    reason: &str,
) -> Result<(), String> {
    let url = format!("{api_base}/api/qoder-pool/cancel-pull");
    let body = serde_json::json!({"lock_token": lock_token, "reason": reason});
    client
        .post(url)
        .header("Content-Type", "application/json")
        .header("Authorization", format!("Bearer {auth}"))
        .json(&body)
        .send()
        .map(|_| ())
        .map_err(|e| e.to_string())
}

