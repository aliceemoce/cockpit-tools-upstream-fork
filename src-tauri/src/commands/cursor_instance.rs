use std::collections::HashSet;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;

use crate::models::{DefaultInstanceSettings, InstanceProfileView};
use crate::modules;
use tauri::{AppHandle, Emitter};
use tokio::sync::{Mutex, OnceCell};

// 运行中自动换号轮询间隔（秒）。
// 实测每次 tick 都要冷启动 Python 跑管家判定（约 1.5~2.3s），故间隔须 > 单次 Python 冷启动耗时才有余量、不堆叠。
// 每轮会冷启动 Python 管家做额度判定（约 1.5~2.3s），不能用 5 秒高频触发，
// 否则多实例与全量刷新会争用账号索引锁。20 秒保留可接受的感知延迟，并给单轮检查留出余量。
const AUTO_SWITCH_TICK_SECS: u64 = 20;

pub const DEFAULT_INSTANCE_ID: &str = "__default__";

static CURSOR_SWITCH_LAUNCH_LOCK: OnceCell<Mutex<()>> = OnceCell::const_new();
// 自动巡检不能在上一轮仍执行时再次启动，避免 Python 判定和账号索引读写叠加。
static AUTO_SWITCH_TICK_IN_PROGRESS: AtomicBool = AtomicBool::new(false);

async fn cursor_switch_launch_lock() -> &'static Mutex<()> {
    CURSOR_SWITCH_LAUNCH_LOCK
        .get_or_init(|| async { Mutex::new(()) })
        .await
}

fn is_profile_initialized(user_data_dir: &str) -> bool {
    let path = Path::new(user_data_dir);
    if !path.exists() {
        return false;
    }
    match std::fs::read_dir(path) {
        Ok(mut iter) => iter.next().is_some(),
        Err(_) => false,
    }
}

fn collect_reserved_account_ids(instance_id: &str) -> HashSet<String> {
    let mut reserved = HashSet::new();
    let Ok(store) = modules::cursor_instance::load_instance_store() else {
        return reserved;
    };
    for instance in &store.instances {
        if instance.id == instance_id {
            continue;
        }
        if let Some(bind_id) = instance
            .bind_account_id
            .as_ref()
            .map(|value| value.trim())
            .filter(|value| !value.is_empty())
        {
            reserved.insert(bind_id.to_string());
        }
    }
    if instance_id != DEFAULT_INSTANCE_ID {
        if let Some(bind_id) = store
            .default_settings
            .bind_account_id
            .as_ref()
            .map(|value| value.trim())
            .filter(|value| !value.is_empty())
        {
            reserved.insert(bind_id.to_string());
        }
    }
    reserved
}

async fn resolve_auto_switch_account_with_probe_retry(
    instance_id: &str,
    bind_account_id: Option<&str>,
    trace: &modules::cursor_switch_audit::CursorSwitchAuditCtx,
) -> Result<String, String> {
    let mut exclude = collect_reserved_account_ids(instance_id);
    if let Some(bind_id) = bind_account_id
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        exclude.insert(bind_id.to_string());
    }

    loop {
        let pick = match modules::cursor_account::pick_cursor_rotation_account(&exclude) {
            Ok(value) => value,
            Err(err) => {
                modules::cursor_switch_audit::write_pick_no_candidates(trace, &err);
                return Err(err);
            }
        };
        let stale = modules::cursor_account::load_account(&pick.account_id)
            .ok_or_else(|| format!("Cursor 账号不存在: {}", pick.account_id))?;
        modules::cursor_switch_audit::write_pick(trace, &stale, pick.pool, pick.candidates);

        let account = stale;

        let mut probe_ok = false;
        let mut last_probe_err: Option<String> = None;
        for attempt in 0..3 {
            if attempt > 0 {
                tokio::time::sleep(std::time::Duration::from_millis(800)).await;
            }
            match modules::cursor_account::probe_cursor_account_live_auth(&pick.account_id).await {
                Ok(()) => {
                    probe_ok = true;
                    break;
                }
                Err(err) => {
                    last_probe_err = Some(err);
                }
            }
        }

        if probe_ok {
            // [2026-09-23 主人纠正] 这里**不要**对每个候选号「真发一句话验活」：
            // 验活是**检验手段**——用来验证「我筛出来的号到底对不对」，
            // 是一次抽查；不是换号时逐个去试的挑选机制（那会消耗每个号的额度）。
            // 换号只用身份验活（快、不消耗额度）；真验活留给自检/抽查。
            modules::cursor_switch_audit::write_probe_pre(trace, &account, "ok", None);
            let from_bind = bind_account_id.unwrap_or("(none)");
            modules::logger::log_info(&format!(
                "[Cursor Switch] 自动轮换账号: instance_id={}, from_bind={}, to={}, pool={}, remaining={}%",
                instance_id, from_bind, account.email, pick.pool, pick.remaining_pct
            ));
            return Ok(pick.account_id);
        }

        let err = last_probe_err.unwrap_or_else(|| "probe failed".to_string());
        let outcome = if err.contains("会话")
            || err.contains("未认证")
            || err.contains("失效")
            || err.contains("过期")
        {
            "auth_fail"
        } else if modules::cursor_account::is_cursor_transient_quota_error(&err) {
            "transient"
        } else {
            "err"
        };
        modules::cursor_switch_audit::write_probe_pre(trace, &account, outcome, Some(&err));
        exclude.insert(pick.account_id);
    }
}

fn persist_auto_bind_account(instance_id: &str, account_id: &str) -> Result<(), String> {
    if instance_id == DEFAULT_INSTANCE_ID {
        modules::cursor_instance::update_default_settings(
            Some(Some(account_id.to_string())),
            None,
            None,
        )?;
        return Ok(());
    }
    modules::cursor_instance::update_instance(modules::cursor_instance::UpdateInstanceParams {
        instance_id: instance_id.to_string(),
        name: None,
        working_dir: None,
        extra_args: None,
        bind_account_id: Some(Some(account_id.to_string())),
    })?;
    Ok(())
}

