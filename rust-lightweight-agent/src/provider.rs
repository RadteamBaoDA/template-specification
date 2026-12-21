//! Streaming LLM provider abstraction, OpenAI Chat Completions & Anthropic Messages SSE clients.

use std::collections::BTreeMap;
use std::num::NonZeroUsize;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use tokio::io::{AsyncBufRead, AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio_tungstenite::tungstenite::http::Uri;
use tokio_util::sync::CancellationToken;

use crate::agent::events::{EventStream, event_stream};
use crate::agent::types::{Block, Fields, Message, StopReason, ToolCall, UserContent};
use crate::net::Stream;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum CacheRetention {
    None,
    #[default]
    Short,
    Long,
}

impl CacheRetention {
    pub fn parse_str(raw: &str) -> Result<Self, String> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "none" | "off" | "false" => Ok(Self::None),
            "short" | "ephemeral" | "5m" => Ok(Self::Short),
            "long" | "1h" => Ok(Self::Long),
            other => Err(format!(
                "Unsupported cache retention {other:?} (expected none, short, or long)"
            )),
        }
    }
}

fn cache_control_value(retention: CacheRetention) -> Option<Value> {
    match retention {
        CacheRetention::None => None,
        CacheRetention::Short => Some(json!({ "type": "ephemeral" })),
        CacheRetention::Long => Some(json!({ "type": "ephemeral", "ttl": "1h" })),
    }
}

#[derive(Clone, Copy, Debug, Default)]
struct CostRates {
    input: f64,
    output: f64,
    cache_read: f64,
    cache_write: f64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ApiProtocol {
    #[default]
    OpenaiCompletions,
    AnthropicMessages,
}

impl ApiProtocol {
    pub fn parse_str(raw: &str) -> Result<Self, String> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "openai" | "openai-completions" | "chat-completions" => Ok(Self::OpenaiCompletions),
            "anthropic" | "anthropic-messages" | "claude" => Ok(Self::AnthropicMessages),
            other => Err(format!(
                "Unsupported API protocol {other:?} (expected openai-completions or anthropic-messages)"
            )),
        }
    }
}

fn default_context_window() -> u64 {
    128_000
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelSpec {
    pub id: String,
    pub name: String,
    pub provider: String,
    #[serde(default)]
    pub base_url: Option<String>,
    #[serde(default)]
    pub api_key_env: Option<String>,
    #[serde(default)]
    pub api_protocol: ApiProtocol,
    #[serde(default = "default_context_window")]
    pub context_window: u64,
    #[serde(default)]
    pub max_tokens: Option<u32>,
    #[serde(default)]
    pub reasoning: bool,
    #[serde(default)]
    pub cost_input_per_m: f64,
    #[serde(default)]
    pub cost_output_per_m: f64,
    #[serde(default)]
    pub cost_cache_read_per_m: f64,
    #[serde(default)]
    pub cost_cache_write_per_m: f64,
    #[serde(default)]
    pub cache_retention: Option<CacheRetention>,
}

/// True when a provider error message says the prompt exceeded the context window (D-24).
pub fn is_context_overflow(err: &str) -> bool {
    const PHRASES: [&str; 6] = [
        "context_length_exceeded",
        "maximum context length",
        "context window",
        "prompt is too long",
        "too many tokens",
        "input is too long",
    ];
    let err = err.to_lowercase();
    PHRASES.iter().any(|p| err.contains(p))
}

#[derive(Clone, Debug)]
pub struct ProviderRequest {
    pub model: String,
    pub messages: Vec<Message>,
    pub tools: Vec<Value>,
    pub thinking_level: String,
}

pub trait ModelProvider: Send {
    /// Only providers supporting independent concurrent streams opt in.
    fn fork(&self) -> Option<Self>
    where
        Self: Sized,
    {
        None
    }
    fn stream(
        &mut self,
        request: ProviderRequest,
        cancel: CancellationToken,
    ) -> impl std::future::Future<Output = Result<EventStream<Value, Message>, String>> + Send;

    fn set_model(&mut self, _spec: &ModelSpec) -> Result<(), String> {
        Ok(())
    }

    fn available_models(&self) -> Vec<ModelSpec> {
        Vec::new()
    }

    /// The spec requests are sent with right now (also when its id is not in the catalog).
    fn active_model(&self) -> Option<ModelSpec> {
        None
    }

    fn set_auto_retry(&mut self, _enabled: bool) {}

    /// Optional pre-attempt budget reservation hook checked before dispatching each
    /// HTTP attempt (including retries). Default is a no-op for backward compatibility.
    fn set_attempt_reserve_hook(&mut self, _hook: Option<AttemptReserveHook>) {}
}

/// Optional pre-attempt reservation hook invoked before dispatching each HTTP request
/// (initial attempt `0` and retries `1..`). Returning `Err` aborts dispatch immediately
/// so unfunded retries are never sent on the wire.
type TransactionalReservation = Arc<dyn Fn(u64, usize, &str) -> Result<(), String> + Send + Sync>;
type AttemptCompletion = Arc<dyn Fn(u64, usize, Option<(f64, bool)>) + Send + Sync>;

#[derive(Clone)]
pub struct AttemptReserveHook {
    reserve: TransactionalReservation,
    complete: Option<AttemptCompletion>,
    next_request_id: Arc<AtomicU64>,
}

impl AttemptReserveHook {
    pub fn new<F>(f: F) -> Self
    where
        F: Fn(usize) -> Result<(), String> + Send + Sync + 'static,
    {
        Self {
            reserve: Arc::new(move |_request_id, attempt, _model| f(attempt)),
            complete: None,
            next_request_id: Arc::new(AtomicU64::new(1)),
        }
    }

    pub fn with_transactional_completion<R, C>(reserve: R, complete: C) -> Self
    where
        R: Fn(u64, usize, &str) -> Result<(), String> + Send + Sync + 'static,
        C: Fn(u64, usize, Option<(f64, bool)>) + Send + Sync + 'static,
    {
        Self {
            reserve: Arc::new(reserve),
            complete: Some(Arc::new(complete)),
            next_request_id: Arc::new(AtomicU64::new(1)),
        }
    }

    fn new_request_id(&self) -> u64 {
        self.next_request_id.fetch_add(1, Ordering::Relaxed)
    }

    /// Check a reservation using the legacy attempt-only interface.
    pub fn check(&self, attempt: usize) -> Result<(), String> {
        self.check_attempt(0, attempt, "")
    }

    fn check_attempt(&self, request_id: u64, attempt: usize, model: &str) -> Result<(), String> {
        (self.reserve)(request_id, attempt, model)
    }

    fn complete(&self, request_id: u64, attempt: usize, usage: Option<(f64, bool)>) {
        if let Some(complete) = &self.complete {
            complete(request_id, attempt, usage);
        }
    }
}

impl std::fmt::Debug for AttemptReserveHook {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("AttemptReserveHook(..)")
    }
}

fn env_secs(name: &str) -> Result<Option<Duration>, String> {
    match std::env::var(name) {
        Ok(raw) if !raw.trim().is_empty() => raw
            .trim()
            .parse::<u64>()
            .map(|n| Some(Duration::from_secs(n.max(1))))
            .map_err(|_| format!("Invalid {name} {raw:?}")),
        _ => Ok(None),
    }
}

#[derive(Clone, Debug)]
pub struct OpenAiCompatibleConfig {
    pub base_url: String,
    pub api_key: Option<String>,
    pub model: String,
    pub provider_name: String,
    pub api_protocol: ApiProtocol,
    pub temperature: Option<f32>,
    pub max_tokens: Option<u32>,
    pub context_window: u64,
    pub ca_file: Option<PathBuf>,
    /// Bounds the wait for the response status line and headers (and request write).
    pub timeout: Duration,
    /// TCP connect + TLS handshake bound.
    pub connect_timeout: Duration,
    /// Max gap between body reads of a streaming response.
    pub stream_idle_timeout: Duration,
    pub extra_headers: BTreeMap<String, String>,
    pub max_retries: usize,
    pub auto_retry: bool,
    pub cost_input_per_m: f64,
    pub cost_output_per_m: f64,
    pub cost_cache_read_per_m: f64,
    pub cost_cache_write_per_m: f64,
    pub cache_retention: CacheRetention,
    pub available_models: Vec<ModelSpec>,
    pub proxy: crate::net::ProxyConfig,
}

impl OpenAiCompatibleConfig {
    pub fn new(base_url: impl Into<String>, model: impl Into<String>) -> Self {
        Self {
            base_url: base_url.into(),
            api_key: None,
            model: model.into(),
            provider_name: "openai-compatible".into(),
            api_protocol: ApiProtocol::OpenaiCompletions,
            temperature: None,
            max_tokens: None,
            context_window: default_context_window(),
            ca_file: None,
            timeout: Duration::from_secs(120),
            connect_timeout: Duration::from_secs(15),
            stream_idle_timeout: Duration::from_secs(300),
            extra_headers: BTreeMap::new(),
            max_retries: 3,
            auto_retry: true,
            cost_input_per_m: 0.0,
            cost_output_per_m: 0.0,
            cost_cache_read_per_m: 0.0,
            cost_cache_write_per_m: 0.0,
            cache_retention: CacheRetention::Short,
            available_models: Vec::new(),
            proxy: crate::net::ProxyConfig::from_env(),
        }
    }

    /// Apply `AGENT_CONNECT_TIMEOUT_SECS` / `AGENT_STREAM_IDLE_TIMEOUT_SECS` overrides.
    pub fn apply_timeout_env(&mut self) -> Result<(), String> {
        if let Some(d) = env_secs("AGENT_CONNECT_TIMEOUT_SECS")? {
            self.connect_timeout = d;
        }
        if let Some(d) = env_secs("AGENT_STREAM_IDLE_TIMEOUT_SECS")? {
            self.stream_idle_timeout = d;
        }
        Ok(())
    }

    /// `AGENT_TIMEOUT_SECS` plus the connect/idle overrides (for callers without CLI flags).
    pub fn apply_all_timeout_env(&mut self) -> Result<(), String> {
        if let Some(d) = env_secs("AGENT_TIMEOUT_SECS")? {
            self.timeout = d;
        }
        self.apply_timeout_env()
    }

