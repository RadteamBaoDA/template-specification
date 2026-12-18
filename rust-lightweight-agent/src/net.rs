//! One HTTP connector (D-70): proxy decision, `CONNECT` tunnel, TLS, and a keep-alive pool.
//! Used by the provider and MCP HTTP clients; `web_fetch` reuses `Connector::connect` with a
//! pre-checked address.

use std::net::{IpAddr, SocketAddr};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use base64::prelude::*;
use rustls::{ClientConfig, RootCertStore, pki_types::ServerName};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, BufReader};
use tokio::net::{TcpStream, ToSocketAddrs};
use tokio_rustls::TlsConnector;
use tokio_tungstenite::tungstenite::http::Uri;

pub trait Io: AsyncRead + AsyncWrite + Unpin + Send {}
impl<T: AsyncRead + AsyncWrite + Unpin + Send> Io for T {}
pub type Stream = Box<dyn Io>;

/// `(retryable, message)`; messages carry no proxy credentials.
pub type NetError = (bool, String);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Target {
    pub tls: bool,
    pub host: String,
    pub port: u16,
}

/// Proxy settings. Each entry is `(variable name, URL)`; the name is only used in errors.
/// Credentials live in the URL, so `Debug` is redacted.
#[derive(Clone, Default)]
pub struct ProxyConfig {
    pub http: Option<(String, String)>,
    pub https: Option<(String, String)>,
    /// Comma list of host suffixes (leading `.` optional), exact IP literals, or `*`.
    pub no_proxy: String,
}

impl std::fmt::Debug for ProxyConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "ProxyConfig {{ http: {}, https: {}, no_proxy: {:?} }}",
            self.http.is_some(),
            self.https.is_some(),
            self.no_proxy
        )
    }
}

struct Proxy {
    host: String,
    port: u16,
    auth: Option<String>,
}