fn prepare_instance_for_account(
    user_data_dir: &str,
    account_id: &str,
    manual_user_pick: bool,
) -> Result<(), String> {
    modules::cursor_account::switch_cursor_account_to_profile(
        account_id,
        Path::new(user_data_dir),
        manual_user_pick,
    )
}

struct InstanceLaunchContext {
    user_data_dir: String,
    bind_account_id: Option<String>,
    is_default: bool,
}

fn resolve_instance_launch_context(instance_id: &str) -> Result<InstanceLaunchContext, String> {
    if instance_id == DEFAULT_INSTANCE_ID {
        let default_dir = modules::cursor_instance::get_default_cursor_user_data_dir()?;
        let default_settings = modules::cursor_instance::load_default_settings()?;
        return Ok(InstanceLaunchContext {
            user_data_dir: default_dir.to_string_lossy().to_string(),
            bind_account_id: default_settings.bind_account_id,
            is_default: true,
        });
    }

    let store = modules::cursor_instance::load_instance_store()?;
    let instance = store
        .instances
        .into_iter()
        .find(|item| item.id == instance_id)
        .ok_or("实例不存在")?;
    Ok(InstanceLaunchContext {
        user_data_dir: instance.user_data_dir,
        bind_account_id: instance.bind_account_id,
        is_default: false,
    })
}

/// 账号总览 Play 与多开实例启动的唯一切号入口。
pub async fn start_cursor_instance_with_account_switch(
    instance_id: String,
    forced_account_id: Option<String>,
) -> Result<InstanceProfileView, String> {
    start_cursor_instance_with_account_switch_options(instance_id, forced_account_id, true).await
}

pub async fn start_cursor_instance_with_account_switch_options(
    instance_id: String,
    forced_account_id: Option<String>,
    launch_if_offline: bool,
) -> Result<InstanceProfileView, String> {
    let _guard = cursor_switch_launch_lock().await.lock().await;
    modules::cursor_instance::ensure_cursor_launch_path_configured()?;
    let ctx = resolve_instance_launch_context(&instance_id)?;
    let trace = modules::cursor_switch_audit::CursorSwitchAuditCtx::new(&instance_id);
    modules::cursor_switch_audit::write_switch_start(&trace, forced_account_id.as_deref());

    let update_default_bind = ctx.is_default && forced_account_id.is_some();
    let auto_rotation = forced_account_id.is_none();
    let manual_user_pick = forced_account_id.is_some();
    let account_id = match forced_account_id {
        Some(id) => {
            let stale = modules::cursor_account::load_account(&id)
                .ok_or_else(|| format!("Cursor 账号不存在: {}", id))?;
            match modules::cursor_account::refresh_for_forced_account_switch(&id).await {
                Ok(account) => {
                    modules::cursor_switch_audit::write_probe_pre(&trace, &account, "ok", None);
                }
                Err(err) => {
                    // 0012 §2.3：被服务端判定为「会话失效/未认证」的候选直接中止切号，
                    // 绝不落盘、不启动、不写 auth.json（避免把失效凭据推给 DSH）。
                    if modules::cursor_account::is_cursor_auth_quota_error(&err) {
                        modules::cursor_switch_audit::write_probe_pre(
                            &trace,
                            &stale,
                            "manual_abort_auth",
                            Some(&err),
                        );
                        modules::logger::log_warn(&format!(
                            "[Cursor Switch] 手动选号因会话失效中止切号: id={}, error={}",
                            id, err
                        ));
                        return Err(err);
                    }
                    modules::cursor_switch_audit::write_probe_pre(
                        &trace,
                        &stale,
                        "manual_continue",
                        Some(&err),
                    );
                    modules::logger::log_warn(&format!(
                        "[Cursor Switch] 手动选号预检未过仍继续: id={}, error={}",
                        id, err
                    ));
                }
            }
            id
        }
        None => {
            resolve_auto_switch_account_with_probe_retry(
                &instance_id,
                ctx.bind_account_id.as_deref(),
                &trace,
            )
            .await?
        }
    };

    let account = modules::cursor_account::load_account(&account_id)
        .ok_or_else(|| format!("Cursor 账号不存在: {}", account_id))?;

    let needs_auto_bind = ctx
        .bind_account_id
        .as_ref()
        .map(|value| value.trim().is_empty())
        .unwrap_or(true);
    let bind_changed = ctx
        .bind_account_id
        .as_deref()
        .map(|bind_id| bind_id != account_id.as_str())
        .unwrap_or(true);
    if needs_auto_bind || (auto_rotation && bind_changed) {
        if let Err(err) = persist_auto_bind_account(&instance_id, &account_id) {
            modules::logger::log_warn(&format!(
                "自动绑定 Cursor 实例账号失败: instance_id={}, account_id={}, error={}",
                instance_id, account_id, err
            ));
        }
    }

    let user_data_dir = ctx.user_data_dir.clone();
    let account_id_for_switch = account_id.clone();
    let inject_result = tokio::task::spawn_blocking(move || {
        prepare_instance_for_account(&user_data_dir, &account_id_for_switch, manual_user_pick)
    })
    .await
    .map_err(|err| format!("切号任务异常: {}", err))?;

    match inject_result {
        Ok(()) => modules::cursor_switch_audit::write_inject(&trace, &account, "ok", None),
        Err(err) => {
            modules::cursor_switch_audit::write_inject(&trace, &account, "err", Some(&err));
            return Err(err);
        }
    }

    let _ = modules::provider_current_state::set_current_account_id("cursor", Some(&account_id));

    if update_default_bind {
        if let Err(err) = modules::cursor_instance::update_default_settings(
            Some(Some(account_id.clone())),
            None,
            Some(false),
        ) {
            modules::logger::log_warn(&format!("更新 Cursor 默认实例绑定账号失败: {}", err));
        }
    }

    let is_running = if ctx.is_default {
        let default_settings = modules::cursor_instance::load_default_settings().ok();
        default_settings
            .and_then(|s| s.last_pid)
            .and_then(|pid| modules::cursor_instance::resolve_cursor_pid(Some(pid), Some(&ctx.user_data_dir)))
            .is_some()
    } else {
        let store = modules::cursor_instance::load_instance_store().ok();
        store
            .and_then(|st| st.instances.into_iter().find(|it| it.id == instance_id))
            .and_then(|it| it.last_pid)
            .and_then(|pid| modules::cursor_instance::resolve_cursor_pid(Some(pid), Some(&ctx.user_data_dir)))
            .is_some()
    };

    if launch_if_offline || is_running {
        let launch_result = cursor_start_instance_prepared(instance_id, true).await;
        match &launch_result {
            Ok(_) => {
                modules::cursor_switch_audit::write_launch(&trace, &account, "ok", None);
                spawn_switch_post_audit(trace, account_id);
            }
            Err(err) => modules::cursor_switch_audit::write_launch(&trace, &account, "err", Some(err)),
        }
        launch_result
    } else {
        modules::cursor_switch_audit::write_launch(&trace, &account, "ok:offline_injected", None);
        modules::logger::log_info(&format!(
            "[Cursor Switch] 实例离线，完成静默注入与绑定: instance={}, account={}, email={}",
            instance_id, account.id, account.email
        ));
        let user_data_dir = ctx.user_data_dir.clone();
        let initialized = is_profile_initialized(&user_data_dir);
        if ctx.is_default {
            let default_settings = modules::cursor_instance::load_default_settings()?;
            Ok(InstanceProfileView {
                id: DEFAULT_INSTANCE_ID.to_string(),
                name: String::new(),
                user_data_dir,
                working_dir: None,
                extra_args: default_settings.extra_args,
                bind_account_id: default_settings.bind_account_id,
                created_at: 0,
                last_launched_at: None,
                last_pid: None,
                running: false,
                initialized,
                is_default: true,
                follow_local_account: false,
                app_path: None,
            })
        } else {
            let store = modules::cursor_instance::load_instance_store()?;
            let instance = store
                .instances
                .into_iter()
                .find(|item| item.id == instance_id)
                .ok_or("实例不存在")?;
            Ok(InstanceProfileView::from_profile(instance, false, initialized))
        }
    }
}