    pub fn from_env() -> Result<Self, String> {
        let base_url = std::env::var("OPENAI_BASE_URL")
            .ok()
            .or_else(|| std::env::var("AGENT_API_URL").ok())
            .filter(|s| !s.trim().is_empty())
            .ok_or_else(|| "Missing OPENAI_BASE_URL / AGENT_API_URL".to_owned())?;
        let model = std::env::var("AGENT_MODEL")
            .ok()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| "default".into());
        let mut cfg = Self::new(base_url, model);

        let api_key_env = std::env::var("AGENT_API_KEY_ENV")
            .ok()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| "OPENAI_API_KEY".into());
        cfg.api_key = std::env::var(&api_key_env)
            .ok()
            .filter(|s| !s.trim().is_empty());

        if let Ok(p) = std::env::var("AGENT_PROVIDER")
            && !p.trim().is_empty()
        {
            cfg.provider_name = p.trim().to_owned();
        }
        if let Ok(proto) = std::env::var("AGENT_API_PROTOCOL")
            && !proto.trim().is_empty()
        {
            cfg.api_protocol = ApiProtocol::parse_str(&proto)?;
        }
        if let Ok(temp) = std::env::var("AGENT_TEMPERATURE")
            && !temp.trim().is_empty()
        {
            cfg.temperature = Some(
                temp.trim()
                    .parse::<f32>()
                    .map_err(|_| format!("Invalid AGENT_TEMPERATURE {temp:?}"))?,
            );
        }
        if let Ok(mt) = std::env::var("AGENT_MAX_TOKENS")
            && !mt.trim().is_empty()
        {
            cfg.max_tokens = Some(
                mt.trim()
                    .parse::<u32>()
                    .map_err(|_| format!("Invalid AGENT_MAX_TOKENS {mt:?}"))?,
            );
        }
        if let Ok(cw) = std::env::var("AGENT_CONTEXT_WINDOW")
            && !cw.trim().is_empty()
        {
            cfg.context_window = cw
                .trim()
                .parse::<u64>()
                .map_err(|_| format!("Invalid AGENT_CONTEXT_WINDOW {cw:?}"))?;
        }
        cfg.apply_all_timeout_env()?;
        if let Ok(retries) = std::env::var("AGENT_MAX_RETRIES")
            && !retries.trim().is_empty()
        {
            cfg.max_retries = retries
                .trim()
                .parse::<usize>()
                .map_err(|_| format!("Invalid AGENT_MAX_RETRIES {retries:?}"))?;
        }
        if let Ok(ar) = std::env::var("AGENT_AUTO_RETRY")
            && !ar.trim().is_empty()
        {
            cfg.auto_retry = !matches!(
                ar.trim().to_ascii_lowercase().as_str(),
                "0" | "false" | "no" | "off"
            );
        }
        if let Ok(raw_headers) = std::env::var("AGENT_EXTRA_HEADERS")
            && !raw_headers.trim().is_empty()
        {
            let parsed: BTreeMap<String, String> = serde_json::from_str(&raw_headers)
                .map_err(|err| format!("Invalid AGENT_EXTRA_HEADERS JSON: {err}"))?;
            cfg.extra_headers = parsed;
        }
        if let Ok(raw_models) = std::env::var("AGENT_MODELS_JSON")
            && !raw_models.trim().is_empty()
        {
            cfg.available_models = parse_models_json_or_file(&raw_models)?;
        }
        if let Ok(cr) = std::env::var("AGENT_CACHE_RETENTION")
            && !cr.trim().is_empty()
        {
            cfg.cache_retention = CacheRetention::parse_str(&cr)?;
        }
        Ok(cfg)
    }

    pub fn active_model_spec(&self) -> ModelSpec {
        ModelSpec {
            id: self.model.clone(),
            name: self.model.clone(),
            provider: self.provider_name.clone(),
            base_url: Some(self.base_url.clone()),
            api_key_env: None,
            api_protocol: self.api_protocol,
            context_window: self.context_window,
            max_tokens: self.max_tokens,
            reasoning: false,
            cost_input_per_m: self.cost_input_per_m,
            cost_output_per_m: self.cost_output_per_m,
            cost_cache_read_per_m: self.cost_cache_read_per_m,
            cost_cache_write_per_m: self.cost_cache_write_per_m,
            cache_retention: Some(self.cache_retention),
        }
    }
}

pub fn parse_models_json_or_file(raw: &str) -> Result<Vec<ModelSpec>, String> {
    let trimmed = raw.trim();
    let content = if trimmed.starts_with('[') {
        trimmed.to_owned()
    } else {
        std::fs::read_to_string(trimmed)
            .map_err(|err| format!("Failed to read models JSON {trimmed:?}: {err}"))?
    };
    serde_json::from_str::<Vec<ModelSpec>>(&content)
        .map_err(|err| format!("Invalid models JSON array: {err}"))
}

#[derive(Clone, Debug)]
pub struct OpenAiCompatibleProvider {
    config: OpenAiCompatibleConfig,
    attempt_reserve_hook: Option<AttemptReserveHook>,
}

impl OpenAiCompatibleProvider {
    pub fn new(config: OpenAiCompatibleConfig) -> Self {
        Self {
            config,
            attempt_reserve_hook: None,
        }
    }

    pub fn with_attempt_reserve_hook(mut self, hook: AttemptReserveHook) -> Self {
        self.attempt_reserve_hook = Some(hook);
        self
    }

    pub fn config(&self) -> &OpenAiCompatibleConfig {
        &self.config
    }
}

impl ModelProvider for OpenAiCompatibleProvider {
    fn fork(&self) -> Option<Self> {
        Some(self.clone())
    }
    async fn stream(
        &mut self,
        request: ProviderRequest,
        cancel: CancellationToken,
    ) -> Result<EventStream<Value, Message>, String> {
        let model = if request.model.is_empty() {
            self.config.model.clone()
        } else {
            request.model.clone()
        };

        let protocol = self.config.api_protocol;
        let (endpoint, body) = match protocol {
            ApiProtocol::OpenaiCompletions => {
                let endpoint = resolve_chat_endpoint(&self.config.base_url)?;
                let payload = build_openai_payload(
                    &model,
                    &request.messages,
                    &request.tools,
                    self.config.temperature,
                    self.config.max_tokens,
                    &request.thinking_level,
                );
                let body = serde_json::to_string(&payload).map_err(|e| e.to_string())?;
                (endpoint, body)
            }
            ApiProtocol::AnthropicMessages => {
                let endpoint = resolve_anthropic_endpoint(&self.config.base_url)?;
                let payload = build_anthropic_payload(
                    &model,
                    &request.messages,
                    &request.tools,
                    self.config.temperature,
                    self.config.max_tokens,
                    &request.thinking_level,
                    self.config.cache_retention,
                );
                let body = serde_json::to_string(&payload).map_err(|e| e.to_string())?;
                (endpoint, body)
            }
        };

        let attempt_reserve_hook = self.attempt_reserve_hook.clone();
        let request_id = attempt_reserve_hook
            .as_ref()
            .map(AttemptReserveHook::new_request_id)
            .unwrap_or(0);
        let (framing, pool_key, mut reader, successful_attempt) = open_sse_stream_with_retry(
            &endpoint,
            &self.config,
            protocol,
            &body,
            &cancel,
            attempt_reserve_hook.as_ref(),
            request_id,
            &model,
        )
        .await?;

        let selected_costs = self
            .config
            .available_models
            .iter()
            .find(|spec| spec.id == model);
        let cost_rates = selected_costs.map_or_else(
            || CostRates {
                input: self.config.cost_input_per_m,
                output: self.config.cost_output_per_m,
                cache_read: self.config.cost_cache_read_per_m,
                cache_write: self.config.cost_cache_write_per_m,
            },
            |spec| CostRates {
                input: spec.cost_input_per_m,
                output: spec.cost_output_per_m,
                cache_read: spec.cost_cache_read_per_m,
                cache_write: spec.cost_cache_write_per_m,
            },
        );
        let provider_name = self.config.provider_name.clone();
        let idle = self.config.stream_idle_timeout;
        let (mut tx, rx) = event_stream(NonZeroUsize::new(64).unwrap(), terminal_from_event);
        tokio::spawn(async move {
            let mut state = StreamAccumulator::new(
                &model,
                &provider_name,
                protocol,
                cost_rates,
                successful_attempt,
                attempt_reserve_hook.clone(),
                request_id,
            );
            match pump_sse_body(&mut reader, framing, &mut state, &mut tx, &cancel, idle).await {
                Ok(true) => {
                    if let Some(key) = pool_key {
                        crate::net::pool_put(key, reader);
                    }
                }
                Ok(false) => {}
                Err(err) => {
                    if let Some(hook) = &attempt_reserve_hook {
                        hook.complete(request_id, successful_attempt, None);
                    }
                    let stop = if cancel.is_cancelled() {
                        StopReason::Aborted
                    } else {
                        StopReason::Error
                    };
                    let err = if err == READ_TIMED_OUT {
                        format!("Provider stream idle for {}s", idle.as_secs())
                    } else {
                        err
                    };
                    // Keep the text and thinking streamed so far. ToolCall blocks are
                    // dropped by the harness (stream.rs) before storing, and turn.rs never
                    // executes tools for Error/Aborted, so partial tool calls cannot run.
                    let mut msg = state.partial_message(stop);
                    if let Message::Assistant { metadata, .. } = &mut msg {
                        metadata.insert("errorMessage".into(), Value::String(err));
                    }
                    let event = json!({
                        "type": "error",
                        "reason": if stop == StopReason::Aborted { "aborted" } else { "error" },
                        "error": msg,
                    });
                    let _ = tx.push(event).await;
                }
            }
        });

        Ok(rx)
    }

