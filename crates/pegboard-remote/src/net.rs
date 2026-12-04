//! HTTPS and WebSocket-over-TLS to the Pegboard server, with rustls (the `ring` provider).
//! The roots are the OS's plus, optionally, one CA file (a private CA or the test CA).
//! One TCP and TLS connection per request: the API is small and rare.

use bytes::Bytes;
use http_body_util::{BodyExt, Full, Limited};
use rustls::pki_types::{pem::PemObject, CertificateDer, ServerName};
use std::sync::Arc;
use tokio::net::TcpStream;
use tokio_rustls::client::TlsStream;

/// The subprotocol every Pegboard WebSocket asks for.
pub const SUBPROTOCOL: &str = "pegboard.v1";
/// The largest HTTP response body taken.
pub const MAX_RESPONSE: usize = 16 << 20;
const CONNECT_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(15);
const REQUEST_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(60);

pub use rustls::ClientConfig;

pub type Ws = tokio_tungstenite::WebSocketStream<TlsStream<TcpStream>>;

#[derive(Debug, thiserror::Error)]
pub enum NetError {
    #[error("bad server address: {0}")]
    Address(String),
    #[error("cannot reach the server: {0}")]
    Connect(String),
    #[error("TLS: {0}")]
    Tls(String),
    #[error("HTTP: {0}")]
    Http(String),
    #[error("the server's answer is too big")]
    TooBig,
    #[error("the server took too long")]
    Timeout,
}

/// A server's public origin: `https://host[:port]`, nothing after it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Origin {
    pub host: String,
    pub port: u16,
}

impl Origin {
    /// Parses `https://host[:port]` (a trailing `/` is dropped). Only https.
    pub fn parse(s: &str) -> Result<Origin, NetError> {
        let bad = || NetError::Address("use https://host[:port]".into());
        let rest = s.strip_prefix("https://").ok_or_else(bad)?;
        let rest = rest.strip_suffix('/').unwrap_or(rest);
        if rest.is_empty() || rest.contains(['/', '?', '#', '@', ' ']) {
            return Err(bad());
        }
        let (host, port) = if let Some(r) = rest.strip_prefix('[') {
            let (h, p) = r.split_once(']').ok_or_else(bad)?;
            (h.to_owned(), p)
        } else {
            match rest.rsplit_once(':') {
                Some((h, p)) => (h.to_owned(), p),
                None => (rest.to_owned(), ""),
            }
        };
        let port = match port {
            "" => 443,
            p => p
                .strip_prefix(':')
                .unwrap_or(p)
                .parse()
                .map_err(|_| bad())?,
        };
        if host.is_empty() || port == 0 {
            return Err(bad());
        }
        Ok(Origin {
            host: host.to_ascii_lowercase(),
            port,
        })
    }

    /// `https://host[:port]` in its one written form (the form signatures bind).
    pub fn url(&self) -> String {
        let host = if self.host.contains(':') {
            format!("[{}]", self.host)
        } else {
            self.host.clone()
        };
        if self.port == 443 {
            format!("https://{host}")
        } else {
            format!("https://{host}:{}", self.port)
        }
    }

    fn authority(&self) -> String {
        self.url().trim_start_matches("https://").to_owned()
    }
}

/// A rustls client configuration: the OS's roots, and the CA in `ca_pem` if given.
pub fn client_config(ca_pem: Option<&[u8]>) -> Result<Arc<rustls::ClientConfig>, NetError> {
    let mut roots = rustls::RootCertStore::empty();
    if let Some(pem) = ca_pem {
        let mut n = 0;
        for c in CertificateDer::pem_slice_iter(pem) {
            let c = c.map_err(|e| NetError::Tls(format!("CA file: {e}")))?;
            roots
                .add(c)
                .map_err(|e| NetError::Tls(format!("CA file: {e}")))?;
            n += 1;
        }
        if n == 0 {
            return Err(NetError::Tls("CA file has no certificate".into()));
        }
    }
    for c in rustls_native_certs::load_native_certs().certs {
        let _ = roots.add(c);
    }
    let cfg = rustls::ClientConfig::builder_with_provider(Arc::new(
        rustls::crypto::aws_lc_rs::default_provider(),
    ))
    .with_safe_default_protocol_versions()
    .map_err(|e| NetError::Tls(e.to_string()))?
    .with_root_certificates(roots)
    .with_no_client_auth();
    Ok(Arc::new(cfg))
}

async fn tls_connect(
    cfg: &Arc<rustls::ClientConfig>,
    origin: &Origin,
) -> Result<TlsStream<TcpStream>, NetError> {
    let tcp = tokio::time::timeout(
        CONNECT_TIMEOUT,
        TcpStream::connect((origin.host.as_str(), origin.port)),
    )
    .await
    .map_err(|_| NetError::Timeout)?
    .map_err(|e| NetError::Connect(e.kind().to_string()))?;
    let _ = tcp.set_nodelay(true);
    let name = ServerName::try_from(origin.host.clone())
        .map_err(|_| NetError::Address("bad host name".into()))?;
    tokio::time::timeout(
        CONNECT_TIMEOUT,
        tokio_rustls::TlsConnector::from(cfg.clone()).connect(name, tcp),
    )
    .await
    .map_err(|_| NetError::Timeout)?
    .map_err(|e| NetError::Tls(e.to_string()))
}