fn spawn_switch_post_audit(
    trace: modules::cursor_switch_audit::CursorSwitchAuditCtx,
    account_id: String,
) {
    std::thread::Builder::new()
        .name("cursor-switch-post-audit".into())
        .spawn(move || {
            let Ok(rt) = tokio::runtime::Runtime::new() else {
                return;
            };
            rt.block_on(async move {
                let Some(account) = modules::cursor_account::load_account(&account_id) else {
                    return;
                };

                // 粘号复查：get-token HTTP 可达时以热通道为准；不可达时以磁盘 cachedEmail 为准并 note。
                if trace.instance_id == DEFAULT_INSTANCE_ID {
                    // 等同步 reassert + 至少一轮续盖后再判，避免刚写完就被管家盖回却报 ok。
                    tokio::time::sleep(std::time::Duration::from_secs(4)).await;
                    let expected = account.email.trim().to_lowercase();
                    let mut hot = modules::cursor_account::probe_wuxian_get_token_http();
                    for _ in 0..5 {
                        if let Ok(Some(ref e)) = hot {
                            if e.trim().to_lowercase() == expected {
                                break;
                            }
                        }
                        // 不可达则无需再等热通道对齐
                        if hot.is_err() {
                            break;
                        }
                        tokio::time::sleep(std::time::Duration::from_secs(1)).await;
                        hot = modules::cursor_account::probe_wuxian_get_token_http();
                    }
                    let disk = modules::cursor_account::read_default_cached_email();
                    match hot {
                        Ok(Some(hot_email)) => {
                            let got_hot = hot_email.trim().to_lowercase();
                            let disk_email = disk.ok().flatten();
                            let disk_ok = disk_email
                                .as_ref()
                                .map(|e| e.trim().to_lowercase() == expected)
                                .unwrap_or(false);
                            if got_hot == expected {
                                let note = if disk_ok {
                                    None
                                } else {
                                    Some(format!(
                                        "热替换已粘住; 磁盘cachedEmail暂不一致={}",
                                        disk_email.unwrap_or_default()
                                    ))
                                };
                                modules::cursor_switch_audit::write_stick_check(
                                    &trace,
                                    &account,
                                    "ok",
                                    note.as_deref(),
                                );
                            } else {
                                let err = format!(
                                    "粘号失败(热替换未挤掉管家): 期望={} get-token={} 磁盘={}",
                                    account.email,
                                    hot_email,
                                    disk_email.unwrap_or_default()
                                );
                                modules::cursor_switch_audit::write_stick_check(
                                    &trace,
                                    &account,
                                    "stick_fail",
                                    Some(&err),
                                );
                                modules::cursor_switch_audit::write_ui_error_mark(
                                    &account.id,
                                    &account.email,
                                    &err,
                                );
                            }
                        }
                        Ok(None) => {
                            // HTTP 可达但邮箱空：仍要求 get-token==expected，不得用磁盘顶替放水。
                            let disk_email = disk.ok().flatten().unwrap_or_default();
                            let err = format!(
                                "粘号失败(get-token可达但邮箱空): 期望={} 磁盘={}",
                                account.email, disk_email
                            );
                            modules::cursor_switch_audit::write_stick_check(
                                &trace,
                                &account,
                                "stick_fail",
                                Some(&err),
                            );
                            modules::cursor_switch_audit::write_ui_error_mark(
                                &account.id,
                                &account.email,
                                &err,
                            );
                        }
                        Err(_unreachable) => {
                            // get-token 不可达：stick 以磁盘 cachedEmail 为准。
                            match disk {
                                Ok(Some(cached)) => {
                                    let got = cached.trim().to_lowercase();
                                    if got == expected {
                                        modules::cursor_switch_audit::write_stick_check(
                                            &trace,
                                            &account,
                                            "ok",
                                            Some("get-token不可达; 以磁盘cachedEmail为准"),
                                        );
                                    } else {
                                        let err = format!(
                                            "粘号失败: 期望={} 磁盘={}",
                                            account.email, cached
                                        );
                                        modules::cursor_switch_audit::write_stick_check(
                                            &trace,
                                            &account,
                                            "stick_fail",
                                            Some(&err),
                                        );
                                        modules::cursor_switch_audit::write_ui_error_mark(
                                            &account.id,
                                            &account.email,
                                            &err,
                                        );
                                    }
                                }
                                Ok(None) => {
                                    let err =
                                        "粘号失败: get-token不可达且cachedEmail为空".to_string();
                                    modules::cursor_switch_audit::write_stick_check(
                                        &trace,
                                        &account,
                                        "stick_fail",
                                        Some(&err),
                                    );
                                    modules::cursor_switch_audit::write_ui_error_mark(
                                        &account.id,
                                        &account.email,
                                        &err,
                                    );
                                }
                                Err(err) => {
                                    modules::cursor_switch_audit::write_stick_check(
                                        &trace,
                                        &account,
                                        "err",
                                        Some(&err),
                                    );
                                }
                            }
                        }
                    }
                }

                match modules::cursor_account::probe_cursor_account_live_auth(&account_id).await {
                    Ok(()) => modules::cursor_switch_audit::write_probe_post(
                        &trace, &account, "ok", None,
                    ),
                    Err(err) => {
                        let outcome = if err.contains("会话") || err.contains("未认证") || err.contains("失效") {
                            "auth_fail"
                        } else {
                            "err"
                        };
                        modules::cursor_switch_audit::write_probe_post(
                            &trace, &account, outcome, Some(&err),
                        );
                    }
                }
                match modules::cursor_account::refresh_account_fast_async(&account_id).await {
                    Ok(refreshed) => {
                        let updated = refreshed.account;
                        let outcome =
                            if modules::cursor_account::account_has_auth_failure_marker(&updated) {
                                "auth_fail"
                            } else {
                                "ok"
                            };
                        modules::cursor_switch_audit::write_refresh_post(
                            &trace.switch_trace_id,
                            &trace.instance_id,
                            &updated,
                            outcome,
                            None,
                        );
                    }
                    Err(err) => {
                        if let Some(acct) = modules::cursor_account::load_account(&account_id) {
                            modules::cursor_switch_audit::write_refresh_post(
                                &trace.switch_trace_id,
                                &trace.instance_id,
                                &acct,
                                "err",
                                Some(&err),
                            );
                        }
                    }
                }
            });
        })
        .ok();
}