    fn set_model(&mut self, spec: &ModelSpec) -> Result<(), String> {
        if spec.id.trim().is_empty() {
            return Err("Model ID must not be empty".into());
        }
        self.config.model = spec.id.clone();
        if !spec.provider.trim().is_empty() {
            self.config.provider_name = spec.provider.clone();
        }
        self.config.api_protocol = spec.api_protocol;
        self.config.context_window = spec.context_window.max(1024);
        if spec.max_tokens.is_some() {
            self.config.max_tokens = spec.max_tokens;
        }
        self.config.cost_input_per_m = spec.cost_input_per_m;
        self.config.cost_output_per_m = spec.cost_output_per_m;
        self.config.cost_cache_read_per_m = spec.cost_cache_read_per_m;
        self.config.cost_cache_write_per_m = spec.cost_cache_write_per_m;
        if let Some(retention) = spec.cache_retention {
            self.config.cache_retention = retention;
        }
        if let Some(ref base_url) = spec.base_url
            && !base_url.trim().is_empty()
        {
            self.config.base_url = base_url.clone();
        }
        if let Some(ref key_env) = spec.api_key_env
            && !key_env.trim().is_empty()
        {
            self.config.api_key = std::env::var(key_env).ok().filter(|v| !v.trim().is_empty());
        }
        Ok(())
    }

    fn available_models(&self) -> Vec<ModelSpec> {
        if self.config.available_models.is_empty() {
            vec![self.config.active_model_spec()]
        } else {
            self.config.available_models.clone()
        }
    }

    fn active_model(&self) -> Option<ModelSpec> {
        Some(self.config.active_model_spec())
    }

    fn set_auto_retry(&mut self, enabled: bool) {
        self.config.auto_retry = enabled;
    }

    fn set_attempt_reserve_hook(&mut self, hook: Option<AttemptReserveHook>) {
        self.attempt_reserve_hook = hook;
    }
}

fn terminal_from_event(event: &Value) -> Option<Message> {
    match event["type"].as_str()? {
        "done" => serde_json::from_value(event["message"].clone()).ok(),
        "error" => serde_json::from_value(event["error"].clone()).ok(),
        _ => None,
    }
}

struct ParsedEndpoint {
    is_tls: bool,
    host: String,
    port: u16,
    path_and_query: String,
}

pub(crate) fn valid_chat_endpoint(url: &str) -> bool {
    resolve_chat_endpoint(url).is_ok_and(|e| !e.host.is_empty() && e.port != 0)
}

fn resolve_chat_endpoint(base_url: &str) -> Result<ParsedEndpoint, String> {
    resolve_endpoint_with_suffix(base_url, "/chat/completions", "/v1/chat/completions")
}

fn resolve_anthropic_endpoint(base_url: &str) -> Result<ParsedEndpoint, String> {
    resolve_endpoint_with_suffix(base_url, "/messages", "/v1/messages")
}

fn resolve_endpoint_with_suffix(
    base_url: &str,
    v1_suffix: &str,
    root_suffix: &str,
) -> Result<ParsedEndpoint, String> {
    let uri: Uri = base_url
        .trim()
        .parse()
        .map_err(|err| format!("Invalid provider base_url {base_url:?}: {err}"))?;
    let is_tls = match uri.scheme_str() {
        Some("https") => true,
        Some("http") => false,
        other => return Err(format!("Unsupported provider URL scheme: {other:?}")),
    };
    let host = uri
        .host()
        .ok_or_else(|| "Provider URL missing host".to_owned())?
        .to_owned();
    let port = uri.port_u16().unwrap_or(if is_tls { 443 } else { 80 });
    let raw_path = uri.path().trim_end_matches('/');
    let path = if raw_path.ends_with(v1_suffix) {
        raw_path.to_owned()
    } else if raw_path.ends_with("/v1") {
        format!("{raw_path}{v1_suffix}")
    } else if raw_path.is_empty() {
        root_suffix.to_owned()
    } else {
        format!("{raw_path}{root_suffix}")
    };
    let path_and_query = match uri.query() {
        Some(q) => format!("{path}?{q}"),
        None => path,
    };
    Ok(ParsedEndpoint {
        is_tls,
        host,
        port,
        path_and_query,
    })
}

/// How the response body ends; only `Chunked` and `Length` allow keep-alive reuse.
#[derive(Clone, Copy)]
enum Framing {
    Chunked,
    Length(u64),
    Eof,
}

/// Sentinel: a pooled connection turned out dead before any response byte; retry once fresh.
const STALE: &str = "\0stale-connection";

const MAX_RETRY_AFTER: Duration = Duration::from_secs(60);

/// `retry-after-ms` (millis) or `retry-after` (integer seconds). HTTP-dates are ignored (AR-3).
fn parse_retry_after(name: &str, value: &str) -> Option<Duration> {
    let n: u64 = value.trim().parse().ok()?;
    if name.eq_ignore_ascii_case("retry-after-ms") {
        Some(Duration::from_millis(n))
    } else if name.eq_ignore_ascii_case("retry-after") {
        Some(Duration::from_secs(n))
    } else {
        None
    }
}

async fn open_sse_stream_with_retry(
    endpoint: &ParsedEndpoint,
    config: &OpenAiCompatibleConfig,
    protocol: ApiProtocol,
    body: &str,
    cancel: &CancellationToken,
    reserve_hook: Option<&AttemptReserveHook>,
    request_id: u64,
    model: &str,
) -> Result<(Framing, Option<String>, BufReader<Stream>, usize), String> {
    let attempts = if config.auto_retry {
        config.max_retries.saturating_add(1)
    } else {
        1
    };

    let mut last_err = String::new();
    for attempt in 0..attempts {
        let mut hint = Duration::ZERO;
        if cancel.is_cancelled() {
            return Err("Operation aborted".into());
        }
        if let Some(hook) = reserve_hook {
            hook.check_attempt(request_id, attempt, model)?;
        }

        let attempt_res = try_open_once(endpoint, config, protocol, body, cancel).await;
        match attempt_res {
            Ok((status_code, framing, pool_key, retry_after, mut reader)) => {
                if (200..300).contains(&status_code) {
                    return Ok((framing, pool_key, reader, attempt));
                }
                let Some(err_body) = read_error_body(&mut reader, config.timeout, cancel).await
                else {
                    return Err("Operation aborted".into());
                };
                let err_msg = format!("Provider HTTP {status_code}: {}", err_body.trim());
                if let Some(hook) = reserve_hook {
                    hook.complete(request_id, attempt, None);
                }
                let retryable = matches!(status_code, 408 | 429 | 500 | 502 | 503 | 504 | 529);
                if !retryable || attempt + 1 >= attempts {
                    return Err(err_msg);
                }
                if retry_after.is_some_and(|d| d > MAX_RETRY_AFTER) {
                    return Err(err_msg);
                }
                hint = retry_after.unwrap_or_default();
                last_err = err_msg;
            }
            Err((retryable, err_msg)) => {
                if let Some(hook) = reserve_hook {
                    hook.complete(request_id, attempt, None);
                }
                if !retryable || cancel.is_cancelled() || attempt + 1 >= attempts {
                    return Err(err_msg);
                }
                last_err = err_msg;
            }
        }

        let shift = u32::try_from(attempt).unwrap_or(3).min(3);
        let delay = hint.max(Duration::from_millis(400 * (1u64 << shift)));
        tokio::select! {
            biased;
            _ = cancel.cancelled() => return Err("Operation aborted".into()),
            _ = tokio::time::sleep(delay) => {}
        }
    }

    Err(if last_err.is_empty() {
        "Provider request failed".into()
    } else {
        last_err
    })
}

type Opened = (
    u16,
    Framing,
    Option<String>,
    Option<Duration>,
    BufReader<Stream>,
);

/// Opens (pooled or fresh) and reads the response head. A pooled connection that is dead before
/// the first response byte is replaced once by a fresh one; nothing else is retried here.
async fn try_open_once(
    endpoint: &ParsedEndpoint,
    config: &OpenAiCompatibleConfig,
    protocol: ApiProtocol,
    body: &str,
    cancel: &CancellationToken,
) -> Result<Opened, (bool, String)> {
    match open_head(endpoint, config, protocol, body, cancel, true).await {
        Err((_, e)) if e == STALE => {
            open_head(endpoint, config, protocol, body, cancel, false).await
        }
        res => res,
    }
}

async fn open_head(
    endpoint: &ParsedEndpoint,
    config: &OpenAiCompatibleConfig,
    protocol: ApiProtocol,
    body: &str,
    cancel: &CancellationToken,
    use_pool: bool,
) -> Result<Opened, (bool, String)> {
    let (stream, pooled) =
        connect_and_send(endpoint, config, protocol, body, cancel, use_pool).await?;
    let mut reader = stream;
    let stale_or = |e: String| {
        if pooled && e != READ_TIMED_OUT && !cancel.is_cancelled() {
            (true, STALE.to_owned())
        } else {
            (
                e != READ_TIMED_OUT && !cancel.is_cancelled(),
                header_timeout_msg(e, config.timeout),
            )
        }
    };

    let deadline = Instant::now() + config.timeout;
    let left = || deadline.saturating_duration_since(Instant::now());
    let mut status_line = String::new();
    let n = read_line_cancellable(&mut reader, &mut status_line, cancel, left())
        .await
        .map_err(stale_or)?;
    if n == 0 {
        return Err(if pooled {
            (true, STALE.to_owned())
        } else {
            (true, "Empty HTTP response from provider".into())
        });
    }
    let status_code: u16 = status_line
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse().ok())
        .ok_or_else(|| {
            (
                false,
                format!("Malformed HTTP status line: {}", status_line.trim()),
            )
        })?;
    let mut keep_alive = status_line.starts_with("HTTP/1.1");

    let (mut chunked, mut length) = (false, None);
    let (mut hint_ms, mut hint_s) = (None, None);
    loop {
        let mut header_line = String::new();
        let read = read_line_cancellable(&mut reader, &mut header_line, cancel, left())
            .await
            .map_err(|e| {
                (
                    e != READ_TIMED_OUT && !cancel.is_cancelled(),
                    header_timeout_msg(e, config.timeout),
                )
            })?;
        if read == 0 || header_line == "\r\n" || header_line == "\n" {
            break;
        }
        let Some((name, val)) = header_line.split_once(':') else {
            continue;
        };
        let (name, val) = (name.trim(), val.trim());
        if name.eq_ignore_ascii_case("transfer-encoding") {
            chunked |= val.to_ascii_lowercase().contains("chunked");
        } else if name.eq_ignore_ascii_case("content-length") {
            length = val.parse::<u64>().ok();
        } else if name.eq_ignore_ascii_case("connection") {
            keep_alive &= !val.to_ascii_lowercase().contains("close");
        } else if name.eq_ignore_ascii_case("retry-after-ms") {
            hint_ms = parse_retry_after(name, val);
        } else if name.eq_ignore_ascii_case("retry-after") {
            hint_s = parse_retry_after(name, val);
        }
    }

    // retry-after-ms wins over retry-after; only meaningful on retryable statuses.
    let retry_after = if matches!(status_code, 408 | 429 | 500 | 502 | 503 | 504 | 529) {
        hint_ms.or(hint_s)
    } else {
        None
    };
    let framing = match (chunked, length) {
        (true, _) => Framing::Chunked,
        (false, Some(n)) => Framing::Length(n),
        _ => Framing::Eof,
    };
    let pool_key = (keep_alive && !matches!(framing, Framing::Eof))
        .then(|| connector(config).pool_key(&target(endpoint)));
    Ok((status_code, framing, pool_key, retry_after, reader))
}