fn env_var(names: &[&str]) -> Option<(String, String)> {
    names.iter().find_map(|n| {
        std::env::var(n)
            .ok()
            .filter(|v| !v.trim().is_empty())
            .map(|v| ((*n).to_owned(), v))
    })
}

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let hex = (b[i] == b'%' && i + 2 < b.len())
            .then(|| {
                s.get(i + 1..i + 3)
                    .and_then(|h| u8::from_str_radix(h, 16).ok())
            })
            .flatten();
        match hex {
            Some(v) => {
                out.push(v);
                i += 3;
            }
            None => {
                out.push(b[i]);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

impl ProxyConfig {
    /// Lowercase names win over uppercase; `ALL_PROXY` is the fallback for both schemes.
    /// Loopback hosts always bypass the proxy.
    pub fn from_env() -> Self {
        Self {
            http: env_var(&["http_proxy", "HTTP_PROXY", "all_proxy", "ALL_PROXY"]),
            https: env_var(&["https_proxy", "HTTPS_PROXY", "all_proxy", "ALL_PROXY"]),
            no_proxy: env_var(&["no_proxy", "NO_PROXY"])
                .map(|(_, v)| v)
                .unwrap_or_default(),
        }
    }

    fn bypass(&self, host: &str) -> bool {
        let host = host.trim_matches(['[', ']']).to_ascii_lowercase();
        if host == "localhost" || host.parse::<IpAddr>().is_ok_and(|ip| ip.is_loopback()) {
            return true;
        }
        self.no_proxy.split(',').any(|e| {
            let mut e = e.trim().to_ascii_lowercase();
            if e == "*" {
                return true;
            }
            if let Some((h, p)) = e.rsplit_once(':')
                && !h.contains(':')
                && p.bytes().all(|c| c.is_ascii_digit())
            {
                e = h.to_owned();
            }
            let e = e.trim_start_matches("*.").trim_start_matches('.');
            !e.is_empty() && (host == e || host.ends_with(&format!(".{e}")))
        })
    }

    fn proxy_for(&self, t: &Target) -> Result<Option<Proxy>, String> {
        let entry = if t.tls { &self.https } else { &self.http };
        let Some((var, raw)) = entry else {
            return Ok(None);
        };
        if self.bypass(&t.host) {
            return Ok(None);
        }
        let raw = raw.trim();
        let url = if raw.contains("://") {
            raw.to_owned()
        } else {
            format!("http://{raw}")
        };
        let uri: Uri = url
            .parse()
            .map_err(|_| format!("Invalid proxy URL in {var}"))?;
        if uri.scheme_str() != Some("http") {
            return Err(format!(
                "Unsupported proxy URL in {var}: only http:// proxies are supported"
            ));
        }
        let host = uri
            .host()
            .ok_or_else(|| format!("Proxy URL in {var} has no host"))?
            .to_owned();
        let auth = uri
            .authority()
            .and_then(|a| a.as_str().rsplit_once('@'))
            .map(|(u, _)| BASE64_STANDARD.encode(percent_decode(u)));
        Ok(Some(Proxy {
            host,
            port: uri.port_u16().unwrap_or(80),
            auth,
        }))
    }
}

#[derive(Clone, Debug, Default)]
pub struct Connector {
    pub proxy: ProxyConfig,
    pub ca_file: Option<PathBuf>,
    /// Bounds each of TCP connect, proxy CONNECT reply, and TLS handshake.
    pub timeout: Duration,
}

impl Connector {
    /// Pool key: scheme + host + port + proxy endpoint (never credentials).
    pub fn pool_key(&self, t: &Target) -> String {
        let via = match self.proxy.proxy_for(t) {
            Ok(Some(p)) => format!("{}:{}", p.host, p.port),
            _ => String::new(),
        };
        // A tokio socket only gets wakeups from the runtime that created it (each WSS turn
        // runs its own runtime), so pooled connections never cross runtimes.
        let rt = tokio::runtime::Handle::try_current()
            .map(|h| h.id().to_string())
            .unwrap_or_default();
        format!(
            "{}://{}:{}|{via}|{}|rt{rt}",
            if t.tls { "https" } else { "http" },
            t.host,
            t.port,
            self.ca_file
                .as_ref()
                .map(|p| p.display().to_string())
                .unwrap_or_default()
        )
    }

    /// Connects to `t`. With `addr` (already resolved and checked by the caller) the socket goes
    /// to that address while `t.host` is still used for SNI; through a proxy `addr` is ignored
    /// and the tunnel is `CONNECT host:port`.
    pub async fn connect(&self, t: &Target, addr: Option<SocketAddr>) -> Result<Stream, NetError> {
        let proxy = self.proxy.proxy_for(t).map_err(|e| (false, e))?;
        let tcp = match (&proxy, addr) {
            (Some(p), _) => {
                let mut s = self.tcp((p.host.as_str(), p.port)).await?;
                self.tunnel(&mut s, t, p).await?;
                s
            }
            (None, Some(a)) => self.tcp(a).await?,
            (None, None) => self.tcp((t.host.as_str(), t.port)).await?,
        };
        if !t.tls {
            return Ok(Box::new(tcp));
        }
        let tls = self.tls_connector()?;
        let name = ServerName::try_from(t.host.clone())
            .map_err(|_| (false, format!("Invalid TLS server name {}", t.host)))?;
        let tls = tokio::time::timeout(self.timeout, tls.connect(name, tcp))
            .await
            .map_err(|_| (true, "TLS handshake timed out".to_owned()))?
            .map_err(|e| (true, format!("TLS error: {e}")))?;
        Ok(Box::new(tls))
    }

    async fn tcp(&self, a: impl ToSocketAddrs) -> Result<TcpStream, NetError> {
        tokio::time::timeout(self.timeout, TcpStream::connect(a))
            .await
            .map_err(|_| (true, "connect timed out".to_owned()))?
            .map_err(|e| (true, format!("connect error: {e}")))
    }

    async fn tunnel(&self, s: &mut TcpStream, t: &Target, p: &Proxy) -> Result<(), NetError> {
        // An IPv6 literal needs brackets in the authority (RFC 9110 / 3986).
        let host = if t.host.contains(':') && !t.host.starts_with('[') {
            format!("[{}]", t.host)
        } else {
            t.host.clone()
        };
        let mut req = format!(
            "CONNECT {0}:{1} HTTP/1.1\r\nHost: {0}:{1}\r\n",
            host, t.port
        );
        if let Some(a) = &p.auth {
            req.push_str(&format!("Proxy-Authorization: Basic {a}\r\n"));
        }
        req.push_str("\r\n");
        let io = async {
            s.write_all(req.as_bytes()).await?;
            // One byte at a time: the tunnel must not swallow bytes that belong to the target.
            let mut head = Vec::new();
            let mut b = [0u8; 1];
            while !head.ends_with(b"\r\n\r\n") && head.len() < 8192 {
                if s.read(&mut b).await? == 0 {
                    return Err(std::io::Error::other("proxy closed the connection"));
                }
                head.push(b[0]);
            }
            Ok(head)
        };
        let head = tokio::time::timeout(self.timeout, io)
            .await
            .map_err(|_| (true, "proxy CONNECT timed out".to_owned()))?
            .map_err(|e| (true, format!("proxy CONNECT error: {e}")))?;
        let head = String::from_utf8_lossy(&head);
        let code: u16 = head
            .split_whitespace()
            .nth(1)
            .and_then(|c| c.parse().ok())
            .unwrap_or(0);
        if (200..300).contains(&code) {
            Ok(())
        } else {
            Err((false, format!("proxy CONNECT refused: HTTP {code}")))
        }
    }

    #[allow(deprecated)]
    fn tls_connector(&self) -> Result<TlsConnector, NetError> {
        let mut roots = RootCertStore::empty();
        if let Some(ca) = &self.ca_file {
            for cert in crate::wss_stream::load_ca_certs(ca).map_err(|e| (false, e))? {
                roots.add(cert).map_err(|e| {
                    (
                        false,
                        format!("Invalid CA certificate in {}: {e}", ca.display()),
                    )
                })?;
            }
        } else {
            roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
        }
        let cfg =
            ClientConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
                .with_safe_default_protocol_versions()
                .map_err(|e| (false, e.to_string()))?
                .with_root_certificates(roots)
                .with_no_client_auth();
        Ok(TlsConnector::from(Arc::new(cfg)))
    }
}

pub type PooledConn = BufReader<Stream>;

const MAX_IDLE_PER_KEY: usize = 4;
const IDLE_LIMIT: Duration = Duration::from_secs(60);

static POOL: Mutex<Vec<(String, Instant, PooledConn)>> = Mutex::new(Vec::new());

/// Most recently used idle connection for `key`; expired ones are dropped.
pub fn pool_take(key: &str) -> Option<PooledConn> {
    let mut pool = POOL.lock().ok()?;
    pool.retain(|(_, at, _)| at.elapsed() < IDLE_LIMIT);
    let i = pool.iter().rposition(|(k, _, _)| k == key)?;
    Some(pool.remove(i).2)
}

/// Caller guarantees the response was read to its exact end and the read buffer is empty.
pub fn pool_put(key: String, conn: PooledConn) {
    if !conn.buffer().is_empty() {
        return;
    }
    let Ok(mut pool) = POOL.lock() else { return };
    pool.retain(|(_, at, _)| at.elapsed() < IDLE_LIMIT);
    if pool.iter().filter(|(k, _, _)| *k == key).count() >= MAX_IDLE_PER_KEY
        && let Some(i) = pool.iter().position(|(k, _, _)| *k == key)
    {
        pool.remove(i);
    }
    pool.push((key, Instant::now(), conn));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(tls: bool, host: &str) -> Target {
        Target {
            tls,
            host: host.into(),
            port: 80,
        }
    }

    #[test]
    fn no_proxy_rules() {
        let c = ProxyConfig {
            http: Some(("HTTP_PROXY".into(), "http://p:3128".into())),
            no_proxy: "example.com, .corp.io:8080,10.1.2.3".into(),
            ..Default::default()
        };
        assert!(c.proxy_for(&t(false, "api.example.com")).unwrap().is_none());
        assert!(c.proxy_for(&t(false, "example.com")).unwrap().is_none());
        assert!(c.proxy_for(&t(false, "x.corp.io")).unwrap().is_none());
        assert!(c.proxy_for(&t(false, "10.1.2.3")).unwrap().is_none());
        assert!(c.proxy_for(&t(false, "127.0.0.1")).unwrap().is_none());
        assert!(c.proxy_for(&t(false, "notexample.com")).unwrap().is_some());
        assert!(c.proxy_for(&t(true, "other.com")).unwrap().is_none());
    }

    #[test]
    fn proxy_url_parsing() {
        let mk = |u: &str| ProxyConfig {
            http: Some(("HTTP_PROXY".into(), u.into())),
            ..Default::default()
        };
        let p = mk("http://us%40r:p%3Aw@h:8080/")
            .proxy_for(&t(false, "a.com"))
            .unwrap()
            .unwrap();
        assert_eq!((p.host.as_str(), p.port), ("h", 8080));
        assert_eq!(p.auth.unwrap(), BASE64_STANDARD.encode("us@r:p:w"));
        let err = mk("socks5://h:1")
            .proxy_for(&t(false, "a.com"))
            .err()
            .unwrap();
        assert!(
            err.contains("HTTP_PROXY") && !err.contains("socks5"),
            "{err}"
        );
    }
}