#[tauri::command]
pub async fn cursor_get_instance_defaults() -> Result<modules::instance::InstanceDefaults, String> {
    modules::cursor_instance::get_instance_defaults()
}

#[tauri::command]
pub async fn cursor_list_instances() -> Result<Vec<InstanceProfileView>, String> {
    let store = modules::cursor_instance::load_instance_store()?;
    let default_dir = modules::cursor_instance::get_default_cursor_user_data_dir()?;
    let default_dir_str = default_dir.to_string_lossy().to_string();

    let default_settings = store.default_settings.clone();
    let process_entries = modules::cursor_instance::collect_cursor_process_entries();

    let mut result: Vec<InstanceProfileView> = store
        .instances
        .into_iter()
        .map(|instance| {
            let resolved_pid = modules::cursor_instance::resolve_cursor_pid_from_entries(
                instance.last_pid,
                Some(&instance.user_data_dir),
                &process_entries,
            );
            let running = resolved_pid.is_some();
            let initialized = is_profile_initialized(&instance.user_data_dir);
            let mut view = InstanceProfileView::from_profile(instance, running, initialized);
            view.last_pid = resolved_pid;
            view
        })
        .collect();

    let default_pid = modules::cursor_instance::resolve_cursor_pid_from_entries(
        default_settings.last_pid,
        None,
        &process_entries,
    );
    let default_running = default_pid.is_some();
    result.insert(
        0,
        InstanceProfileView {
            id: DEFAULT_INSTANCE_ID.to_string(),
            name: String::new(),
            user_data_dir: default_dir_str,
            working_dir: None,
            extra_args: default_settings.extra_args.clone(),
            bind_account_id: default_settings.bind_account_id.clone(),
            created_at: 0,
            last_launched_at: None,
            last_pid: default_pid,
            running: default_running,
            initialized: is_profile_initialized(&default_dir.to_string_lossy()),
            is_default: true,
            follow_local_account: false,
            app_path: None,
        },
    );

    Ok(result)
}

#[tauri::command]
pub async fn cursor_create_instance(
    name: String,
    user_data_dir: String,
    extra_args: Option<String>,
    bind_account_id: Option<String>,
    copy_source_instance_id: Option<String>,
    init_mode: Option<String>,
) -> Result<InstanceProfileView, String> {
    let instance = modules::cursor_instance::create_instance(
        modules::cursor_instance::CreateInstanceParams {
            working_dir: None,
            name,
            user_data_dir,
            extra_args: extra_args.unwrap_or_default(),
            bind_account_id,
            copy_source_instance_id,
            init_mode,
        },
    )?;

    let initialized = is_profile_initialized(&instance.user_data_dir);
    Ok(InstanceProfileView::from_profile(
        instance,
        false,
        initialized,
    ))
}

