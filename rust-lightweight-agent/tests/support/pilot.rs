use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use rust_lightweight_agent::wire::Fault;
use rustls::{ClientConfig, RootCertStore, pki_types::CertificateDer, pki_types::ServerName};
use serde::Deserialize;
use serde_json::json;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::time::{Instant, sleep};
use tokio_rustls::TlsConnector;

const REQUEST_TIMEOUT: Duration = Duration::from_secs(30);
const POLL_INTERVAL: Duration = Duration::from_secs(2);
const PILOT_TIMEOUT: Duration = Duration::from_secs(300);

#[derive(Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Report {
    pub pages_accepted: u64,
    pub stale_writes: u64,
    pub orphans_after_reconciliation: u64,
    pub run_id: String,
    pub usage_records: u64,
    pub host_reports: u64,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RunAdmission {
    run_id: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RunSnapshot {
    state: String,
    #[serde(default)]
    report: Option<Report>,
}

struct StagingConfig {
    host: String,
    port: u16,
    base_path: String,
    token: String,
    workspace_id: String,
    image_digest: String,
    ca_file: Option<PathBuf>,
}

impl StagingConfig {
    fn from_env() -> Result<Self, Fault> {
        let raw_url = env_nonempty("PILOT_BE_URL")?;
        let uri: tokio_tungstenite::tungstenite::http::Uri =
            raw_url.parse().map_err(|_| Fault::Denied)?;
        if uri.scheme_str() != Some("https") {
            return Err(Fault::Denied);
        }
        let host = uri.host().ok_or(Fault::Denied)?.to_owned();
        let port = uri.port_u16().unwrap_or(443);
        let base_path = uri.path().trim_end_matches('/').to_owned();

        let token = env_nonempty("PILOT_BEARER_TOKEN")?;
        let workspace_id = env_nonempty("PILOT_WORKSPACE_ID")?;
        let image_digest = env_nonempty("PILOT_IMAGE_DIGEST")?;
        if !image_digest.starts_with("sha256:") || image_digest.len() != 71 {
            return Err(Fault::Denied);
        }
        let ca_file = std::env::var("PILOT_CA_FILE")
            .ok()
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty())
            .map(PathBuf::from);

        Ok(Self {
            host,
            port,
            base_path,
            token,
            workspace_id,
            image_digest,
            ca_file,
        })
    }
}

fn env_nonempty(name: &str) -> Result<String, Fault> {
    let val = std::env::var(name).map_err(|_| Fault::Denied)?;
    let trimmed = val.trim().to_owned();
    if trimmed.is_empty() {
        return Err(Fault::Denied);
    }
    Ok(trimmed)
}

pub fn pilot(scenario: &str) -> Result<Report, Fault> {
    if scenario.trim().is_empty() {
        return Err(Fault::Invalid);
    }
    let config = StagingConfig::from_env()?;
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|_| Fault::Transport)?;
    rt.block_on(run_pilot(config, scenario))
}

async fn run_pilot(config: StagingConfig, scenario: &str) -> Result<Report, Fault> {
    let tls = build_tls(&config.ca_file)?;
    let body = json!({
        "execution": {
            "mode": "agentic",
            "task": "wiki",
            "scenario": scenario,
            "imageDigest": config.image_digest,
        }
    })
    .to_string();

    let idempotency = format!("pilot-{scenario}-{}", config.workspace_id);
    let post_path = format!(
        "{}/api/workspaces/{}/runs",
        config.base_path, config.workspace_id
    );
    let admission_raw = https_request(
        &config,
        &tls,
        "POST",
        &post_path,
        Some(&idempotency),
        Some(&body),
    )
    .await?;

    let admission: RunAdmission =
        serde_json::from_slice(&admission_raw).map_err(|_| Fault::Invalid)?;
    if admission.run_id.is_empty() {
        return Err(Fault::Invalid);
    }

    let report_path = format!("{}/api/runs/{}/report", config.base_path, admission.run_id);
    let deadline = Instant::now() + PILOT_TIMEOUT;
    loop {
        let raw = https_request(&config, &tls, "GET", &report_path, None, None).await?;
        let snapshot: RunSnapshot = serde_json::from_slice(&raw).map_err(|_| Fault::Invalid)?;
        match snapshot.state.as_str() {
            "succeeded" | "completed" => {
                let report = snapshot.report.ok_or(Fault::Invalid)?;
                if report.run_id != admission.run_id
                    || report.usage_records == 0
                    || report.host_reports == 0
                {
                    return Err(Fault::Invalid);
                }
                return Ok(report);
            }
            "failed" | "cancelled" => return Err(Fault::Protocol),
            _ => {
                if Instant::now() >= deadline {
                    return Err(Fault::Stale);
                }
                sleep(POLL_INTERVAL).await;
            }
        }
    }
}