fn target(endpoint: &ParsedEndpoint) -> crate::net::Target {
    crate::net::Target {
        tls: endpoint.is_tls,
        host: endpoint.host.clone(),
        port: endpoint.port,
    }
}

fn connector(config: &OpenAiCompatibleConfig) -> crate::net::Connector {
    crate::net::Connector {
        proxy: config.proxy.clone(),
        ca_file: config.ca_file.clone(),
        timeout: config.connect_timeout,
    }
}

/// Returns the connection with the request already written, and whether it came from the pool.
async fn connect_and_send(
    endpoint: &ParsedEndpoint,
    config: &OpenAiCompatibleConfig,
    protocol: ApiProtocol,
    body: &str,
    cancel: &CancellationToken,
    use_pool: bool,
) -> Result<(BufReader<Stream>, bool), (bool, String)> {
    let conn = connector(config);
    let target = target(endpoint);
    let pooled = if use_pool {
        crate::net::pool_take(&conn.pool_key(&target))
    } else {
        None
    };
    let was_pooled = pooled.is_some();
    let mut stream = match pooled {
        Some(s) => s,
        None => tokio::select! {
            biased;
            _ = cancel.cancelled() => return Err((false, "Operation aborted".into())),
            res = conn.connect(&target, None) => {
                BufReader::new(res.map_err(|(r, m)| (r, format!("Provider {m}")))?)
            }
        },
    };

    let mut req = format!(
        "POST {} HTTP/1.1\r\nHost: {}:{}\r\nContent-Type: application/json\r\nAccept: text/event-stream\r\nContent-Length: {}\r\n",
        endpoint.path_and_query,
        endpoint.host,
        endpoint.port,
        body.len()
    );
    match protocol {
        ApiProtocol::OpenaiCompletions => {
            if let Some(key) = config.api_key.as_deref()
                && !key.trim().is_empty()
            {
                req.push_str(&format!("Authorization: Bearer {}\r\n", key.trim()));
            }
        }
        ApiProtocol::AnthropicMessages => {
            req.push_str("anthropic-version: 2023-06-01\r\n");
            let has_beta = config
                .extra_headers
                .keys()
                .any(|k| k.eq_ignore_ascii_case("anthropic-beta"));
            if config.cache_retention != CacheRetention::None && !has_beta {
                req.push_str("anthropic-beta: prompt-caching-2024-07-31\r\n");
            }
            if let Some(key) = config.api_key.as_deref()
                && !key.trim().is_empty()
            {
                req.push_str(&format!("x-api-key: {}\r\n", key.trim()));
            }
        }
    }
    for (k, v) in &config.extra_headers {
        let clean_k: String = k.chars().filter(|&c| c != '\r' && c != '\n').collect();
        let clean_v: String = v.chars().filter(|&c| c != '\r' && c != '\n').collect();
        if !clean_k.trim().is_empty() {
            req.push_str(&format!("{}: {}\r\n", clean_k.trim(), clean_v.trim()));
        }
    }
    req.push_str("\r\n");
    req.push_str(body);

    let write = tokio::select! {
        biased;
        _ = cancel.cancelled() => return Err((false, "Operation aborted".into())),
        res = tokio::time::timeout(config.timeout, stream.get_mut().write_all(req.as_bytes())) => res,
    };
    match write {
        Err(_) => return Err((true, "Provider write timed out".to_owned())),
        Ok(Err(_)) if was_pooled => return Err((true, STALE.to_owned())),
        Ok(Err(err)) => return Err((true, format!("Provider write error: {err}"))),
        Ok(Ok(())) => {}
    }

    Ok((stream, was_pooled))
}

/// Reads the SSE body. `Ok(true)` means the body framing ended cleanly, so the connection may be
/// reused; `Ok(false)` means it must be dropped.
async fn pump_sse_body<R: AsyncBufRead + Unpin>(
    reader: &mut R,
    framing: Framing,
    state: &mut StreamAccumulator,
    tx: &mut crate::agent::events::EventSink<Value, Message>,
    cancel: &CancellationToken,
    idle: Duration,
) -> Result<bool, String> {
    let mut sse_buf = String::new();
    let mut clean = false;

    match framing {
        Framing::Chunked => {
            // HTTP chunks can split a multi-byte UTF-8 character, so decode only up to the
            // last b'\n' (never inside a character); the rest waits in `pending`.
            let mut pending: Vec<u8> = Vec::new();
            loop {
                let mut size_line = String::new();
                let read = read_line_cancellable(reader, &mut size_line, cancel, idle).await?;
                if read == 0 {
                    break;
                }
                let hex_part = size_line.split(';').next().unwrap_or("").trim();
                let chunk_size = usize::from_str_radix(hex_part, 16)
                    .map_err(|err| format!("Invalid HTTP chunk size {hex_part:?}: {err}"))?;
                if chunk_size == 0 {
                    // Trailers end at the first empty line.
                    loop {
                        let mut trailer = String::new();
                        let n = read_line_cancellable(reader, &mut trailer, cancel, idle).await;
                        match n {
                            Ok(0) | Err(_) => break,
                            Ok(_) if trailer.trim().is_empty() => {
                                clean = true;
                                break;
                            }
                            Ok(_) => {}
                        }
                    }
                    break;
                }
                let mut buf = vec![0u8; chunk_size];
                read_exact_cancellable(reader, &mut buf, cancel, idle).await?;
                let mut crlf = [0u8; 2];
                let _ = read_exact_cancellable(reader, &mut crlf, cancel, idle).await;
                pending.extend_from_slice(&buf);
                if let Some(last_nl) = pending.iter().rposition(|&b| b == b'\n') {
                    let complete: Vec<u8> = pending.drain(..=last_nl).collect();
                    sse_buf.push_str(&String::from_utf8_lossy(&complete));
                }
                drain_sse_lines(&mut sse_buf, state, tx, cancel).await?;
                if state.finished {
                    return Ok(skip_chunked_rest(reader).await);
                }
            }
            // End of body: a final line without a trailing newline is still a line.
            if !pending.is_empty() {
                sse_buf.push_str(&String::from_utf8_lossy(&pending));
                sse_buf.push('\n');
                drain_sse_lines(&mut sse_buf, state, tx, cancel).await?;
            }
        }
        Framing::Length(n) => {
            let mut body = (&mut *reader).take(n);
            pump_lines(&mut body, &mut sse_buf, state, tx, cancel, idle).await?;
            if state.finished {
                let mut sink = tokio::io::sink();
                let skip = tokio::io::copy(&mut body, &mut sink);
                let _ = tokio::time::timeout(FRAMING_DRAIN, skip).await;
            }
            clean = body.limit() == 0;
            if state.finished {
                return Ok(clean);
            }
        }
        Framing::Eof => {
            pump_lines(reader, &mut sse_buf, state, tx, cancel, idle).await?;
            if state.finished {
                return Ok(false);
            }
        }
    }

    if !state.finished {
        // D-25: EOF after a finish reason is a normal finish; without one the stream was cut.
        let Some(reason) = state.stop_reason else {
            return Err("Provider stream ended before completion".into());
        };
        state.finish_and_emit(tx, reason).await?;
    }
    Ok(clean)
}

/// Line-oriented body read until EOF or the accumulator finishes.
async fn pump_lines<R: AsyncBufRead + Unpin>(
    reader: &mut R,
    sse_buf: &mut String,
    state: &mut StreamAccumulator,
    tx: &mut crate::agent::events::EventSink<Value, Message>,
    cancel: &CancellationToken,
    idle: Duration,
) -> Result<(), String> {
    loop {
        let mut line = String::new();
        let read = read_line_cancellable(reader, &mut line, cancel, idle).await?;
        if read == 0 {
            break;
        }
        sse_buf.push_str(&line);
        drain_sse_lines(sse_buf, state, tx, cancel).await?;
        if state.finished {
            return Ok(());
        }
    }
    // A final line without a trailing newline is still a line.
    if !sse_buf.is_empty() {
        sse_buf.push('\n');
        drain_sse_lines(sse_buf, state, tx, cancel).await?;
    }
    Ok(())
}

/// After the stream finished early, how long to wait for the server to end the body so the
/// connection can go back to the pool.
const FRAMING_DRAIN: Duration = Duration::from_millis(500);

/// Consumes the remaining chunks and trailers; `false` if they do not arrive in time.
async fn skip_chunked_rest<R: AsyncBufRead + Unpin>(reader: &mut R) -> bool {
    let rest = async {
        loop {
            let mut line = String::new();
            if reader.read_line(&mut line).await.ok()? == 0 {
                return None;
            }
            let size = usize::from_str_radix(line.split(';').next()?.trim(), 16).ok()?;
            if size == 0 {
                loop {
                    let mut t = String::new();
                    match reader.read_line(&mut t).await.ok()? {
                        0 => return None,
                        _ if t.trim().is_empty() => return Some(()),
                        _ => {}
                    }
                }
            }
            let want = size as u64 + 2;
            let got = tokio::io::copy(&mut (&mut *reader).take(want), &mut tokio::io::sink())
                .await
                .ok()?;
            if got != want {
                return None;
            }
        }
    };
    matches!(
        tokio::time::timeout(FRAMING_DRAIN, rest).await,
        Ok(Some(()))
    )
}