#[tauri::command]
pub async fn cursor_update_instance(
    instance_id: String,
    name: Option<String>,
    extra_args: Option<String>,
    bind_account_id: Option<Option<String>>,
    follow_local_account: Option<bool>,
) -> Result<InstanceProfileView, String> {
    if instance_id == DEFAULT_INSTANCE_ID {
        let default_dir = modules::cursor_instance::get_default_cursor_user_data_dir()?;
        let default_dir_str = default_dir.to_string_lossy().to_string();
        let updated = modules::cursor_instance::update_default_settings(
            bind_account_id,
            extra_args,
            follow_local_account,
        )?;

        let running = updated
            .last_pid
            .and_then(|pid| modules::cursor_instance::resolve_cursor_pid(Some(pid), None))
            .is_some();

        return Ok(InstanceProfileView {
            id: DEFAULT_INSTANCE_ID.to_string(),
            name: String::new(),
            user_data_dir: default_dir_str,
            working_dir: None,
            extra_args: updated.extra_args,
            bind_account_id: updated.bind_account_id,
            created_at: 0,
            last_launched_at: None,
            last_pid: updated.last_pid,
            running,
            initialized: is_profile_initialized(&default_dir.to_string_lossy()),
            is_default: true,
            follow_local_account: false,
            app_path: None,
        });
    }

    let wants_bind = bind_account_id
        .as_ref()
        .and_then(|next| next.as_ref())
        .is_some();
    if wants_bind {
        let store = modules::cursor_instance::load_instance_store()?;
        if let Some(target) = store.instances.iter().find(|item| item.id == instance_id) {
            if !is_profile_initialized(&target.user_data_dir) {
                return Err(
                    "INSTANCE_NOT_INITIALIZED:请先启动一次实例创建数据后，再进行账号绑定"
                        .to_string(),
                );
            }
        }
    }

    let instance = modules::cursor_instance::update_instance(
        modules::cursor_instance::UpdateInstanceParams {
            working_dir: None,
            instance_id,
            name,
            extra_args,
            bind_account_id,
        },
    )?;

    let running = instance
        .last_pid
        .and_then(|pid| {
            modules::cursor_instance::resolve_cursor_pid(Some(pid), Some(&instance.user_data_dir))
        })
        .is_some();
    let initialized = is_profile_initialized(&instance.user_data_dir);
    Ok(InstanceProfileView::from_profile(
        instance,
        running,
        initialized,
    ))
}

#[tauri::command]
pub async fn cursor_delete_instance(instance_id: String) -> Result<(), String> {
    if instance_id == DEFAULT_INSTANCE_ID {
        return Err("默认实例不可删除".to_string());
    }
    modules::cursor_instance::delete_instance(&instance_id)
}

#[tauri::command]
pub async fn cursor_start_instance(instance_id: String) -> Result<InstanceProfileView, String> {
    modules::logger::log_info(&format!("开始启动 Cursor 实例: {}", instance_id));
    start_cursor_instance_with_account_switch(instance_id, None).await
}