#[allow(deprecated)]
fn build_tls(ca_file: &Option<PathBuf>) -> Result<Arc<ClientConfig>, Fault> {
    use rustls::crypto::ring::default_provider;
    let mut roots = RootCertStore::empty();
    if let Some(path) = ca_file {
        let raw = std::fs::read(path).map_err(|_| Fault::Denied)?;
        roots
            .add(CertificateDer::from(raw))
            .map_err(|_| Fault::Denied)?;
    } else {
        return Err(Fault::Denied);
    }
    let cfg = ClientConfig::builder_with_provider(Arc::new(default_provider()))
        .with_safe_default_protocol_versions()
        .map_err(|_| Fault::Denied)?
        .with_root_certificates(roots)
        .with_no_client_auth();
    Ok(Arc::new(cfg))
}

async fn https_request(
    config: &StagingConfig,
    tls: &Arc<ClientConfig>,
    method: &str,
    path: &str,
    idempotency_key: Option<&str>,
    body: Option<&str>,
) -> Result<Vec<u8>, Fault> {
    let tcp = tokio::time::timeout(
        REQUEST_TIMEOUT,
        TcpStream::connect((config.host.as_str(), config.port)),
    )
    .await
    .map_err(|_| Fault::Transport)?
    .map_err(|_| Fault::Transport)?;

    let server_name = ServerName::try_from(config.host.clone()).map_err(|_| Fault::Denied)?;
    let connector = TlsConnector::from(tls.clone());
    let mut stream = tokio::time::timeout(REQUEST_TIMEOUT, connector.connect(server_name, tcp))
        .await
        .map_err(|_| Fault::Transport)?
        .map_err(|_| Fault::Denied)?;

    let mut req = format!(
        "{method} {path} HTTP/1.1\r\nHost: {}\r\nAuthorization: Bearer {}\r\nAccept: application/json\r\nConnection: close\r\n",
        config.host, config.token
    );
    if let Some(key) = idempotency_key {
        req.push_str(&format!("Idempotency-Key: {key}\r\n"));
    }
    if let Some(payload) = body {
        req.push_str("Content-Type: application/json\r\n");
        req.push_str(&format!(
            "Content-Length: {}\r\n\r\n{}",
            payload.len(),
            payload
        ));
    } else {
        req.push_str("\r\n");
    }

    tokio::time::timeout(REQUEST_TIMEOUT, stream.write_all(req.as_bytes()))
        .await
        .map_err(|_| Fault::Transport)?
        .map_err(|_| Fault::Transport)?;

    let mut response = Vec::new();
    tokio::time::timeout(REQUEST_TIMEOUT, stream.read_to_end(&mut response))
        .await
        .map_err(|_| Fault::Transport)?
        .map_err(|_| Fault::Transport)?;

    let split = response
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .ok_or(Fault::Protocol)?;
    let head = std::str::from_utf8(&response[..split]).map_err(|_| Fault::Protocol)?;
    let status: u16 = head
        .lines()
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .and_then(|code| code.parse().ok())
        .ok_or(Fault::Protocol)?;
    match status {
        200 | 202 => Ok(response[split + 4..].to_vec()),
        401 | 403 => Err(Fault::Denied),
        _ => Err(Fault::Protocol),
    }
}
