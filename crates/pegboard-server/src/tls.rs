//! TLS for `serve`: a certificate and key from PEM files, read at start and again on
//! `SIGHUP` (phase 4 design, "서버", K14). TLS 1.2 and 1.3.

use rustls::pki_types::{pem::PemObject, CertificateDer, PrivateKeyDer};
use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};
use tokio_rustls::TlsAcceptor;

pub fn provider() -> Arc<rustls::crypto::CryptoProvider> {
    Arc::new(rustls::crypto::aws_lc_rs::default_provider())
}

/// A server configuration from PEM bytes.
pub fn server_config(cert_pem: &[u8], key_pem: &[u8]) -> Result<Arc<rustls::ServerConfig>, String> {
    let certs: Vec<CertificateDer<'static>> = CertificateDer::pem_slice_iter(cert_pem)
        .collect::<Result<_, _>>()
        .map_err(|e| format!("certificate file: {e}"))?;
    if certs.is_empty() {
        return Err("certificate file: no certificate".into());
    }
    let key = PrivateKeyDer::from_pem_slice(key_pem).map_err(|e| format!("key file: {e}"))?;
    let mut cfg = rustls::ServerConfig::builder_with_provider(provider())
        .with_safe_default_protocol_versions()
        .map_err(|e| e.to_string())?
        .with_no_client_auth()
        .with_single_cert(certs, key)
        .map_err(|e| format!("certificate and key: {e}"))?;
    cfg.alpn_protocols = vec![b"http/1.1".to_vec()];
    Ok(Arc::new(cfg))
}

/// The acceptor in use, replaced on reload.
pub struct Tls {
    cert: Option<PathBuf>,
    key: Option<PathBuf>,
    acceptor: RwLock<TlsAcceptor>,
}

impl Tls {
    pub fn from_files(cert: &Path, key: &Path) -> Result<Tls, String> {
        let cfg = Self::read(cert, key)?;
        Ok(Tls {
            cert: Some(cert.to_owned()),
            key: Some(key.to_owned()),
            acceptor: RwLock::new(TlsAcceptor::from(cfg)),
        })
    }

    pub fn from_pem(cert_pem: &[u8], key_pem: &[u8]) -> Result<Tls, String> {
        Ok(Tls {
            cert: None,
            key: None,
            acceptor: RwLock::new(TlsAcceptor::from(server_config(cert_pem, key_pem)?)),
        })
    }

    fn read(cert: &Path, key: &Path) -> Result<Arc<rustls::ServerConfig>, String> {
        let c = std::fs::read(cert).map_err(|e| format!("certificate file: {}", e.kind()))?;
        let k = std::fs::read(key).map_err(|e| format!("key file: {}", e.kind()))?;
        server_config(&c, &k)
    }

    /// Reads the files again; on an error the old certificate stays.
    pub fn reload(&self) -> Result<(), String> {
        let (Some(c), Some(k)) = (&self.cert, &self.key) else {
            return Ok(());
        };
        let cfg = Self::read(c, k)?;
        *self.acceptor.write().unwrap() = TlsAcceptor::from(cfg);
        Ok(())
    }

    pub fn acceptor(&self) -> TlsAcceptor {
        self.acceptor.read().unwrap().clone()
    }
}