/// Sentinel from the `*_cancellable` readers; callers map it to a phase-specific message.
const READ_TIMED_OUT: &str = "\0read-timed-out";

fn header_timeout_msg(e: String, limit: Duration) -> String {
    if e == READ_TIMED_OUT {
        format!("Provider response timed out after {}s", limit.as_secs())
    } else {
        e
    }
}

async fn read_line_cancellable<R: AsyncBufRead + Unpin>(
    reader: &mut R,
    out: &mut String,
    cancel: &CancellationToken,
    limit: Duration,
) -> Result<usize, String> {
    tokio::select! {
        biased;
        _ = cancel.cancelled() => Err("Operation aborted".into()),
        res = tokio::time::timeout(limit, reader.read_line(out)) => match res {
            Ok(r) => r.map_err(|err| format!("Provider read error: {err}")),
            Err(_) => Err(READ_TIMED_OUT.into()),
        },
    }
}

/// Fills `buf`; `limit` applies to each individual read, so a slow but steady chunk is not cut.
async fn read_exact_cancellable<R: AsyncRead + Unpin>(
    reader: &mut R,
    buf: &mut [u8],
    cancel: &CancellationToken,
    limit: Duration,
) -> Result<(), String> {
    let mut filled = 0;
    while filled < buf.len() {
        let n = tokio::select! {
            biased;
            _ = cancel.cancelled() => return Err("Operation aborted".into()),
            res = tokio::time::timeout(limit, reader.read(&mut buf[filled..])) => match res {
                Ok(r) => r.map_err(|err| format!("Provider read error: {err}"))?,
                Err(_) => return Err(READ_TIMED_OUT.into()),
            },
        };
        if n == 0 {
            return Err("Provider read error: unexpected end of stream".into());
        }
        filled += n;
    }
    Ok(())
}

/// Reads up to 2 KiB of a non-2xx body within `limit` in total; keeps partial bytes on timeout.
/// `None` means the call was cancelled.
async fn read_error_body<R: AsyncRead + Unpin>(
    reader: &mut R,
    limit: Duration,
    cancel: &CancellationToken,
) -> Option<String> {
    let deadline = tokio::time::Instant::now() + limit;
    let mut body = Vec::new();
    let mut tmp = [0u8; 512];
    while body.len() < 2048 {
        let n = tokio::select! {
            biased;
            _ = cancel.cancelled() => return None,
            res = tokio::time::timeout_at(deadline, reader.read(&mut tmp)) => match res {
                Ok(Ok(n)) if n > 0 => n,
                _ => break,
            },
        };
        body.extend_from_slice(&tmp[..n]);
    }
    body.truncate(2048);
    Some(String::from_utf8_lossy(&body).into_owned())
}

async fn drain_sse_lines(
    buf: &mut String,
    state: &mut StreamAccumulator,
    tx: &mut crate::agent::events::EventSink<Value, Message>,
    cancel: &CancellationToken,
) -> Result<(), String> {
    while let Some(pos) = buf.find('\n') {
        let raw_line = buf[..pos].trim_end_matches('\r').to_owned();
        buf.drain(..=pos);
        if raw_line.is_empty() {
            state.current_sse_event = None;
            continue;
        }
        if raw_line.starts_with(':') {
            continue;
        }
        if let Some(ev_name) = raw_line.strip_prefix("event:") {
            state.current_sse_event = Some(ev_name.trim().to_owned());
            continue;
        }
        let Some(data) = raw_line.strip_prefix("data:") else {
            continue;
        };
        let payload = data.trim();
        if payload == "[DONE]" {
            let reason = state.stop_reason.unwrap_or(StopReason::Stop);
            return state.finish_and_emit(tx, reason).await;
        }
        let chunk: Value = serde_json::from_str(payload)
            .map_err(|err| format!("Invalid SSE JSON chunk: {err}"))?;
        if cancel.is_cancelled() {
            return Err("Operation aborted".into());
        }
        match state.protocol {
            ApiProtocol::OpenaiCompletions => state.apply_openai_chunk(&chunk, tx).await?,
            ApiProtocol::AnthropicMessages => state.apply_anthropic_event(&chunk, tx).await?,
        }
        if state.finished {
            return Ok(());
        }
    }
    Ok(())
}

#[derive(Default)]
struct PartialToolCall {
    id: String,
    name: String,
    arguments_json: String,
    started: bool,
    ended: bool,
    // created from a delta without `index`: its name is set once, never appended
    indexless: bool,
}

#[derive(Clone, Copy)]
enum AnthropicBlockKind {
    Text,
    Thinking,
    ToolUse,
}

struct StreamAccumulator {
    model: String,
    provider_name: String,
    protocol: ApiProtocol,
    cost_rates: CostRates,
    current_sse_event: Option<String>,
    anthropic_blocks: BTreeMap<usize, AnthropicBlockKind>,
    anthropic_input_tokens: u64,
    anthropic_cache_read_tokens: u64,
    anthropic_cache_write_tokens: u64,
    started: bool,
    text_started: bool,
    text_ended: bool,
    text_buf: String,
    thinking_started: bool,
    thinking_ended: bool,
    thinking_buf: String,
    // ponytail: one thinking block per message; interleaved-thinking beta needs per-index buffers
    thinking_signature: Option<String>,
    redacted_data: Option<String>,
    tool_calls: BTreeMap<usize, PartialToolCall>,
    last_tool_index: Option<usize>,
    usage: Option<Value>,
    attempt: usize,
    attempt_reserve_hook: Option<AttemptReserveHook>,
    request_id: u64,
    stop_reason: Option<StopReason>,
    finished: bool,
}

impl StreamAccumulator {
    fn new(
        model: &str,
        provider_name: &str,
        protocol: ApiProtocol,
        cost_rates: CostRates,
        attempt: usize,
        attempt_reserve_hook: Option<AttemptReserveHook>,
        request_id: u64,
    ) -> Self {
        Self {
            model: model.to_owned(),
            provider_name: provider_name.to_owned(),
            protocol,
            cost_rates,
            current_sse_event: None,
            anthropic_blocks: BTreeMap::new(),
            anthropic_input_tokens: 0,
            anthropic_cache_read_tokens: 0,
            anthropic_cache_write_tokens: 0,
            started: false,
            text_started: false,
            text_ended: false,
            text_buf: String::new(),
            thinking_started: false,
            thinking_ended: false,
            thinking_buf: String::new(),
            thinking_signature: None,
            redacted_data: None,
            tool_calls: BTreeMap::new(),
            last_tool_index: None,
            usage: None,
            attempt,
            attempt_reserve_hook,
            request_id,
            stop_reason: None,
            finished: false,
        }
    }

    async fn ensure_started(&mut self, tx: &mut crate::agent::events::EventSink<Value, Message>) {
        if !self.started {
            self.started = true;
            let partial = self.partial_message(StopReason::Pending);
            let _ = tx.push(json!({"type": "start", "partial": partial})).await;
        }
    }

    async fn apply_openai_chunk(
        &mut self,
        chunk: &Value,
        tx: &mut crate::agent::events::EventSink<Value, Message>,
    ) -> Result<(), String> {
        // D-25: a mid-stream error chunk ends the turn as an Error; the caller's error branch keeps partial text.
        if let Some(err) = chunk.get("error").filter(|e| !e.is_null()) {
            return Err(err
                .get("message")
                .and_then(Value::as_str)
                .map(str::to_owned)
                .unwrap_or_else(|| err.to_string()));
        }
        if let Some(usage) = chunk.get("usage").filter(|u| !u.is_null()) {
            self.usage = Some(normalize_openai_usage(usage, self.cost_rates));
        }
        let Some(choices) = chunk.get("choices").and_then(Value::as_array) else {
            return Ok(());
        };
        let Some(choice) = choices.first() else {
            return Ok(());
        };
        let delta = &choice["delta"];

        if let Some(reasoning) = delta
            .get("reasoning_content")
            .or_else(|| delta.get("reasoning"))
            .and_then(Value::as_str)
            && !reasoning.is_empty()
        {
            self.ensure_started(tx).await;
            if !self.thinking_started {
                self.thinking_started = true;
                let partial = self.partial_message(StopReason::Pending);
                let _ = tx
                    .push(json!({"type": "thinking_start", "contentIndex": 0, "partial": partial}))
                    .await;
            }
            self.thinking_buf.push_str(reasoning);
            let partial = self.partial_message(StopReason::Pending);
            let _ = tx
                .push(json!({
                    "type": "thinking_delta",
                    "contentIndex": 0,
                    "delta": reasoning,
                    "partial": partial,
                }))
                .await;
        }

        if let Some(content) = delta.get("content").and_then(Value::as_str)
            && !content.is_empty()
        {
            self.ensure_started(tx).await;
            if self.thinking_started && !self.thinking_ended {
                self.thinking_ended = true;
                let partial = self.partial_message(StopReason::Pending);
                let _ = tx
                    .push(json!({
                        "type": "thinking_end",
                        "contentIndex": 0,
                        "content": self.thinking_buf,
                        "partial": partial,
                    }))
                    .await;
            }
            let idx = usize::from(self.thinking_started);
            if !self.text_started {
                self.text_started = true;
                let partial = self.partial_message(StopReason::Pending);
                let _ = tx
                    .push(json!({"type": "text_start", "contentIndex": idx, "partial": partial}))
                    .await;
            }
            self.text_buf.push_str(content);
            let partial = self.partial_message(StopReason::Pending);
            let _ = tx
                .push(json!({
                    "type": "text_delta",
                    "contentIndex": idx,
                    "delta": content,
                    "partial": partial,
                }))
                .await;
        }

        if let Some(tc_list) = delta.get("tool_calls").and_then(Value::as_array) {
            self.ensure_started(tx).await;
            if self.text_started && !self.text_ended {
                self.text_ended = true;
                let idx = usize::from(self.thinking_started);
                let partial = self.partial_message(StopReason::Pending);
                let _ = tx
                    .push(json!({
                        "type": "text_end",
                        "contentIndex": idx,
                        "content": self.text_buf,
                        "partial": partial,
                    }))
                    .await;
            }
            let base_idx = usize::from(self.thinking_started) + usize::from(self.text_started);
            for tc in tc_list {
                let delta_id = tc
                    .get("id")
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty());
                let tc_idx = match tc.get("index").and_then(Value::as_u64) {
                    Some(i) => i as usize,
                    // no index: a new id opens the next entry, otherwise continue the last one
                    None => match self.last_tool_index {
                        None => 0,
                        Some(last) => match delta_id {
                            Some(id)
                                if self
                                    .tool_calls
                                    .get(&last)
                                    .is_some_and(|e| !e.id.is_empty() && e.id != id) =>
                            {
                                last + 1
                            }
                            _ => last,
                        },
                    },
                };
                self.last_tool_index = Some(tc_idx);
                let indexless = tc.get("index").is_none();
                let entry = self
                    .tool_calls
                    .entry(tc_idx)
                    .or_insert_with(|| PartialToolCall {
                        indexless,
                        ..Default::default()
                    });
                if let Some(id) = delta_id {
                    entry.id = id.to_owned();
                }
                if let Some(name) = tc
                    .get("function")
                    .and_then(|f| f.get("name"))
                    .and_then(Value::as_str)
                    && (!entry.indexless || entry.name.is_empty())
                {
                    entry.name.push_str(name);
                }
                let frag = tc
                    .get("function")
                    .and_then(|f| f.get("arguments"))
                    .and_then(Value::as_str)
                    .unwrap_or("");
                if !entry.started {
                    entry.started = true;
                    let partial = self.partial_message(StopReason::Pending);
                    let _ = tx
                        .push(json!({
                            "type": "toolcall_start",
                            "contentIndex": base_idx + tc_idx,
                            "partial": partial,
                        }))
                        .await;
                }
                if !frag.is_empty() {
                    if let Some(entry) = self.tool_calls.get_mut(&tc_idx) {
                        entry.arguments_json.push_str(frag);
                    }
                    let partial = self.partial_message(StopReason::Pending);
                    let _ = tx
                        .push(json!({
                            "type": "toolcall_delta",
                            "contentIndex": base_idx + tc_idx,
                            "delta": frag,
                            "partial": partial,
                        }))
                        .await;
                }
            }
        }

