use cockpit_core::modules::proxy::{
    CaManager, HostsManager, ProxyEngine, ProxyEngineConfig, ProxyEngineStats,
    TARGET_PROXY_DOMAINS,
};
use lazy_static::lazy_static;
use std::ops::Deref;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

lazy_static! {
    static ref GLOBAL_PROXY_ENGINE: Mutex<Option<Arc<ProxyEngine>>> = Mutex::new(None);
}

fn get_ca_dir() -> PathBuf {
    dirs::home_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join(".antigravity_cockpit")
        .join("ca")
}

#[tauri::command]
pub async fn start_mitm_proxy(port: Option<u16>, enable_tls_spoof: Option<bool>) -> Result<ProxyEngineStats, String> {
    let ca_dir = get_ca_dir();
    let ca = CaManager::load_or_create(&ca_dir).map_err(|e| e.to_string())?;

    let config = ProxyEngineConfig {
        listen_port: port.unwrap_or(18080),
        enable_tls_spoof: enable_tls_spoof.unwrap_or(true),
        enable_auto_rotate_on_exhaust: true,
        current_bearer_token: None,
        current_email: None,
        upstream_proxy: Default::default(),
    };

    let engine = Arc::new(ProxyEngine::new(config, ca));
    engine.start().await.map_err(|e| e.to_string())?;

    let stats = engine.stats.read().await.clone();
    {
        let mut guard = GLOBAL_PROXY_ENGINE.deref().lock().map_err(|e| e.to_string())?;
        *guard = Some(engine);
    }

    Ok(stats)
}

#[tauri::command]
pub async fn stop_mitm_proxy() -> Result<(), String> {
    let engine_opt = {
        let mut guard = GLOBAL_PROXY_ENGINE.deref().lock().map_err(|e| e.to_string())?;
        guard.take()
    };
    if let Some(engine) = engine_opt {
        engine.stop().await;
    }
    Ok(())
}

#[tauri::command]
pub async fn get_proxy_status() -> Result<ProxyEngineStats, String> {
    let engine_opt = {
        let guard = GLOBAL_PROXY_ENGINE.deref().lock().map_err(|e| e.to_string())?;
        guard.clone()
    };
    if let Some(engine) = engine_opt {
        Ok(engine.stats.read().await.clone())
    } else {
        Ok(ProxyEngineStats {
            is_running: false,
            listen_port: 18080,
            intercepted_requests_count: 0,
            active_connections: 0,
            current_active_token_email: None,
        })
    }
}

#[tauri::command]
pub async fn install_ca_cert() -> Result<String, String> {
    let ca_dir = get_ca_dir();
    let ca = CaManager::load_or_create(&ca_dir).map_err(|e| e.to_string())?;
    let cert_path = ca_dir.join("cockpit-ca.crt");
    
    #[cfg(target_os = "windows")]
    ca.install_to_windows_root(&cert_path).map_err(|e| e.to_string())?;

    Ok(format!("CA certificate installed successfully from {:?}", cert_path))
}

#[tauri::command]
pub async fn uninstall_ca_cert() -> Result<String, String> {
    let ca_dir = get_ca_dir();
    let ca = CaManager::load_or_create(&ca_dir).map_err(|e| e.to_string())?;

    #[cfg(target_os = "windows")]
    ca.uninstall_from_windows_root().map_err(|e| e.to_string())?;

    Ok("CA certificate uninstalled successfully".to_string())
}

#[tauri::command]
pub async fn add_hosts_intercept_rules() -> Result<String, String> {
    HostsManager::add_intercept_rules(TARGET_PROXY_DOMAINS, "127.0.0.1")
        .map_err(|e| e.to_string())?;
    Ok("Hosts intercept rules injected successfully".to_string())
}

#[tauri::command]
pub async fn remove_hosts_intercept_rules() -> Result<String, String> {
    HostsManager::remove_intercept_rules().map_err(|e| e.to_string())?;
    Ok("Hosts intercept rules removed successfully".to_string())
}

lazy_static! {
    static ref GLOBAL_SIDECAR_MANAGER: Mutex<Option<Arc<cockpit_core::modules::proxy::SidecarManager>>> = Mutex::new(None);
}

#[tauri::command]
pub async fn start_sidecar_proxy(port: Option<u16>) -> Result<cockpit_core::modules::proxy::SidecarStatus, String> {
    let sidecar = Arc::new(cockpit_core::modules::proxy::SidecarManager::new(port));
    let status = sidecar.start().await.map_err(|e| e.to_string())?;
    {
        let mut guard = GLOBAL_SIDECAR_MANAGER.deref().lock().map_err(|e| e.to_string())?;
        *guard = Some(sidecar);
    }
    Ok(status)
}

#[tauri::command]
pub async fn stop_sidecar_proxy() -> Result<(), String> {
    let sidecar_opt = {
        let mut guard = GLOBAL_SIDECAR_MANAGER.deref().lock().map_err(|e| e.to_string())?;
        guard.take()
    };
    if let Some(sidecar) = sidecar_opt {
        sidecar.stop().await.map_err(|e| e.to_string())?;
    }
    Ok(())
}

#[tauri::command]
pub async fn get_sidecar_status() -> Result<cockpit_core::modules::proxy::SidecarStatus, String> {
    let sidecar_opt = {
        let guard = GLOBAL_SIDECAR_MANAGER.deref().lock().map_err(|e| e.to_string())?;
        guard.clone()
    };
    if let Some(sidecar) = sidecar_opt {
        sidecar.get_status().await.map_err(|e| e.to_string())
    } else {
        let sidecar = cockpit_core::modules::proxy::SidecarManager::new(None);
        sidecar.get_status().await.map_err(|e| e.to_string())
    }
}

#[tauri::command]
pub fn sync_accounts_to_proxy_pool(
    accounts: Vec<cockpit_core::modules::proxy::ProxyPoolAccountEntry>,
) -> Result<usize, String> {
    cockpit_core::modules::proxy::ProxyAccountPoolSynchronizer::push_accounts_to_proxy_pool(accounts)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn get_proxy_pool_snapshot() -> Result<Vec<cockpit_core::modules::proxy::ProxyPoolAccountEntry>, String> {
    cockpit_core::modules::proxy::ProxyAccountPoolSynchronizer::read_proxy_pool_snapshot()
        .map_err(|e| e.to_string())
}