pub async fn cursor_start_instance_prepared(
    instance_id: String,
    skip_prelaunch_close: bool,
) -> Result<InstanceProfileView, String> {
    // 对齐无忧传统切号：换号步骤完成后等待 1.5s 再启动 Cursor。
    tokio::time::sleep(std::time::Duration::from_millis(1500)).await;

    if instance_id == DEFAULT_INSTANCE_ID {
        let default_dir = modules::cursor_instance::get_default_cursor_user_data_dir()?;
        let default_dir_str = default_dir.to_string_lossy().to_string();
        let default_settings = modules::cursor_instance::load_default_settings()?;

        if !skip_prelaunch_close {
            modules::logger::log_info(&format!(
                "[Cursor Instance Start] scoped default close begin profile={}, last_pid={:?}",
                default_dir_str, default_settings.last_pid
            ));
            modules::cursor_instance::close_cursor_profile_scoped(&default_dir_str, true, 20)?;
            let _ = modules::cursor_instance::update_default_pid(None)?;
            modules::logger::log_info("[Cursor Instance Start] scoped default close done");
        } else {
            modules::logger::log_info("[Cursor Switch] 切号后跳过二次 close，直接启动默认实例");
            // 无感：默认窗已在跑则不二次启动，避免抢焦点/开新窗。
            if let Some(existing_pid) = modules::cursor_instance::resolve_cursor_pid(
                default_settings.last_pid,
                Some(&default_dir_str),
            ) {
                modules::logger::log_info(&format!(
                    "[Cursor Switch] 默认实例已在运行，跳过启动: pid={}",
                    existing_pid
                ));
                return Ok(InstanceProfileView {
                    id: DEFAULT_INSTANCE_ID.to_string(),
                    name: String::new(),
                    user_data_dir: default_dir_str,
                    working_dir: None,
                    extra_args: default_settings.extra_args,
                    bind_account_id: default_settings.bind_account_id,
                    created_at: 0,
                    last_launched_at: None,
                    last_pid: Some(existing_pid),
                    running: true,
                    initialized: is_profile_initialized(&default_dir.to_string_lossy()),
                    is_default: true,
                    follow_local_account: false,
                    app_path: None,
                });
            }
        }

        let extra_args = modules::process::parse_extra_args(&default_settings.extra_args);
        let workspace = modules::cursor_instance::resolve_launch_workspace(
            default_settings.working_dir.as_deref(),
            Some(&default_dir_str),
        );
        let use_new_window =
            modules::cursor_instance::should_use_new_window_for_profile(&default_dir_str);
        let pid = modules::cursor_instance::start_cursor_with_args_with_new_window(
            &default_dir_str,
            &extra_args,
            use_new_window,
            workspace.as_deref(),
        )?;
        let pid_for_store = pid;
        tokio::task::spawn_blocking(move || {
            let _ = modules::cursor_instance::update_default_pid(Some(pid_for_store));
        });

        let running = modules::cursor_instance::resolve_cursor_pid(Some(pid), None).is_some();
        return Ok(InstanceProfileView {
            id: DEFAULT_INSTANCE_ID.to_string(),
            name: String::new(),
            user_data_dir: default_dir_str,
            working_dir: None,
            extra_args: default_settings.extra_args,
            bind_account_id: default_settings.bind_account_id,
            created_at: 0,
            last_launched_at: None,
            last_pid: Some(pid),
            running,
            initialized: is_profile_initialized(&default_dir.to_string_lossy()),
            is_default: true,
            follow_local_account: false,
            app_path: None,
        });
    }

    let store = modules::cursor_instance::load_instance_store()?;
    let instance = store
        .instances
        .into_iter()
        .find(|item| item.id == instance_id)
        .ok_or("实例不存在")?;

    let instance =
        modules::cursor_instance::ensure_instance_bound_to_multi_install(&instance.id).unwrap_or(instance);

    modules::logger::log_info(&format!(
        "[Cursor Instance Start] begin id={}, profile={}, last_pid={:?}",
        instance.id, instance.user_data_dir, instance.last_pid
    ));

    if !skip_prelaunch_close {
        if let Some(pid) = modules::cursor_instance::resolve_cursor_pid(
            instance.last_pid,
            Some(&instance.user_data_dir),
        ) {
            modules::logger::log_info(&format!(
                "[Cursor Instance Start] closing resolved last_pid={} for id={}",
                pid, instance.id
            ));
            modules::process::close_pid(pid, 20)?;
            let _ = modules::cursor_instance::update_instance_pid(&instance.id, None)?;
        }

        modules::logger::log_info(&format!(
            "[Cursor Instance Start] strict profile close begin id={}, profile={}",
            instance.id, instance.user_data_dir
        ));
        modules::cursor_instance::close_cursor_profile_strict(&instance.user_data_dir, 20)?;
        modules::logger::log_info(&format!(
            "[Cursor Instance Start] strict profile close done id={}",
            instance.id
        ));
    } else {
        modules::logger::log_info(&format!(
            "[Cursor Switch] 切号后跳过二次 close，直接启动实例: {}",
            instance.id
        ));
        // 多开无感：实例已在跑则不二次启动（对齐默认无感；对齐续杯不关窗热换）。
        if let Some(existing_pid) = modules::cursor_instance::resolve_cursor_pid(
            instance.last_pid,
            Some(&instance.user_data_dir),
        ) {
            modules::logger::log_info(&format!(
                "[Cursor Switch] 多开实例已在运行，跳过启动: id={}, pid={}",
                instance.id, existing_pid
            ));
            modules::cursor_account::spawn_multi_cdp_auth_resync_after_launch(
                std::path::PathBuf::from(&instance.user_data_dir),
            );
            let initialized = is_profile_initialized(&instance.user_data_dir);
            let mut view = InstanceProfileView::from_profile(instance, true, initialized);
            view.last_pid = Some(existing_pid);
            return Ok(view);
        }
    }

    let extra_args = modules::process::parse_extra_args(&instance.extra_args);
    let workspace = modules::cursor_instance::resolve_launch_workspace(
        instance.working_dir.as_deref(),
        Some(&instance.user_data_dir),
    );
    let use_new_window =
        modules::cursor_instance::should_use_new_window_for_profile(&instance.user_data_dir);
    let launch_exe = modules::cursor_instance::resolve_multi_instance_launch_path(
        instance.app_path.as_deref(),
    )?;
    // 多开：保留管家注入，叠总控优先层，使本窗令牌压过管家全局 get-token。
    match modules::cursor_hot_priority::ensure_multi_install_cockpit_priority_shim(&launch_exe) {
        Ok(changed) => modules::logger::log_info(&format!(
            "[Cursor Priority] 多开优先层 ok changed={} xubei_still={} shim={}",
            changed,
            modules::cursor_hot_priority::multi_workbench_still_has_xubei(&launch_exe),
            modules::cursor_hot_priority::multi_workbench_has_priority_shim(&launch_exe)
        )),
        Err(err) => modules::logger::log_warn(&format!(
            "[Cursor Priority] 多开优先层写入失败: {}",
            err
        )),
    }
    match modules::cursor_multi_util_eh::ensure_multi_install_util_eh(&launch_exe) {
        Ok(changed) => modules::logger::log_info(&format!(
            "[Cursor UtilEH] 多开 util/EH ok changed={} present={}",
            changed,
            modules::cursor_multi_util_eh::multi_install_has_util_eh(&launch_exe)
        )),
        Err(err) => modules::logger::log_warn(&format!(
            "[Cursor UtilEH] 多开 util/EH 写入失败: {}",
            err
        )),
    }
    modules::logger::log_info(&format!(
        "[Cursor Instance Start] launching id={}, exe={}, use_new_window={}, workspace={}",
        instance.id,
        launch_exe.display(),
        use_new_window,
        workspace
            .as_ref()
            .map(|path| path.display().to_string())
            .unwrap_or_else(|| "-".to_string())
    ));
    let pid = modules::cursor_instance::start_cursor_with_args_with_new_window_at(
        &instance.user_data_dir,
        &extra_args,
        use_new_window,
        workspace.as_deref(),
        Some(launch_exe.as_path()),
    )?;
    modules::logger::log_info(&format!(
        "[Cursor Instance Start] launch returned id={}, pid={}",
        instance.id, pid
    ));
    modules::cursor_account::spawn_multi_cdp_auth_resync_after_launch(
        std::path::PathBuf::from(&instance.user_data_dir),
    );
    let instance_id_for_store = instance.id.clone();
    let pid_for_store = pid;
    tokio::task::spawn_blocking(move || {
        let _ = modules::cursor_instance::update_instance_after_start(
            &instance_id_for_store,
            pid_for_store,
        );
    });

    let updated = instance;
    let running =
        modules::cursor_instance::resolve_cursor_pid(Some(pid), Some(&updated.user_data_dir))
            .is_some();
    let initialized = is_profile_initialized(&updated.user_data_dir);
    let mut view = InstanceProfileView::from_profile(updated, running, initialized);
    view.last_pid = Some(pid);
    view.last_launched_at = Some(chrono::Utc::now().timestamp_millis());
    Ok(view)
}