        if let Some(reason) = choice.get("finish_reason").and_then(Value::as_str) {
            if reason == "content_filter" {
                return Err("Provider stopped: content_filter".into());
            }
            self.stop_reason = Some(match reason {
                "stop" => StopReason::Stop,
                "length" => StopReason::Length,
                "tool_calls" => StopReason::ToolUse,
                _ => StopReason::Stop,
            });
        }

        Ok(())
    }

    async fn apply_anthropic_event(
        &mut self,
        chunk: &Value,
        tx: &mut crate::agent::events::EventSink<Value, Message>,
    ) -> Result<(), String> {
        let ev_type = chunk
            .get("type")
            .and_then(Value::as_str)
            .map(ToOwned::to_owned)
            .or_else(|| self.current_sse_event.clone())
            .unwrap_or_default();

        match ev_type.as_str() {
            "message_start" => {
                if let Some(u) = chunk.pointer("/message/usage") {
                    self.anthropic_input_tokens =
                        u.get("input_tokens").and_then(Value::as_u64).unwrap_or(0);
                    self.anthropic_cache_read_tokens = u
                        .get("cache_read_input_tokens")
                        .and_then(Value::as_u64)
                        .unwrap_or(0);
                    self.anthropic_cache_write_tokens = u
                        .get("cache_creation_input_tokens")
                        .and_then(Value::as_u64)
                        .unwrap_or(0);
                    self.usage = Some(build_usage_value(
                        self.anthropic_input_tokens,
                        0,
                        self.anthropic_cache_read_tokens,
                        self.anthropic_cache_write_tokens,
                        self.cost_rates,
                    ));
                }
                self.ensure_started(tx).await;
            }
            "content_block_start" => {
                self.ensure_started(tx).await;
                let idx = chunk.get("index").and_then(Value::as_u64).unwrap_or(0) as usize;
                let cb = &chunk["content_block"];
                match cb.get("type").and_then(Value::as_str).unwrap_or("text") {
                    // ponytail: later thinking blocks are dropped, not merged (one per message)
                    "thinking" | "redacted_thinking" if self.thinking_ended => {}
                    kind @ ("thinking" | "redacted_thinking") => {
                        self.anthropic_blocks
                            .insert(idx, AnthropicBlockKind::Thinking);
                        self.thinking_started = true;
                        if kind == "redacted_thinking" {
                            self.redacted_data =
                                cb.get("data").and_then(Value::as_str).map(str::to_owned);
                        }
                        let partial = self.partial_message(StopReason::Pending);
                        let _ = tx
                            .push(json!({
                                "type": "thinking_start",
                                "contentIndex": idx,
                                "partial": partial,
                            }))
                            .await;
                    }
                    "tool_use" => {
                        self.anthropic_blocks
                            .insert(idx, AnthropicBlockKind::ToolUse);
                        let id = cb
                            .get("id")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_owned();
                        let name = cb
                            .get("name")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_owned();
                        self.tool_calls.insert(
                            idx,
                            PartialToolCall {
                                id,
                                name,
                                arguments_json: String::new(),
                                started: true,
                                ended: false,
                                indexless: false,
                            },
                        );
                        let partial = self.partial_message(StopReason::Pending);
                        let _ = tx
                            .push(json!({
                                "type": "toolcall_start",
                                "contentIndex": idx,
                                "partial": partial,
                            }))
                            .await;
                    }
                    _ => {
                        self.anthropic_blocks.insert(idx, AnthropicBlockKind::Text);
                        self.text_started = true;
                        let partial = self.partial_message(StopReason::Pending);
                        let _ = tx
                            .push(json!({
                                "type": "text_start",
                                "contentIndex": idx,
                                "partial": partial,
                            }))
                            .await;
                    }
                }
            }
            "content_block_delta" => {
                self.ensure_started(tx).await;
                let idx = chunk.get("index").and_then(Value::as_u64).unwrap_or(0) as usize;
                let delta = &chunk["delta"];
                match delta.get("type").and_then(Value::as_str).unwrap_or("") {
                    "thinking_delta" => {
                        if let Some(text) = delta.get("thinking").and_then(Value::as_str)
                            && !text.is_empty()
                            && !self.thinking_ended
                        {
                            self.thinking_buf.push_str(text);
                            let partial = self.partial_message(StopReason::Pending);
                            let _ = tx
                                .push(json!({
                                    "type": "thinking_delta",
                                    "contentIndex": idx,
                                    "delta": text,
                                    "partial": partial,
                                }))
                                .await;
                        }
                    }
                    "signature_delta" => {
                        if let Some(sig) = delta.get("signature").and_then(Value::as_str)
                            && !self.thinking_ended
                        {
                            self.thinking_signature
                                .get_or_insert_with(String::new)
                                .push_str(sig);
                        }
                    }
                    "input_json_delta" => {
                        if let Some(frag) = delta.get("partial_json").and_then(Value::as_str)
                            && !frag.is_empty()
                        {
                            if let Some(entry) = self.tool_calls.get_mut(&idx) {
                                entry.arguments_json.push_str(frag);
                            }
                            let partial = self.partial_message(StopReason::Pending);
                            let _ = tx
                                .push(json!({
                                    "type": "toolcall_delta",
                                    "contentIndex": idx,
                                    "delta": frag,
                                    "partial": partial,
                                }))
                                .await;
                        }
                    }
                    "text_delta" => {
                        if let Some(text) = delta.get("text").and_then(Value::as_str)
                            && !text.is_empty()
                        {
                            self.text_buf.push_str(text);
                            let partial = self.partial_message(StopReason::Pending);
                            let _ = tx
                                .push(json!({
                                    "type": "text_delta",
                                    "contentIndex": idx,
                                    "delta": text,
                                    "partial": partial,
                                }))
                                .await;
                        }
                    }
                    _ => {}
                }
            }
            "content_block_stop" => {
                let idx = chunk.get("index").and_then(Value::as_u64).unwrap_or(0) as usize;
                if let Some(kind) = self.anthropic_blocks.get(&idx).copied() {
                    match kind {
                        AnthropicBlockKind::Thinking if !self.thinking_ended => {
                            self.thinking_ended = true;
                            let partial = self.partial_message(StopReason::Pending);
                            let _ = tx
                                .push(json!({
                                    "type": "thinking_end",
                                    "contentIndex": idx,
                                    "content": self.thinking_buf,
                                    "partial": partial,
                                }))
                                .await;
                        }
                        AnthropicBlockKind::Text if !self.text_ended => {
                            self.text_ended = true;
                            let partial = self.partial_message(StopReason::Pending);
                            let _ = tx
                                .push(json!({
                                    "type": "text_end",
                                    "contentIndex": idx,
                                    "content": self.text_buf,
                                    "partial": partial,
                                }))
                                .await;
                        }
                        _ => {}
                    }
                }
            }
            "message_delta" => {
                if let Some(reason) = chunk.pointer("/delta/stop_reason").and_then(Value::as_str) {
                    if matches!(reason, "refusal" | "model_context_window_exceeded") {
                        return Err(format!("Provider stopped: {reason}"));
                    }
                    self.stop_reason = Some(match reason {
                        "tool_use" => StopReason::ToolUse,
                        "max_tokens" => StopReason::Length,
                        _ => StopReason::Stop,
                    });
                }
                if let Some(u) = chunk.get("usage") {
                    if let Some(v) = u.get("input_tokens").and_then(Value::as_u64) {
                        self.anthropic_input_tokens = v;
                    }
                    if let Some(v) = u.get("cache_read_input_tokens").and_then(Value::as_u64) {
                        self.anthropic_cache_read_tokens = v;
                    }
                    if let Some(v) = u.get("cache_creation_input_tokens").and_then(Value::as_u64) {
                        self.anthropic_cache_write_tokens = v;
                    }
                    if let Some(out_tokens) = u.get("output_tokens").and_then(Value::as_u64) {
                        self.usage = Some(build_usage_value(
                            self.anthropic_input_tokens,
                            out_tokens,
                            self.anthropic_cache_read_tokens,
                            self.anthropic_cache_write_tokens,
                            self.cost_rates,
                        ));
                    }
                }
            }
            "message_stop" => {
                let reason = self.stop_reason.unwrap_or(StopReason::Stop);
                self.finish_and_emit(tx, reason).await?;
            }
            "error" => {
                let msg = chunk
                    .pointer("/error/message")
                    .and_then(Value::as_str)
                    .unwrap_or("Anthropic stream error");
                return Err(msg.to_owned());
            }
            _ => {}
        }
        Ok(())
    }

    async fn finish_and_emit(
        &mut self,
        tx: &mut crate::agent::events::EventSink<Value, Message>,
        reason: StopReason,
    ) -> Result<(), String> {
        if self.finished {
            return Ok(());
        }
        self.finished = true;
        // D-25: a tool call whose non-empty arguments do not parse was cut off; never emit it as complete.
        for entry in self.tool_calls.values() {
            if !entry.arguments_json.trim().is_empty()
                && serde_json::from_str::<Value>(&entry.arguments_json).is_err()
            {
                return Err(if reason == StopReason::Length {
                    format!(
                        "Output limit reached inside tool call {}; raise max_tokens or write smaller pieces",
                        entry.name
                    )
                } else {
                    format!(
                        "Provider sent incomplete arguments for tool call {}",
                        entry.name
                    )
                });
            }
        }
        self.ensure_started(tx).await;

        if self.thinking_started && !self.thinking_ended {
            self.thinking_ended = true;
            let partial = self.partial_message(reason);
            let _ = tx
                .push(json!({
                    "type": "thinking_end",
                    "contentIndex": 0,
                    "content": self.thinking_buf,
                    "partial": partial,
                }))
                .await;
        }
        if self.text_started && !self.text_ended {
            self.text_ended = true;
            let idx = usize::from(self.thinking_started);
            let partial = self.partial_message(reason);
            let _ = tx
                .push(json!({
                    "type": "text_end",
                    "contentIndex": idx,
                    "content": self.text_buf,
                    "partial": partial,
                }))
                .await;
        }

        let base_idx = usize::from(self.thinking_started) + usize::from(self.text_started);
        let keys: Vec<usize> = self.tool_calls.keys().copied().collect();
        for key in keys {
            let final_msg = self.partial_message(reason);
            if let Some(entry) = self.tool_calls.get_mut(&key)
                && !entry.ended
            {
                entry.ended = true;
                let tc = build_tool_call(key, entry);
                let idx = if self.protocol == ApiProtocol::AnthropicMessages {
                    key
                } else {
                    base_idx + key
                };
                let _ = tx
                    .push(json!({
                        "type": "toolcall_end",
                        "contentIndex": idx,
                        "toolCall": tc,
                        "partial": final_msg,
                    }))
                    .await;
            }
        }

        let final_msg = self.partial_message(reason);
        if let Some(hook) = &self.attempt_reserve_hook {
            let usage = self.usage.as_ref().and_then(|raw| {
                let cost = raw.pointer("/cost/total")?.as_f64()?;
                let provider_confirmed =
                    raw.pointer("/cost/totalFromProvider") == Some(&Value::Bool(true));
                Some((cost, provider_confirmed || cost > 0.0))
            });
            hook.complete(self.request_id, self.attempt, usage);
        }
        let reason_str = match reason {
            StopReason::Length => "length",
            StopReason::ToolUse => "toolUse",
            _ => "stop",
        };
        let _ = tx
            .push(json!({
                "type": "done",
                "reason": reason_str,
                "message": final_msg,
            }))
            .await;
        Ok(())
    }

    fn partial_message(&self, stop_reason: StopReason) -> Message {
        let mut content = Vec::new();
        if self.thinking_started {
            let mut metadata = Fields::new();
            if let Some(sig) = &self.thinking_signature {
                metadata.insert("thinkingSignature".into(), Value::String(sig.clone()));
            }
            if let Some(data) = &self.redacted_data {
                metadata.insert("redactedData".into(), Value::String(data.clone()));
            }
            content.push(Block::Thinking {
                thinking: self.thinking_buf.clone(),
                metadata,
            });
        }
        if self.text_started {
            content.push(Block::Text {
                text: self.text_buf.clone(),
                metadata: Fields::new(),
            });
        }
        for (&idx, entry) in &self.tool_calls {
            content.push(Block::ToolCall(build_tool_call(idx, entry)));
        }
        let mut metadata = Fields::new();
        metadata.insert("model".into(), Value::String(self.model.clone()));
        metadata.insert("provider".into(), Value::String(self.provider_name.clone()));
        let now_ms = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0);
        metadata.insert("timestamp".into(), Value::from(now_ms));
        if let Some(usage) = &self.usage {
            metadata.insert("usage".into(), usage.clone());
        }
        Message::Assistant {
            content,
            stop_reason,
            metadata,
        }
    }
}