/// One HTTP request; returns the status and the body.
pub async fn request(
    cfg: &Arc<rustls::ClientConfig>,
    origin: &Origin,
    method: &str,
    path: &str,
    bearer: Option<&str>,
    body: Option<Vec<u8>>,
) -> Result<(u16, Vec<u8>), NetError> {
    tokio::time::timeout(
        REQUEST_TIMEOUT,
        request_inner(cfg, origin, method, path, bearer, body),
    )
    .await
    .map_err(|_| NetError::Timeout)?
}

async fn request_inner(
    cfg: &Arc<rustls::ClientConfig>,
    origin: &Origin,
    method: &str,
    path: &str,
    bearer: Option<&str>,
    body: Option<Vec<u8>>,
) -> Result<(u16, Vec<u8>), NetError> {
    let tls = tls_connect(cfg, origin).await?;
    let (mut sender, conn) =
        hyper::client::conn::http1::handshake(hyper_util::rt::TokioIo::new(tls))
            .await
            .map_err(|e| NetError::Http(e.to_string()))?;
    let driver = tokio::spawn(async move {
        let _ = conn.await;
    });
    let mut req = hyper::Request::builder()
        .method(method)
        .uri(path)
        .header("host", origin.authority())
        .header("user-agent", "pegboard");
    if let Some(t) = bearer {
        req = req.header("authorization", format!("Bearer {t}"));
    }
    let has_body = body.is_some();
    if has_body {
        req = req.header("content-type", "application/json");
    }
    let req = req
        .body(Full::new(Bytes::from(body.unwrap_or_default())))
        .map_err(|e| NetError::Http(e.to_string()))?;
    let resp = sender
        .send_request(req)
        .await
        .map_err(|e| NetError::Http(e.to_string()))?;
    let status = resp.status().as_u16();
    let bytes = Limited::new(resp.into_body(), MAX_RESPONSE)
        .collect()
        .await
        .map_err(|_| NetError::TooBig)?
        .to_bytes();
    driver.abort();
    Ok((status, bytes.to_vec()))
}

/// Opens a WebSocket at `path` with the `pegboard.v1` subprotocol.
pub async fn websocket(
    cfg: &Arc<rustls::ClientConfig>,
    origin: &Origin,
    path: &str,
    bearer: Option<&str>,
) -> Result<Ws, NetError> {
    websocket_with(cfg, origin, path, bearer, Some(SUBPROTOCOL)).await
}

/// The same with any subprotocol, or none (tests).
pub async fn websocket_with(
    cfg: &Arc<rustls::ClientConfig>,
    origin: &Origin,
    path: &str,
    bearer: Option<&str>,
    subprotocol: Option<&str>,
) -> Result<Ws, NetError> {
    use tokio_tungstenite::tungstenite::client::IntoClientRequest;
    let tls = tls_connect(cfg, origin).await?;
    let url = format!("wss://{}{path}", origin.authority());
    let mut req = url
        .into_client_request()
        .map_err(|e| NetError::Http(e.to_string()))?;
    let h = req.headers_mut();
    if let Some(p) = subprotocol {
        h.insert(
            "sec-websocket-protocol",
            p.parse()
                .map_err(|_| NetError::Http("bad subprotocol".into()))?,
        );
    }
    if let Some(t) = bearer {
        h.insert(
            "authorization",
            format!("Bearer {t}")
                .parse()
                .map_err(|_| NetError::Http("bad token".into()))?,
        );
    }
    let cfg = tokio_tungstenite::tungstenite::protocol::WebSocketConfig::default()
        .max_message_size(Some(pegboard_tunnel::frame::MAX_FRAME + 1024))
        .max_frame_size(Some(pegboard_tunnel::frame::MAX_FRAME + 1024));
    let (ws, resp) = tokio::time::timeout(
        CONNECT_TIMEOUT,
        tokio_tungstenite::client_async_with_config(req, tls, Some(cfg)),
    )
    .await
    .map_err(|_| NetError::Timeout)?
    .map_err(|e| match e {
        tokio_tungstenite::tungstenite::Error::Http(r) => {
            NetError::Http(format!("status {}", r.status().as_u16()))
        }
        e => NetError::Http(e.to_string()),
    })?;
    if subprotocol.is_some()
        && resp
            .headers()
            .get("sec-websocket-protocol")
            .and_then(|v| v.to_str().ok())
            != subprotocol
    {
        return Err(NetError::Http("the server did not take pegboard.v1".into()));
    }
    Ok(ws)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn origin_forms() {
        let o = Origin::parse("https://Pegboard.Example.invalid").unwrap();
        assert_eq!(o.url(), "https://pegboard.example.invalid");
        assert_eq!(o.port, 443);
        assert_eq!(
            Origin::parse("https://127.0.0.1:8443/").unwrap().url(),
            "https://127.0.0.1:8443"
        );
        assert_eq!(
            Origin::parse("https://x.example.invalid:443")
                .unwrap()
                .url(),
            "https://x.example.invalid"
        );
        assert_eq!(
            Origin::parse("https://[::1]:9").unwrap().url(),
            "https://[::1]:9"
        );
        for bad in [
            "http://x.example.invalid",
            "https://",
            "https://x/a",
            "https://x?token=1",
            "https://u@x",
            "https://x:0",
            "https://x:notaport",
            "x.example.invalid",
            "wss://x",
        ] {
            assert!(Origin::parse(bad).is_err(), "{bad}");
        }
    }
}