#[tauri::command]
pub async fn cursor_stop_instance(instance_id: String) -> Result<InstanceProfileView, String> {
    if instance_id == DEFAULT_INSTANCE_ID {
        let default_dir = modules::cursor_instance::get_default_cursor_user_data_dir()?;
        let default_dir_str = default_dir.to_string_lossy().to_string();
        let default_settings = modules::cursor_instance::load_default_settings()?;

        if let Some(pid) =
            modules::cursor_instance::resolve_cursor_pid(default_settings.last_pid, None)
        {
            modules::process::close_pid(pid, 20)?;
        }

        let updated_settings = modules::cursor_instance::update_default_pid(None)?;
        let running = updated_settings
            .last_pid
            .and_then(|pid| modules::cursor_instance::resolve_cursor_pid(Some(pid), None))
            .is_some();

        return Ok(InstanceProfileView {
            id: DEFAULT_INSTANCE_ID.to_string(),
            name: String::new(),
            user_data_dir: default_dir_str,
            working_dir: None,
            extra_args: default_settings.extra_args,
            bind_account_id: default_settings.bind_account_id,
            created_at: 0,
            last_launched_at: None,
            last_pid: None,
            running,
            initialized: is_profile_initialized(&default_dir.to_string_lossy()),
            is_default: true,
            follow_local_account: false,
            app_path: None,
        });
    }

    let store = modules::cursor_instance::load_instance_store()?;
    let instance = store
        .instances
        .into_iter()
        .find(|item| item.id == instance_id)
        .ok_or("实例不存在")?;

    if let Some(pid) = modules::cursor_instance::resolve_cursor_pid(
        instance.last_pid,
        Some(&instance.user_data_dir),
    ) {
        modules::process::close_pid(pid, 20)?;
    }

    let updated = modules::cursor_instance::update_instance_pid(&instance.id, None)?;
    let initialized = is_profile_initialized(&updated.user_data_dir);
    Ok(InstanceProfileView::from_profile(
        updated,
        false,
        initialized,
    ))
}

#[tauri::command]
pub async fn cursor_open_instance_window(instance_id: String) -> Result<(), String> {
    if instance_id == DEFAULT_INSTANCE_ID {
        let default_settings: DefaultInstanceSettings =
            modules::cursor_instance::load_default_settings()?;
        modules::cursor_instance::focus_cursor_instance(default_settings.last_pid, None)
            .map_err(|err| format!("定位 Cursor 默认实例窗口失败: {}", err))?;
        return Ok(());
    }

    let store = modules::cursor_instance::load_instance_store()?;
    let instance = store
        .instances
        .into_iter()
        .find(|item| item.id == instance_id)
        .ok_or("实例不存在")?;

    modules::cursor_instance::focus_cursor_instance(
        instance.last_pid,
        Some(&instance.user_data_dir),
    )
    .map_err(|err| {
        format!(
            "定位 Cursor 实例窗口失败: instance_id={}, err={}",
            instance.id, err
        )
    })?;

    Ok(())
}

#[tauri::command]
pub async fn cursor_close_all_instances() -> Result<(), String> {
    let store = modules::cursor_instance::load_instance_store()?;
    let default_dir = modules::cursor_instance::get_default_cursor_user_data_dir()?;

    let mut target_dirs: Vec<String> = Vec::new();
    target_dirs.push(default_dir.to_string_lossy().to_string());
    for instance in &store.instances {
        let dir = instance.user_data_dir.trim();
        if !dir.is_empty() {
            target_dirs.push(dir.to_string());
        }
    }

    modules::cursor_instance::close_cursor(&target_dirs, 20)?;
    let _ = modules::cursor_instance::clear_all_pids();
    Ok(())
}

/// 运行中自动换号：只服务默认 Cursor（多开除外，见 2026-09-10 主人纠正）。
pub fn spawn_runtime_auto_switch(app: AppHandle) {
    modules::logger::log_info("[AutoSwitch] runtime tick spawned (default page only)");
    tauri::async_runtime::spawn(async move {
        loop {
            tick_runtime_auto_switch(&app).await;
            tokio::time::sleep(Duration::from_secs(AUTO_SWITCH_TICK_SECS)).await;
        }
    });
}

