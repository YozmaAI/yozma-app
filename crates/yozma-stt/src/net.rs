//! Where TLS comes from. On Windows and macOS it is the system's own, through `native-tls`.
//! Android has no system TLS that Rust can reach without going through Java, so there it is
//! rustls with ring and Mozilla's root list, set up once here. Every HTTP client and socket in
//! the app comes from this module, so the choice is made in one place.

use tokio::net::TcpStream;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::handshake::client::Response;
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream};

/// A client for the backend and the providers.
pub fn http_client() -> reqwest::Client {
    #[cfg(target_os = "android")]
    {
        reqwest::Client::builder()
            .tls_backend_preconfigured(android::tls().as_ref().clone())
            .build()
            .expect("a preconfigured rustls client always builds")
    }
    #[cfg(not(target_os = "android"))]
    {
        reqwest::Client::new()
    }
}

/// Opens a WebSocket, with TLS for `wss://`.
pub async fn connect_socket<R>(
    request: R,
) -> Result<(WebSocketStream<MaybeTlsStream<TcpStream>>, Response), tokio_tungstenite::tungstenite::Error>
where
    R: IntoClientRequest + Unpin,
{
    #[cfg(target_os = "android")]
    {
        let connector = tokio_tungstenite::Connector::Rustls(android::tls());
        tokio_tungstenite::connect_async_tls_with_config(request, None, false, Some(connector)).await
    }
    #[cfg(not(target_os = "android"))]
    {
        tokio_tungstenite::connect_async(request).await
    }
}

#[cfg(target_os = "android")]
mod android {
    use std::sync::{Arc, OnceLock};

    pub(super) fn tls() -> Arc<rustls::ClientConfig> {
        static CONFIG: OnceLock<Arc<rustls::ClientConfig>> = OnceLock::new();
        CONFIG
            .get_or_init(|| {
                let roots = rustls::RootCertStore { roots: webpki_roots::TLS_SERVER_ROOTS.to_vec() };
                let provider = Arc::new(rustls::crypto::ring::default_provider());
                let config = rustls::ClientConfig::builder_with_provider(provider)
                    .with_safe_default_protocol_versions()
                    .expect("ring supports the default protocol versions")
                    .with_root_certificates(roots)
                    .with_no_client_auth();
                Arc::new(config)
            })
            .clone()
    }
}
