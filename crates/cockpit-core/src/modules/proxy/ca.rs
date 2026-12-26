use anyhow::{Context, Result};
use rcgen::{
    BasicConstraints, CertificateParams, DnType, IsCa, KeyPair, KeyUsagePurpose,
    SanType,
};
use std::fs;
use std::path::Path;
use std::sync::Arc;

#[cfg(target_os = "windows")]
use std::os::windows::process::CommandExt;

/// CA 证书与私钥管理
#[derive(Clone)]
pub struct CaManager {
    pub ca_cert_pem: String,
    pub ca_key_pem: String,
    pub ca_keypair: Arc<KeyPair>,
}

impl CaManager {
    /// 加载已有 CA 或自动生成新的自签根证书
    pub fn load_or_create<P: AsRef<Path>>(storage_dir: P) -> Result<Self> {
        let dir = storage_dir.as_ref();
        fs::create_dir_all(dir)?;

        let cert_path = dir.join("cockpit-ca.crt");
        let key_path = dir.join("cockpit-ca.key");

        if cert_path.exists() && key_path.exists() {
            let ca_cert_pem = fs::read_to_string(&cert_path)?;
            let ca_key_pem = fs::read_to_string(&key_path)?;
            if let Ok(keypair) = KeyPair::from_pem(&ca_key_pem) {
                return Ok(Self {
                    ca_cert_pem,
                    ca_key_pem,
                    ca_keypair: Arc::new(keypair),
                });
            }
        }

        // 生成新的根证书
        let mut params = CertificateParams::default();
        params.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
        params.distinguished_name.push(DnType::CommonName, "Cockpit Tools Root CA");
        params.distinguished_name.push(DnType::OrganizationName, "Cockpit Security");
        params.key_usages.push(KeyUsagePurpose::KeyCertSign);
        params.key_usages.push(KeyUsagePurpose::CrlSign);

        let keypair = KeyPair::generate()?;
        let ca_cert = params.self_signed(&keypair)?;
        let ca_cert_pem = ca_cert.pem();
        let ca_key_pem = keypair.serialize_pem();

        fs::write(&cert_path, &ca_cert_pem)?;
        fs::write(&key_path, &ca_key_pem)?;

        Ok(Self {
            ca_cert_pem,
            ca_key_pem,
            ca_keypair: Arc::new(keypair),
        })
    }

    /// 为目标域名动态签发服务端证书 (PEM cert + PEM key)
    pub fn issue_server_cert(&self, domain: &str) -> Result<(String, String)> {
        let mut params = CertificateParams::new(vec![domain.to_string()])?;
        params.distinguished_name.push(DnType::CommonName, domain);
        params.subject_alt_names.push(SanType::DnsName(domain.try_into()?));

        let server_keypair = KeyPair::generate()?;
        
        let mut ca_params = CertificateParams::default();
        ca_params.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
        ca_params.distinguished_name.push(DnType::CommonName, "Cockpit Tools Root CA");
        let ca_cert = ca_params.self_signed(&*self.ca_keypair)?;

        let server_cert = params.signed_by(&server_keypair, &ca_cert, &*self.ca_keypair)?;

        Ok((server_cert.pem(), server_keypair.serialize_pem()))
    }

    /// 将根证书安装至 Windows 系统受信任的根证书颁发机构 (ROOT)
    #[cfg(target_os = "windows")]
    pub fn install_to_windows_root(&self, ca_path: &Path) -> Result<()> {
        let output = std::process::Command::new("certutil")
            .args(&["-addstore", "-f", "ROOT", &ca_path.to_string_lossy()])
            .creation_flags(0x08000000) // CREATE_NO_WINDOW
            .output()
            .context("Failed to execute certutil -addstore")?;

        if !output.status.success() {
            let err = String::from_utf8_lossy(&output.stderr);
            return Err(anyhow::anyhow!("certutil install failed: {}", err));
        }

        Ok(())
    }

    /// 从 Windows 系统根证书中卸载
    #[cfg(target_os = "windows")]
    pub fn uninstall_from_windows_root(&self) -> Result<()> {
        let _ = std::process::Command::new("certutil")
            .args(&["-delstore", "ROOT", "Cockpit Tools Root CA"])
            .creation_flags(0x08000000)
            .output();
        Ok(())
    }
}