/// 单个实例的自动换号判定与执行。
///
/// `instance_id` 为 `DEFAULT_INSTANCE_ID` 时代表默认 Cursor，否则为多开实例。
/// `bind_id` 为该实例当前绑定的账号；`pid` 为已解析的进程号（None 表示未运行）。
async fn tick_auto_switch_for_instance(
    app: &AppHandle,
    instance_id: &str,
    bind_id: &str,
    pid: Option<u32>,
) {
    // [2026-09-10 主人纠正] 自动换号只服务默认页，多开除外。
    // 多开实例的轮换走「实例 Play / 多开强制轮换」（`pick_cursor_rotation_account`），
    // 不在这里自动换号，避免每个多开实例各自弹「换号成功」造成重复弹窗。
    let is_default = instance_id == DEFAULT_INSTANCE_ID;
    if !is_default {
        return;
    }
    let label = "默认";

    let bind_id_for_probe = bind_id.to_string();
    let should_switch = match tokio::task::spawn_blocking(move || {
        // 判定完全交给管家原版代码：should_auto_switch 内部走管家
        // fetch_period_usage(token) → evaluate_usage(period)，管家说换就换、说不用换就不换。
        // Python 冷启动和网络请求是同步工作，不能占用 Tokio worker。
        modules::cursor_account::should_auto_switch(&bind_id_for_probe)
    })
    .await
    {
        Ok(value) => value,
        Err(err) => {
            modules::logger::log_warn(&format!(
                "[AutoSwitch] 用量判定任务异常: instance={}, error={}",
                instance_id, err
            ));
            return;
        }
    };
    if !should_switch {
        modules::logger::log_info(&format!(
            "[AutoSwitch] skip: 管家判定无需换号 instance={}, id={}, pid={:?}",
            instance_id, bind_id, pid
        ));
        return;
    }

    let from_email = modules::cursor_account::load_account(bind_id)
        .map(|account| account.email)
        .unwrap_or_else(|| bind_id.to_string());

    modules::logger::log_info(&format!(
        "[AutoSwitch] triggering {} switch: instance={}, from={}, pid={:?}",
        label, instance_id, from_email, pid
    ));

    // 自动换号只从 Cockpit 本地池选号，避免巡检调用云端 /api/v1/switch 消耗租号额度。
    // 等待本地池路径完成真实 Cursor 应用后再返回，避免把“已发起”误报为“已完成”。
    match modules::cursor_account::local_pool_switch_from_wuxian_state_async().await {
        Ok(to_email) => {
            modules::logger::log_info(&format!(
                "[AutoSwitch] {}自动换号完成（本地池）: instance={}, from={}, to={}",
                label, instance_id, from_email, to_email
            ));
            let _ = app.emit(
                "accounts:changed",
                serde_json::json!({
                    "platformId": "cursor",
                    "accountId": "",
                    "reason": "auto-switch",
                    "instanceId": instance_id,
                }),
            );
        }
        Err(err) => modules::logger::log_warn(&format!(
            "[AutoSwitch] {}自动换号失败: instance={}, error={}",
            label, instance_id, err
        )),
    }
}

/// 0021：巡查心跳计数。开关关闭时原本完全静默，无法从日志判断巡查是否还活着，
/// 这里每 15 次 tick（约 5 分钟）留一条存活日志。
static RUNTIME_TICK_COUNT: AtomicU64 = AtomicU64::new(0);

async fn tick_runtime_auto_switch(app: &AppHandle) {
    if AUTO_SWITCH_TICK_IN_PROGRESS.swap(true, Ordering::SeqCst) {
        modules::logger::log_info("[AutoSwitch] 上一轮巡检仍在执行，跳过本轮");
        return;
    }

    struct TickGuard;
    impl Drop for TickGuard {
        fn drop(&mut self) {
            AUTO_SWITCH_TICK_IN_PROGRESS.store(false, Ordering::SeqCst);
        }
    }
    let _tick_guard = TickGuard;

    // 0021：开关以磁盘配置为准，内存值仅在读盘失败时回退。
    //
    // 实测（2026-09-20）：磁盘 config.json 的开关被改成开启后，进程内存仍为关闭，
    // 巡查因此全程静默、一次都没判定过。以磁盘为准可杜绝这类内存/磁盘不一致。
    let context = match tokio::task::spawn_blocking(move || {
        let enabled = match crate::modules::config::load_user_config() {
            Ok(cfg) => cfg.auto_switch_enabled,
            Err(err) => {
                modules::logger::log_warn(&format!(
                    "[AutoSwitch] 读取磁盘配置失败，回退内存值: {}",
                    err
                ));
                modules::cursor_account::is_auto_switch_enabled()
            }
        };
        if !enabled {
            return Ok::<Option<(String, Option<u32>)>, String>(None);
        }

        let store = modules::cursor_instance::load_instance_store()?;
        let default_dir = modules::cursor_instance::get_default_cursor_user_data_dir()?;
        let default_dir_str = default_dir.to_string_lossy();
        let default_pid = modules::cursor_instance::resolve_cursor_pid(
            store.default_settings.last_pid,
            Some(default_dir_str.as_ref()),
        );
        let default_bind_id = store
            .default_settings
            .bind_account_id
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(|value| value.to_string())
            .or_else(|| modules::cursor_account::resolve_current_account_id_from_local_state());
        Ok(default_bind_id.map(|id| (id, default_pid)))
    })
    .await
    {
        Ok(Ok(value)) => value,
        Ok(Err(err)) => {
            modules::logger::log_warn(&format!("[AutoSwitch] 读取巡检上下文失败: {}", err));
            return;
        }
        Err(err) => {
            modules::logger::log_warn(&format!("[AutoSwitch] 巡检上下文任务异常: {}", err));
            return;
        }
    };

    let Some((bind_id, default_pid)) = context else {
        let n = RUNTIME_TICK_COUNT.fetch_add(1, Ordering::Relaxed) + 1;
        if n % 15 == 0 {
            modules::logger::log_info(&format!(
                "[AutoSwitch] tick alive: auto_switch disabled or no default binding (ticks={})",
                n
            ));
        }
        return;
    };

    tick_auto_switch_for_instance(app, DEFAULT_INSTANCE_ID, &bind_id, default_pid).await;
}