fn build_tool_call(idx: usize, entry: &PartialToolCall) -> ToolCall {
    let arguments = serde_json::from_str::<Fields>(&entry.arguments_json).unwrap_or_default();
    let id = if entry.id.is_empty() {
        format!("call_{idx}")
    } else {
        entry.id.clone()
    };
    ToolCall {
        id,
        name: entry.name.clone(),
        arguments,
        metadata: Fields::new(),
    }
}

fn normalize_openai_usage(raw: &Value, cost_rates: CostRates) -> Value {
    let prompt_opt = raw.get("prompt_tokens").and_then(Value::as_u64);
    let output_opt = raw.get("completion_tokens").and_then(Value::as_u64);
    let incomplete = prompt_opt.is_none() || output_opt.is_none();
    let prompt = prompt_opt.unwrap_or(0);
    let output = output_opt.unwrap_or(0);
    let cache_read = raw
        .get("prompt_tokens_details")
        .and_then(|d| d.get("cached_tokens"))
        .and_then(Value::as_u64)
        .unwrap_or(0);
    // D-29: OpenAI's prompt_tokens already includes the cached prompt tokens.
    let input = prompt.saturating_sub(cache_read);
    let mut val = build_usage_value(input, output, cache_read, 0, cost_rates);
    if let Some(cost) = raw["cost"].as_f64().filter(|v| v.is_finite() && *v >= 0.) {
        val["cost"]["total"] = json!(cost);
        val["cost"]["totalFromProvider"] = json!(true);
    }
    if incomplete {
        val["usageIncomplete"] = Value::Bool(true);
    }
    val
}

fn build_usage_value(
    input: u64,
    output: u64,
    cache_read: u64,
    cache_write: u64,
    cost_rates: CostRates,
) -> Value {
    let cost_in = (input as f64) * cost_rates.input / 1_000_000.0;
    let cost_out = (output as f64) * cost_rates.output / 1_000_000.0;
    let cost_cr = (cache_read as f64) * cost_rates.cache_read / 1_000_000.0;
    let cost_cw = (cache_write as f64) * cost_rates.cache_write / 1_000_000.0;
    let total_tokens = input + output + cache_read + cache_write;
    json!({
        "input": input,
        "output": output,
        "cacheRead": cache_read,
        "cacheWrite": cache_write,
        "totalTokens": total_tokens,
        "cost": {
            "input": cost_in,
            "output": cost_out,
            "cacheRead": cost_cr,
            "cacheWrite": cost_cw,
            "total": cost_in + cost_out + cost_cr + cost_cw
        }
    })
}

pub fn render_system_message_text(content: &UserContent, metadata: &Fields) -> String {
    if let Some(sections) = metadata.get("sections") {
        // Ordered `[[name, text], ...]`; legacy object shape (alphabetical) still read.
        let texts: Vec<&Value> = match sections {
            Value::Array(items) => items.iter().filter_map(|i| i.get(1)).collect(),
            Value::Object(map) => map.values().collect(),
            _ => Vec::new(),
        };
        let mut ordered = Vec::new();
        for val in texts {
            if let Some(text) = val.as_str()
                && !text.is_empty()
            {
                ordered.push(text.to_owned());
            }
        }
        if !ordered.is_empty() {
            return ordered.join("\n\n");
        }
    }
    match content {
        UserContent::Text(text) => text.clone(),
        UserContent::Blocks(blocks) => blocks
            .iter()
            .filter_map(|b| match b {
                Block::Text { text, .. } => Some(text.as_str()),
                _ => None,
            })
            .collect::<Vec<_>>()
            .join("\n"),
    }
}

fn build_openai_payload(
    model: &str,
    messages: &[Message],
    tools: &[Value],
    temperature: Option<f32>,
    max_tokens: Option<u32>,
    thinking_level: &str,
) -> Value {
    let mut out_msgs = Vec::new();
    let mut pending_tool_images: Vec<Value> = Vec::new();
    let flush_tool_images = |out: &mut Vec<Value>, imgs: &mut Vec<Value>| {
        if !imgs.is_empty() {
            let mut parts =
                vec![json!({"type": "text", "text": "Attached image(s) from tool result:"})];
            parts.append(imgs);
            out.push(json!({"role": "user", "content": parts}));
        }
    };
    for msg in messages {
        if !matches!(msg, Message::ToolResult { .. }) {
            flush_tool_images(&mut out_msgs, &mut pending_tool_images);
        }
        match msg {
            Message::System { content, metadata } => {
                let text = render_system_message_text(content, metadata);
                if !text.is_empty() {
                    out_msgs.push(json!({"role": "system", "content": text}));
                }
            }
            Message::User { content, .. } => match content {
                UserContent::Text(text) => {
                    out_msgs.push(json!({"role": "user", "content": text}));
                }
                UserContent::Blocks(blocks) => {
                    let parts: Vec<Value> = blocks
                        .iter()
                        .filter_map(|b| match b {
                            Block::Text { text, .. } => Some(json!({"type": "text", "text": text})),
                            Block::Image { data, mime_type } => Some(json!({
                                "type": "image_url",
                                "image_url": { "url": format!("data:{mime_type};base64,{data}") }
                            })),
                            _ => None,
                        })
                        .collect();
                    out_msgs.push(json!({"role": "user", "content": parts}));
                }
            },
            Message::Assistant { content, .. } => {
                let mut text_parts = Vec::new();
                let mut tool_calls = Vec::new();
                for block in content {
                    match block {
                        Block::Text { text, .. } => text_parts.push(text.as_str()),
                        Block::ToolCall(tc) => tool_calls.push(json!({
                            "id": tc.id,
                            "type": "function",
                            "function": {
                                "name": tc.name,
                                "arguments": Value::Object(tc.arguments.clone()).to_string(),
                            }
                        })),
                        Block::Thinking { .. } | Block::Image { .. } => {}
                    }
                }
                let mut obj = Map::new();
                obj.insert("role".into(), json!("assistant"));
                obj.insert("content".into(), json!(text_parts.join("")));
                if !tool_calls.is_empty() {
                    obj.insert("tool_calls".into(), Value::Array(tool_calls));
                }
                out_msgs.push(Value::Object(obj));
            }
            Message::ToolResult {
                tool_call_id,
                content,
                ..
            } => {
                let mut text_parts = Vec::new();
                for b in content {
                    match b {
                        Block::Text { text, .. } => text_parts.push(text.as_str()),
                        Block::Image { data, mime_type } => {
                            pending_tool_images.push(json!({
                                "type": "image_url",
                                "image_url": { "url": format!("data:{mime_type};base64,{data}") }
                            }));
                        }
                        _ => {}
                    }
                }
                let text = if text_parts.is_empty() && !pending_tool_images.is_empty() {
                    "(see attached image)".to_owned()
                } else {
                    text_parts.join("\n")
                };
                out_msgs.push(json!({
                    "role": "tool",
                    "tool_call_id": tool_call_id,
                    "content": text,
                }));
            }
        }
    }
    flush_tool_images(&mut out_msgs, &mut pending_tool_images);

    let mut body = json!({
        "model": model,
        "messages": out_msgs,
        "stream": true,
        "stream_options": { "include_usage": true },
    });
    if let Some(temp) = temperature {
        body["temperature"] = json!(temp);
    }
    if let Some(mt) = max_tokens {
        body["max_tokens"] = json!(mt);
    }
    match thinking_level {
        "minimal" | "low" => body["reasoning_effort"] = json!("low"),
        "medium" => body["reasoning_effort"] = json!("medium"),
        "high" | "xhigh" => body["reasoning_effort"] = json!("high"),
        _ => {}
    }
    if !tools.is_empty() {
        let fn_tools: Vec<Value> = tools
            .iter()
            .map(|t| {
                json!({
                    "type": "function",
                    "function": {
                        "name": t["name"],
                        "description": t["description"],
                        "parameters": t["parameters"],
                    }
                })
            })
            .collect();
        body["tools"] = Value::Array(fn_tools);
    }
    body
}

/// Default `max_tokens` for Anthropic requests when the model spec has none (D-26).
const ANTHROPIC_DEFAULT_MAX_TOKENS: u32 = 8192;

fn build_anthropic_payload(
    model: &str,
    messages: &[Message],
    tools: &[Value],
    temperature: Option<f32>,
    max_tokens: Option<u32>,
    thinking_level: &str,
    cache_retention: CacheRetention,
) -> Value {
    let mut system_parts = Vec::new();
    let mut out_msgs = Vec::new();
    let cc = cache_control_value(cache_retention);
    let level_budget: Option<u32> = match thinking_level {
        "minimal" => Some(1024),
        "low" => Some(2048),
        "medium" => Some(4096),
        "high" | "xhigh" => Some(8192),
        _ => None,
    };
    // `max_tokens` covers thinking plus the answer: with no configured limit the thinking
    // budget is added on top of the default so the answer keeps its full room.
    let resolved_max =
        max_tokens.unwrap_or(ANTHROPIC_DEFAULT_MAX_TOKENS + level_budget.unwrap_or(0));
    // Single decision: the `thinking` param and the replay gate both read this.
    // Budget = min(level, max - 256) must be >= 1024 (Anthropic minimum), so require max >= 1280.
    let thinking_budget = level_budget
        .filter(|_| resolved_max >= 1280)
        .map(|budget| budget.min(resolved_max - 256));
    let thinking_enabled = thinking_budget.is_some();

    for msg in messages {
        match msg {
            Message::System { content, metadata } => {
                let text = render_system_message_text(content, metadata);
                if !text.is_empty() {
                    system_parts.push(text);
                }
            }
            Message::User { content, .. } => {
                let blocks = match content {
                    UserContent::Text(t) => vec![json!({"type": "text", "text": t})],
                    UserContent::Blocks(bs) => bs
                        .iter()
                        .filter_map(|b| match b {
                            Block::Text { text, .. } => Some(json!({"type": "text", "text": text})),
                            Block::Image { data, mime_type } => Some(json!({
                                "type": "image",
                                "source": {
                                    "type": "base64",
                                    "media_type": mime_type,
                                    "data": data,
                                }
                            })),
                            _ => None,
                        })
                        .collect(),
                };
                out_msgs.push(json!({"role": "user", "content": blocks}));
            }
            Message::Assistant { content, .. } => {
                let mut blocks = Vec::new();
                // Anthropic requires thinking/redacted_thinking first; unsigned thinking is dropped.
                let mut thinking_block = None;
                for block in content {
                    match block {
                        Block::Thinking { thinking, metadata } if thinking_enabled => {
                            if let Some(data) = metadata.get("redactedData").and_then(Value::as_str)
                            {
                                thinking_block =
                                    Some(json!({"type": "redacted_thinking", "data": data}));
                            } else if let Some(sig) =
                                metadata.get("thinkingSignature").and_then(Value::as_str)
                            {
                                thinking_block = Some(
                                    json!({"type": "thinking", "thinking": thinking, "signature": sig}),
                                );
                            }
                        }
                        Block::Text { text, .. } if !text.is_empty() => {
                            blocks.push(json!({"type": "text", "text": text}));
                        }
                        Block::ToolCall(tc) => {
                            blocks.push(json!({
                                "type": "tool_use",
                                "id": tc.id,
                                "name": tc.name,
                                "input": Value::Object(tc.arguments.clone()),
                            }));
                        }
                        _ => {}
                    }
                }
                if let Some(tb) = thinking_block
                    && !blocks.is_empty()
                {
                    blocks.insert(0, tb);
                }
                if !blocks.is_empty() {
                    out_msgs.push(json!({"role": "assistant", "content": blocks}));
                }
            }
            Message::ToolResult {
                tool_call_id,
                content,
                is_error,
                ..
            } => {
                let has_images = content.iter().any(|b| matches!(b, Block::Image { .. }));
                let tr_content: Value = if !has_images {
                    let text = content
                        .iter()
                        .filter_map(|b| match b {
                            Block::Text { text, .. } => Some(text.as_str()),
                            _ => None,
                        })
                        .collect::<Vec<_>>()
                        .join("\n");
                    Value::String(text)
                } else {
                    let mut blocks: Vec<Value> = content
                        .iter()
                        .filter_map(|b| match b {
                            Block::Text { text, .. } => Some(json!({"type": "text", "text": text})),
                            Block::Image { data, mime_type } => Some(json!({
                                "type": "image",
                                "source": {
                                    "type": "base64",
                                    "media_type": mime_type,
                                    "data": data,
                                }
                            })),
                            _ => None,
                        })
                        .collect();
                    if !blocks.iter().any(|b| b["type"] == "text") {
                        blocks.insert(0, json!({"type": "text", "text": "(see attached image)"}));
                    }
                    Value::Array(blocks)
                };
                let tr = json!({
                    "type": "tool_result",
                    "tool_use_id": tool_call_id,
                    "content": tr_content,
                    "is_error": *is_error,
                });
                // Coalesce consecutive tool results into the same Anthropic user message.
                let mut pushed = false;
                if let Some(last) = out_msgs.last_mut()
                    && last["role"] == "user"
                    && last["content"]
                        .as_array()
                        .is_some_and(|arr| arr.iter().all(|b| b["type"] == "tool_result"))
                    && let Some(arr) = last["content"].as_array_mut()
                {
                    arr.push(tr.clone());
                    pushed = true;
                }
                if !pushed {
                    out_msgs.push(json!({"role": "user", "content": [tr]}));
                }
            }
        }
    }

    if let Some(ref cc_val) = cc
        && let Some(last_user_msg) = out_msgs.iter_mut().rev().find(|m| m["role"] == "user")
        && let Some(blocks) = last_user_msg["content"].as_array_mut()
        && let Some(last_block) = blocks.last_mut()
        && let Some(obj) = last_block.as_object_mut()
    {
        obj.insert("cache_control".into(), cc_val.clone());
    }

    let mut body = json!({
        "model": model,
        "max_tokens": resolved_max,
        "stream": true,
        "messages": out_msgs,
    });
    if !system_parts.is_empty() {
        let joined = system_parts.join("\n\n");
        if let Some(ref cc_val) = cc {
            body["system"] = json!([{
                "type": "text",
                "text": joined,
                "cache_control": cc_val,
            }]);
        } else {
            body["system"] = json!(joined);
        }
    }
    // Anthropic rejects `temperature` alongside extended thinking.
    if let Some(temp) = temperature.filter(|_| !thinking_enabled) {
        body["temperature"] = json!(temp);
    }
    if let Some(budget_tokens) = thinking_budget {
        body["thinking"] = json!({
            "type": "enabled",
            "budget_tokens": budget_tokens,
        });
    }
    if !tools.is_empty() {
        let mut an_tools: Vec<Value> = tools
            .iter()
            .map(|t| {
                json!({
                    "name": t["name"],
                    "description": t["description"],
                    "input_schema": t["parameters"],
                })
            })
            .collect();
        if let Some(ref cc_val) = cc
            && let Some(last_tool) = an_tools.last_mut()
            && let Some(obj) = last_tool.as_object_mut()
        {
            obj.insert("cache_control".into(), cc_val.clone());
        }
        body["tools"] = Value::Array(an_tools);
    }
    body
}
