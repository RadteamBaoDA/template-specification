//! CLI argument parser and command runner for `inspect`, `run`, and `wss-serve`.

use std::io::{self, BufRead as _, Read as _, Write};
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use serde_json::json;
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

use crate::agent::interactions::PermissionMode;
use crate::agent::prompt::SystemPromptModel;
use crate::agent::skills::expand_skill_command;
use crate::agent::tools::ToolExecutionMode;
use crate::agent::trust::{DefaultProjectTrust, ProjectTrustStore, resolve_project_trust};
use crate::agent::types::{AgentEvent, Block, Fields, Message, StopReason};
use crate::harness::{Harness, HarnessConfig};
use crate::mcp_client::parse_mcp_servers_json_or_file;
use crate::provider::{
    ApiProtocol, CacheRetention, ModelProvider as _, ModelSpec, OpenAiCompatibleConfig,
    OpenAiCompatibleProvider, parse_models_json_or_file,
};
use crate::tools::plan::render_plan_markdown;
use crate::tools::{DEFAULT_CODING_TOOLS, READ_ONLY_TOOLS};
use crate::wss_stream::{
    RpcCommand, WssLimits, WssServerConfig, drive_rpc_session, line_channel, load_cert_or_key_der,
    parse_rpc_command, parse_token_file, serve_wss,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OutputFormat {
    Text,
    Jsonl,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SkillsAction {
    List,
    Validate,
    Show { name: String },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TrustAction {
    Status,
    Allow,
    Deny,
    Reset,
}

#[derive(Debug)]
#[allow(clippy::large_enum_variant)] // parsed once at start-up
pub enum Command {
    Help,
    Version,
    Inspect {
        harness: HarnessConfig,
        json: bool,
    },
    Skills {
        harness: HarnessConfig,
        action: SkillsAction,
        json: bool,
    },
    Trust {
        harness: HarnessConfig,
        action: TrustAction,
        json: bool,
    },
    Chat {
        harness: HarnessConfig,
        provider: OpenAiCompatibleConfig,
    },
    Run {
        harness: HarnessConfig,
        provider: OpenAiCompatibleConfig,
        format: OutputFormat,
        rpc: bool,
        prompt: Option<String>,
    },
    WssServe {
        listen: SocketAddr,
        cert_file: PathBuf,
        key_file: PathBuf,
        token_file: PathBuf,
        client_workspaces: Option<PathBuf>,
        client_wrapper: Vec<String>,
        harness: HarnessConfig,
        provider: OpenAiCompatibleConfig,
        limits: WssLimits,
    },
}

pub fn help_text() -> &'static str {
    "\
rust-lightweight-agent - Lightweight coding agent harness, WSS server & batch sandbox worker

USAGE:
  rust-lightweight-agent [SUBCOMMAND] [OPTIONS]

SUBCOMMANDS:
  inspect       Discover AGENTS.md/CLAUDE.md, SKILL.md, tools and render system prompt
  skills        List, validate, or show Agent Skills (agentskills.io)
  trust         Inspect or manage per-workspace project trust (`status|allow|deny|reset`)
  chat          Interactive multi-turn coding-agent CLI REPL
  run           Run a prompt (arg or stdin, --format text|jsonl) or headless --rpc loop
  wss-serve     Start an authenticated TLS WebSocket streaming RPC server (cw.agent.v1)

COMMON HARNESS OPTIONS:
  --cwd <DIR>                  Workspace root (default: .)
  --agent-dir <DIR>            Global agent config directory for user skills/AGENTS.md
  --skill-tools                Enable standalone skill tools plus read when --tools is absent
  --skill-dir <DIR>            Additional skill file or directory (repeatable)
  --no-skills                  Disable default skill discovery
  --no-instructions            Disable AGENTS.md / CLAUDE.md discovery
  --system-prompt <TEXT>       Override default system prompt preamble
  --adaptive <MODE>            auto, professional, legal, office, web or code
  --adaptive-catalog <FILE>    Trusted workflow JSON (requires --adaptive)
  --adaptive-sha256 <HEX>      Pin the selected catalog bytes
  --adaptive-fallback          Use built-in workflows only for an absent local catalog
  --task-analysis <MODE>       local (default), hybrid or llm, requires --adaptive
  --analyzer-model <ID>        Task and document analysis model
  --document-analysis <MODE>   off or required, classify authorized observations
  --vision-model <ID>          OCR and chart model
  --adversarial-model <ID>     Additional independent review (requires required verification)
  --refinement-scope <SCOPE>   answer, readonly or isolated
  --max-task-cost <USD>        Shared solver, candidate and auxiliary receipt limit
  --max-candidate-tokens <N>   Aggregate repair token allowance
  --candidate-image <SHA256>   Local Docker image digest for isolated Python
  --semantic-verification <MODE> off (default), auto or required
  --refinement <MODE>          sequential (default) or parallel repairs
  --max-candidates <N>         1 to 3 repair candidates (default 1)
  --reviewer-model <ID>        Review model on the same provider
  --max-auxiliary-tokens <N>   Shared analysis and review token budget
  --max-auxiliary-cost <USD>   Shared analysis and review usage cost limit
  --max-analysis-calls <N>     0 or 1 per run (default 1)
  --max-verification-calls <N> 0 to 3, up to 12 with adversarial review (default 3)
  --max-repair-attempts <N>    0 or 1 per run (default 1)
  --adaptive-json              Require a JSON object, allow one tool-free correction
  --append-system-prompt <TXT> Append text to system prompt
  --tools <LIST>               Comma-separated tools (read,bash,powershell,edit,write,grep,find,ls,update_plan,tool_search,delegate_agent)
                 Business tools: calculator,csv_aggregate,json_schema,citation_check,html_extract
                 With documents feature: xlsx_read,xlsx_write,docx_read,docx_write,pdf_extract,document_inspect,document_render,vision_extract,vision_analyze,chart_extract,spreadsheet_recalculate,spreadsheet_validate)
  --defer-tools <LIST>         Comma-separated tool names to defer until tool_search activates them (or AGENT_DEFER_TOOLS)
  --background-agents          Opt in to resumable background delegate_agent children (max 2 active; disallowed in restricted modes)
  --agent-path <PATH>          Additional custom subagent markdown dir/file (repeatable)
  --mcp-config <JSON|PATH>     MCP servers JSON config or file path (or AGENT_MCP_SERVERS_JSON)
  --no-mcp                     Disable automatic discovery of .mcp.json / .agent/mcp.json
  --trusted-skill-server <ID>  Allow lazy remote skill resources from configured MCP server ID (repeatable; default: none)
  --tool-execution <MODE>      parallel | sequential (default: parallel, or AGENT_TOOL_EXECUTION)
  --trust                      Explicitly trust workspace project resources (.agent/*, .mcp.json)
  --untrusted                  Do not load workspace project-local .agent/*, .mcp.json, .agents/*
  --project-trust <POLICY>     always | ask | never (default: always; wss-serve: ask; or AGENT_PROJECT_TRUST)
  --permission-mode <MODE>     bypass | auto-edit | ask | ask-all (default: bypass; wss-serve: ask; or AGENT_PERMISSION_MODE)
  --bypass-permissions         Run all tools & sandbox code without user confirmation (or --dangerously-skip-permissions / AGENT_BYPASS_PERMISSIONS=1)
  --lock-permissions           wss-serve only: clients cannot change permission mode or workspace trust; the prompt's bypass option is disabled (or AGENT_LOCK_PERMISSIONS=1)
  --max-connections <N>        wss-serve only: concurrent authenticated session cap (default: 8)
  --resume-grace-secs <N>      wss-serve only: keep a session whose socket dropped for N seconds so a client can resume it (default: 120; 0 = tear down at disconnect)
  --idle-timeout-secs <N>      wss-serve only: close a connection idle for N seconds while no prompt turn runs (default: 900)
  --ping-interval-secs <N>     wss-serve only: ping every N seconds; close a peer silent for 2xN seconds (default: 30)
  --non-interactive            Never block waiting for FE question/permission replies
  --cache-retention <MODE>     Anthropic prompt cache: none | short | long (or AGENT_CACHE_RETENTION)
  --read-only                  Restrict tools to read, grep, find, ls
  --no-shell                   Disable bash/powershell tools while keeping file edit tools
  --allow-shell                Ensure bash tool is enabled unless --read-only (default in coding mode)
  --no-auto-compaction         Disable automatic context compaction
  --auto-compact-at <N>        Trigger auto-compaction at N tokens (or AGENT_AUTO_COMPACT_AT)
  --autocompact-buffer <N>     Reserved compaction buffer tokens (or AGENT_AUTOCOMPACT_BUFFER)
  --session <PATH>             JSONL session file to load & persist conversation + plan
                               (wss-serve: each connection writes its own <stem>-<ms>-<n>.jsonl)
  --max-turns <N>              Maximum model turns per prompt (default 200; 0 = unlimited)

PROVIDER OPTIONS (run, chat, wss-serve):
  --api-url <URL>              Provider base URL (or OPENAI_BASE_URL / AGENT_API_URL)
  --api-key-env <VAR>          Env var holding bearer/x-api-key (default: OPENAI_API_KEY)
  --model <ID>                 Model ID (default: default, or AGENT_MODEL)
  --provider <NAME>            Provider label (or AGENT_PROVIDER)
  --api-protocol <PROTO>       openai-completions | anthropic-messages (or AGENT_API_PROTOCOL)
  --thinking <LEVEL>           off|minimal|low|medium|high|xhigh (or AGENT_THINKING_LEVEL)
  --temperature <FLOAT>        Sampling temperature (or AGENT_TEMPERATURE)
  --max-tokens <N>             Max completion tokens (or AGENT_MAX_TOKENS)
  --context-window <N>         Context window tokens for compaction (or AGENT_CONTEXT_WINDOW)
  --timeout-secs <N>           Provider response-header timeout seconds (or AGENT_TIMEOUT_SECS); connect/TLS: AGENT_CONNECT_TIMEOUT_SECS, stream idle: AGENT_STREAM_IDLE_TIMEOUT_SECS
  --max-retries <N>            Retry attempts on 429/5xx/network errors (or AGENT_MAX_RETRIES)
  --no-retry                   Disable automatic retries (or AGENT_AUTO_RETRY=false)
  --header <KEY:VAL>           Extra HTTP header (repeatable, or AGENT_EXTRA_HEADERS JSON)
  --shell-env <NAME>           Let bash children inherit a secret-looking env var (repeatable)
  --models-json <JSON|PATH>    Catalog of models for hot-swap (or AGENT_MODELS_JSON)
  --ca-file <PATH>             Custom CA certificate for HTTPS provider (else webpki roots)

RUN OPTIONS:
  --format <text|jsonl>        Output format for one-shot prompt (default: text)
  --rpc                        Headless JSONL RPC mode on stdin/stdout
  exit codes: 0 ok; 1 run error or last reply ended with an error (message on stderr);
              130 aborted; 3 stopped at --max-turns

SKILLS SUBCOMMANDS:
  skills list [--json]         List discovered skills and sources
  skills validate [--json]     Validate Agent Skills spec compliance & collisions
  skills show <NAME>           Print full expanded skill instructions

WSS-SERVE OPTIONS:
  --listen <ADDR>              Socket address to bind (default: 127.0.0.1:8443)
  --tls-cert <PATH>            Server certificate (PEM or DER)
  --tls-key <PATH>             Server PKCS#8 private key (PEM or DER)
  --token-file <PATH>          File with the Bearer token, or one `name token` line per client (tokens >= 16 chars; # comments)
  --client-workspaces <DIR>    wss-serve only: each client's workspace is DIR/<name> (created)
  --client-wrapper <TEMPLATE>  wss-serve only: run a client's shell/hook/stdio-MCP processes as `<TEMPLATE> <program> <args>`; {client} = client name, split on whitespace
"
}

pub fn parse_args(args: &[String]) -> Result<Command, String> {
    if args.is_empty() {
        return Err(help_text().to_owned());
    }
    match args[0].as_str() {
        "-h" | "--help" | "help" => Ok(Command::Help),
        "-V" | "--version" | "version" => Ok(Command::Version),
        "inspect" => parse_inspect(&args[1..]),
        "skills" => parse_skills(&args[1..]),
        "trust" => parse_trust(&args[1..]),
        "chat" => parse_chat(&args[1..]),
        "run" => parse_run(&args[1..]),
        "wss-serve" => parse_wss_serve(&args[1..]),
        other => Err(format!(
            "Unknown subcommand {other:?}. Run with --help for usage."
        )),
    }
}

pub async fn execute(cmd: Command, cancel: CancellationToken) -> ExitCode {
    match cmd {
        Command::Help => {
            println!("{}", help_text());
            ExitCode::SUCCESS
        }
        Command::Version => {
            println!("rust-lightweight-agent {}", env!("CARGO_PKG_VERSION"));
            ExitCode::SUCCESS
        }
        Command::Inspect { harness, json } => match Harness::new(harness) {
            Ok(mut h) => {
                if let Err(err) = h.connect_mcp().await {
                    eprintln!("mcp init failed: {err}");
                }
                let info = h.inspect();
                if json {
                    println!("{}", serde_json::to_string_pretty(&info).unwrap());
                } else {
                    println!("cwd: {}", info.cwd.display());
                    println!("readOnly: {}", info.read_only);
                    println!(
                        "permissionMode: {:?} (bypassPermissions: {})",
                        info.permission_mode, info.bypass_permissions
                    );
                    println!("tools: {}", info.tools.join(", "));
                    println!("instructions ({}):", info.instructions.len());
                    for p in &info.instructions {
                        println!("  - {}", p.display());
                    }
                    println!("skills ({}):", info.skills.len());
                    for s in &info.skills {
                        println!("  - {}: {}", s.name, s.description);
                    }
                    if !info.diagnostics.is_empty() {
                        println!("diagnostics ({}):", info.diagnostics.len());
                        for d in &info.diagnostics {
                            println!("  - [{:?}] {}: {}", d.kind, d.path.display(), d.message);
                        }
                    }
                    println!("\n--- system_prompt ---\n{}", info.system_prompt);
                }
                ExitCode::SUCCESS
            }
            Err(err) => {
                eprintln!("inspect failed: {err}");
                ExitCode::FAILURE
            }
        },
        Command::Skills {
            harness,
            action,
            json,
        } => execute_skills(harness, action, json),
        Command::Trust {
            harness,
            action,
            json,
        } => execute_trust(harness, action, json),
        Command::Chat { harness, provider } => execute_chat(harness, provider, cancel).await,
        Command::Run {
            harness,
            provider,
            format,
            rpc,
            prompt,
        } => {
            let mut h = match Harness::new(harness) {
                Ok(h) => h,
                Err(err) => {
                    eprintln!("harness init failed: {err}");
                    return ExitCode::FAILURE;
                }
            };
            let mut p = OpenAiCompatibleProvider::new(provider);
            if rpc {
                // MCP connects in the background of the session.
                run_stdin_rpc(h, p, cancel).await;
                return ExitCode::SUCCESS;
            }
            if let Err(err) = h.connect_mcp().await {
                eprintln!("mcp init failed: {err}");
                return ExitCode::FAILURE;
            }
            let prompt_text = match prompt {
                Some(text) => text,
                None => {
                    let mut stdin_buf = String::new();
                    if io::stdin().read_to_string(&mut stdin_buf).is_err()
                        || stdin_buf.trim().is_empty()
                    {
                        eprintln!("run requires a prompt argument, piped stdin, or --rpc");
                        return ExitCode::from(2);
                    }
                    stdin_buf.trim().to_owned()
                }
            };
            let (ev_tx, ev_rx) = mpsc::unbounded_channel::<AgentEvent>();
            let print_task = tokio::spawn(stream_events_to_terminal(ev_rx, format));
            let res = h.prompt(&prompt_text, &mut p, Some(ev_tx), cancel).await;
            let _ = print_task.await;
            match res {
                Err(err) => {
                    eprintln!("run failed: {err}");
                    ExitCode::FAILURE
                }
                Ok(msgs) => {
                    // D-31: the last assistant message of the run decides the exit status.
                    let last = msgs.iter().rev().find_map(|m| match m {
                        Message::Assistant {
                            stop_reason,
                            metadata,
                            ..
                        } => Some((*stop_reason, metadata)),
                        _ => None,
                    });
                    match last {
                        Some((StopReason::Aborted, _)) => ExitCode::from(130),
                        Some((StopReason::Error, metadata)) => {
                            eprintln!("error: {}", assistant_error_text(metadata));
                            ExitCode::FAILURE
                        }
                        _ if h.max_turns_reached() => {
                            eprintln!(
                                "stopped: reached --max-turns {}",
                                h.config().max_turns.unwrap_or(0)
                            );
                            ExitCode::from(3)
                        }
                        _ => ExitCode::SUCCESS,
                    }
                }
            }
        }
        Command::WssServe {
            listen,
            cert_file,
            key_file,
            token_file,
            client_workspaces,
            client_wrapper,
            harness,
            provider,
            limits,
        } => {
            let Ok(cert_der) = load_cert_or_key_der(&cert_file) else {
                eprintln!("wss-serve: invalid tls cert");
                return ExitCode::from(2);
            };
            let Ok(key_der) = load_cert_or_key_der(&key_file) else {
                eprintln!("wss-serve: invalid tls key");
                return ExitCode::from(2);
            };
            let Ok(token_text) = std::fs::read_to_string(&token_file) else {
                eprintln!("wss-serve: cannot read token file");
                return ExitCode::from(2);
            };
            let clients = match parse_token_file(&token_text) {
                Ok(c) => c,
                Err(e) => {
                    eprintln!("wss-serve: {e}");
                    return ExitCode::from(2);
                }
            };
            for w in wss_isolation_warnings(
                &harness,
                clients.len(),
                client_workspaces.as_deref(),
                !client_wrapper.is_empty(),
            ) {
                eprintln!("wss-serve: warning: {w}");
            }
            let cfg = WssServerConfig {
                listen,
                cert_der,
                key_der,
                clients,
                client_workspaces,
                client_wrapper,
                harness,
                limits,
            };
            match serve_wss(
                cfg,
                move || Ok(OpenAiCompatibleProvider::new(provider.clone())),
                cancel,
                None,
            )
            .await
            {
                Ok(()) => ExitCode::SUCCESS,
                Err(fault) => {
                    eprintln!("wss-serve exit: {fault:?}");
                    ExitCode::FAILURE
                }
            }
        }
    }
}

async fn run_stdin_rpc(
    harness: Harness,
    provider: OpenAiCompatibleProvider,
    cancel: CancellationToken,
) {
    let achl_mode = harness.config().achl.is_some();
    let (cmd_tx, cmd_rx) = mpsc::channel::<RpcCommand>(32);
    let (out_tx, mut out_rx) = line_channel();
    let rpc_cancel = cancel.clone();

    let session = tokio::spawn(drive_rpc_session(
        harness,
        provider,
        cmd_rx,
        out_tx.clone(),
        rpc_cancel,
    ));

    let writer = tokio::spawn(async move {
        let mut stdout = io::stdout();
        while let Some(line) = out_rx.recv().await {
            let _ = writeln!(stdout, "{line}");
            let _ = stdout.flush();
        }
    });

    let (stdin_tx, mut stdin_rx) = mpsc::channel::<String>(32);
    std::thread::spawn(move || {
        let stdin = io::stdin();
        for line in stdin.lock().lines() {
            match line {
                Ok(text) => {
                    if stdin_tx.blocking_send(text).is_err() {
                        break;
                    }
                }
                Err(_) => break,
            }
        }
    });

    loop {
        let next = tokio::select! {
            biased;
            _ = cancel.cancelled() => break,
            res = stdin_rx.recv() => res,
        };
        let Some(line) = next else {
            break;
        };
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        match parse_rpc_command(trimmed) {
            Ok(cmd) => {
                if achl_mode && !crate::wss_stream::is_achl_allowed_command(&cmd) {
                    let mut resp = json!({
                        "type": "response",
                        "command": crate::wss_stream::rpc_cmd_name(&cmd),
                        "success": false,
                        "error": "command denied in ACHL mode",
                    });
                    if let Some(id) = crate::wss_stream::rpc_cmd_id(&cmd) {
                        resp["id"] = serde_json::Value::String(id);
                    }
                    let _ = out_tx.send(resp.to_string());
                    continue;
                }
                let is_shutdown = matches!(cmd, RpcCommand::Shutdown { .. });
                if cmd_tx.send(cmd).await.is_err() || is_shutdown {
                    break;
                }
            }
            Err(line) => {
                let _ = out_tx.send(line);
            }
        }
    }

    drop(cmd_tx);
    let _ = session.await;
    drop(out_tx);
    let _ = writer.await;
}

struct CommonOptions {
    harness: HarnessConfig,
    api_url: Option<String>,
    api_key_env: String,
    model_id: String,
    provider_name: String,
    api_protocol: ApiProtocol,
    temperature: Option<f32>,
    max_tokens: Option<u32>,
    timeout_secs: u64,
    max_retries: usize,
    auto_retry: bool,
    extra_headers: std::collections::BTreeMap<String, String>,
    available_models: Vec<ModelSpec>,
    ca_file: Option<PathBuf>,
    cache_retention: CacheRetention,
    no_shell: bool,
    allow_shell: bool,
    /// Permission mode came from `--permission-mode`/`--bypass-permissions` or their env vars.
    permission_explicit: bool,
    /// Trust came from `--trust`/`--untrusted`/`--project-trust` or their env vars.
    trust_explicit: bool,
    rest: Vec<String>,
}

fn parse_common(args: &[String]) -> Result<CommonOptions, String> {
    parse_common_with(args, true)
}

/// `bypass_implies_trust`: local commands trust the workspace when bypass is explicit;
/// `wss-serve` passes false (remote clients must not get auto-trust).
fn parse_common_with(args: &[String], bypass_implies_trust: bool) -> Result<CommonOptions, String> {
    let mut adaptive_mode = None;
    let mut adaptive_path = None;
    let mut pin = None;
    let mut fallback = false;
    let mut adaptive_json = false;
    let mut semantic: Option<crate::adaptive::semantic::Options> = None;
    let mut skill_tools = false;
    let mut permission_explicit = false;
    let mut trust_explicit = false;
    let mut harness = HarnessConfig::default();
    let mut api_url = std::env::var("OPENAI_BASE_URL")
        .ok()
        .or_else(|| std::env::var("AGENT_API_URL").ok());
    let mut api_key_env = std::env::var("AGENT_API_KEY_ENV")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "OPENAI_API_KEY".to_owned());
    let mut model_id = std::env::var("AGENT_MODEL")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "default".into());
    let mut provider_name = std::env::var("AGENT_PROVIDER")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "openai-compatible".into());
    let mut api_protocol = match std::env::var("AGENT_API_PROTOCOL") {
        Ok(raw) if !raw.trim().is_empty() => ApiProtocol::parse_str(&raw)?,
        _ => ApiProtocol::OpenaiCompletions,
    };
    if let Ok(tl) = std::env::var("AGENT_THINKING_LEVEL")
        && !tl.trim().is_empty()
    {
        harness.thinking_level = tl.trim().to_ascii_lowercase();
    }
    let mut temperature = match std::env::var("AGENT_TEMPERATURE") {
        Ok(raw) if !raw.trim().is_empty() => Some(
            raw.trim()
                .parse::<f32>()
                .map_err(|_| format!("Invalid AGENT_TEMPERATURE {raw:?}"))?,
        ),
        _ => None,
    };
    let mut max_tokens = match std::env::var("AGENT_MAX_TOKENS") {
        Ok(raw) if !raw.trim().is_empty() => Some(
            raw.trim()
                .parse::<u32>()
                .map_err(|_| format!("Invalid AGENT_MAX_TOKENS {raw:?}"))?,
        ),
        _ => None,
    };
    if let Ok(cw) = std::env::var("AGENT_CONTEXT_WINDOW")
        && !cw.trim().is_empty()
    {
        harness.context_window = cw
            .trim()
            .parse::<u64>()
            .map_err(|_| format!("Invalid AGENT_CONTEXT_WINDOW {cw:?}"))?;
    }
    let mut timeout_secs = match std::env::var("AGENT_TIMEOUT_SECS") {
        Ok(raw) if !raw.trim().is_empty() => raw
            .trim()
            .parse::<u64>()
            .map_err(|_| format!("Invalid AGENT_TIMEOUT_SECS {raw:?}"))?
            .max(1),
        _ => 120,
    };
    let mut max_retries = match std::env::var("AGENT_MAX_RETRIES") {
        Ok(raw) if !raw.trim().is_empty() => raw
            .trim()
            .parse::<usize>()
            .map_err(|_| format!("Invalid AGENT_MAX_RETRIES {raw:?}"))?,
        _ => 3,
    };
    let mut auto_retry = !matches!(
        std::env::var("AGENT_AUTO_RETRY")
            .unwrap_or_default()
            .trim()
            .to_ascii_lowercase()
            .as_str(),
        "0" | "false" | "no" | "off"
    );
    let mut extra_headers = match std::env::var("AGENT_EXTRA_HEADERS") {
        Ok(raw) if !raw.trim().is_empty() => {
            serde_json::from_str::<std::collections::BTreeMap<String, String>>(&raw)
                .map_err(|e| format!("Invalid AGENT_EXTRA_HEADERS: {e}"))?
        }
        _ => std::collections::BTreeMap::new(),
    };
    let mut available_models = match std::env::var("AGENT_MODELS_JSON") {
        Ok(raw) if !raw.trim().is_empty() => parse_models_json_or_file(&raw)?,
        _ => Vec::new(),
    };
    if let Ok(raw_mcp) = std::env::var("AGENT_MCP_SERVERS_JSON")
        && !raw_mcp.trim().is_empty()
    {
        harness.mcp_servers = parse_mcp_servers_json_or_file(&raw_mcp)?;
    }
    if let Ok(raw_defer) = std::env::var("AGENT_DEFER_TOOLS")
        && !raw_defer.trim().is_empty()
    {
        harness.deferred_tools = raw_defer
            .split(',')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned)
            .collect();
    }
    if let Ok(raw_at) = std::env::var("AGENT_AUTO_COMPACT_AT")
        && !raw_at.trim().is_empty()
    {
        harness.auto_compact_threshold = Some(
            raw_at
                .trim()
                .parse::<u64>()
                .map_err(|_| format!("Invalid AGENT_AUTO_COMPACT_AT {raw_at:?}"))?,
        );
    }
    if let Ok(raw_buf) = std::env::var("AGENT_AUTOCOMPACT_BUFFER")
        && !raw_buf.trim().is_empty()
    {
        harness.autocompact_buffer = Some(
            raw_buf
                .trim()
                .parse::<u64>()
                .map_err(|_| format!("Invalid AGENT_AUTOCOMPACT_BUFFER {raw_buf:?}"))?,
        );
    }
    if let Ok(te) = std::env::var("AGENT_TOOL_EXECUTION")
        && !te.trim().is_empty()
    {
        harness.tool_execution_mode = match te.trim().to_ascii_lowercase().as_str() {
            "parallel" => ToolExecutionMode::Parallel,
            "sequential" => ToolExecutionMode::Sequential,
            other => {
                return Err(format!(
                    "Invalid AGENT_TOOL_EXECUTION {other:?} (expected parallel or sequential)"
                ));
            }
        };
    }
    if let Ok(pt) = std::env::var("AGENT_PROJECT_TRUST")
        && !pt.trim().is_empty()
    {
        harness.default_project_trust = DefaultProjectTrust::parse_str(&pt)?;
        trust_explicit = true;
    }
    if let Ok(to) = std::env::var("AGENT_TRUST_PROJECT")
        && !to.trim().is_empty()
    {
        harness.trust_override = Some(!matches!(
            to.trim().to_ascii_lowercase().as_str(),
            "0" | "false" | "no" | "off"
        ));
        trust_explicit = true;
    }
    if let Ok(pm) = std::env::var("AGENT_PERMISSION_MODE")
        && !pm.trim().is_empty()
    {
        harness.permission_mode = PermissionMode::parse_str(&pm)?;
        permission_explicit = true;
    }
    let mut explicit_bypass = false;
    if let Ok(bp) = std::env::var("AGENT_BYPASS_PERMISSIONS")
        && matches!(
            bp.trim().to_ascii_lowercase().as_str(),
            "1" | "true" | "yes" | "on"
        )
    {
        harness.permission_mode = PermissionMode::Bypass;
        explicit_bypass = true;
        permission_explicit = true;
    }
    if let Ok(ni) = std::env::var("AGENT_NON_INTERACTIVE")
        && matches!(
            ni.trim().to_ascii_lowercase().as_str(),
            "1" | "true" | "yes" | "on"
        )
    {
        harness.non_interactive = true;
    }
    let mut cache_retention = match std::env::var("AGENT_CACHE_RETENTION") {
        Ok(raw) if !raw.trim().is_empty() => CacheRetention::parse_str(&raw)?,
        _ => CacheRetention::Short,
    };
    let mut ca_file = None;
    let mut no_shell = false;
    let mut allow_shell = false;
    let mut no_mcp = false;
    let mut trusted_skill_servers: Vec<String> = Vec::new();
    let mut rest = Vec::new();
    let mut i = 0;

    while i < args.len() {
        let arg = args[i].as_str();
        let next = |idx: usize| -> Result<&str, String> {
            args.get(idx + 1)
                .map(String::as_str)
                .ok_or_else(|| format!("Flag {arg} requires a value"))
        };
        match arg {
            "--cwd" => {
                harness.cwd = PathBuf::from(next(i)?);
                i += 2;
            }
            "--agent-dir" => {
                harness.agent_dir = Some(PathBuf::from(next(i)?));
                i += 2;
            }
            "--skill-tools" => {
                skill_tools = true;
                i += 1;
            }
            "--skill-dir" => {
                harness.skill_paths.push(PathBuf::from(next(i)?));
                i += 2;
            }
            "--no-skills" => {
                harness.include_default_skills = false;
                i += 1;
            }
            "--no-instructions" => {
                harness.load_instructions = false;
                i += 1;
            }
            "--system-prompt" => {
                harness.custom_prompt = Some(next(i)?.to_owned());
                i += 2;
            }
            "--append-system-prompt" => {
                harness.append_system_prompt = Some(next(i)?.to_owned());
                i += 2;
            }
            "--adaptive" => {
                adaptive_mode = Some(next(i)?.to_owned());
                i += 2;
            }
            "--adaptive-catalog" => {
                adaptive_path = Some(PathBuf::from(next(i)?));
                i += 2;
            }
            "--adaptive-sha256" => {
                pin = Some(next(i)?.to_owned());
                i += 2;
            }
            "--adaptive-fallback" => {
                fallback = true;
                i += 1;
            }
            flag @ ("--task-analysis"
            | "--analyzer-model"
            | "--document-analysis"
            | "--vision-model"
            | "--adversarial-model"
            | "--refinement-scope"
            | "--max-task-cost"
            | "--max-candidate-tokens"
            | "--candidate-image"
            | "--semantic-verification"
            | "--refinement"
            | "--max-candidates"
            | "--reviewer-model"
            | "--max-auxiliary-tokens"
            | "--max-auxiliary-cost"
            | "--max-analysis-calls"
            | "--max-verification-calls"
            | "--max-repair-attempts") => {
                semantic.get_or_insert_default().configure(flag, next(i)?)?;
                i += 2;
            }
            "--adaptive-json" => {
                adaptive_json = true;
                i += 1;
            }
            "--tools" => {
                harness.selected_tools = next(i)?
                    .split(',')
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(ToOwned::to_owned)
                    .collect();
                i += 2;
            }
            "--read-only" => {
                harness.read_only = true;
                i += 1;
            }
            "--no-shell" => {
                no_shell = true;
                i += 1;
            }
            "--allow-shell" => {
                allow_shell = true;
                i += 1;
            }
            "--no-auto-compaction" => {
                harness.auto_compaction = false;
                i += 1;
            }
            "--session" => {
                harness.session_path = Some(PathBuf::from(next(i)?));
                i += 2;
            }
            "--max-turns" => {
                let n: usize = next(i)?
                    .parse()
                    .map_err(|_| "Invalid --max-turns".to_owned())?;
                // D-22: 0 = unlimited.
                harness.max_turns = (n > 0).then_some(n);
                i += 2;
            }
            "--api-url" => {
                api_url = Some(next(i)?.to_owned());
                i += 2;
            }
            "--api-key-env" => {
                api_key_env = next(i)?.to_owned();
                i += 2;
            }
            "--model" => {
                model_id = next(i)?.to_owned();
                i += 2;
            }
            "--provider" => {
                provider_name = next(i)?.to_owned();
                i += 2;
            }
            "--api-protocol" => {
                api_protocol = ApiProtocol::parse_str(next(i)?)?;
                i += 2;
            }
            "--thinking" => {
                harness.thinking_level = next(i)?.trim().to_ascii_lowercase();
                i += 2;
            }
            "--temperature" => {
                temperature = Some(
                    next(i)?
                        .parse::<f32>()
                        .map_err(|_| "Invalid --temperature".to_owned())?,
                );
                i += 2;
            }
            "--max-tokens" => {
                max_tokens = Some(
                    next(i)?
                        .parse::<u32>()
                        .map_err(|_| "Invalid --max-tokens".to_owned())?,
                );
                i += 2;
            }
            "--context-window" => {
                harness.context_window = next(i)?
                    .parse::<u64>()
                    .map_err(|_| "Invalid --context-window".to_owned())?;
                i += 2;
            }
            "--timeout-secs" => {
                timeout_secs = next(i)?
                    .parse::<u64>()
                    .map_err(|_| "Invalid --timeout-secs".to_owned())?
                    .max(1);
                i += 2;
            }
            "--max-retries" => {
                max_retries = next(i)?
                    .parse::<usize>()
                    .map_err(|_| "Invalid --max-retries".to_owned())?;
                i += 2;
            }
            "--no-retry" => {
                auto_retry = false;
                i += 1;
            }
            "--shell-env" => {
                harness.shell_env_passthrough.push(next(i)?.to_owned());
                i += 2;
            }
            "--header" => {
                let raw = next(i)?;
                let (k, v) = raw
                    .split_once(':')
                    .ok_or_else(|| "Flag --header requires KEY:VAL".to_owned())?;
                extra_headers.insert(k.trim().to_owned(), v.trim().to_owned());
                i += 2;
            }
            "--models-json" => {
                available_models = parse_models_json_or_file(next(i)?)?;
                i += 2;
            }
            "--mcp-config" => {
                harness.mcp_servers = parse_mcp_servers_json_or_file(next(i)?)?;
                i += 2;
            }
            "--no-mcp" => {
                harness.auto_discover_mcp = false;
                no_mcp = true;
                i += 1;
            }
            "--trusted-skill-server" => {
                let raw = next(i)?;
                let server_id =
                    crate::skills::manifest::validate_remote_ident("trusted skill server", raw)?;
                if !trusted_skill_servers.contains(&server_id) {
                    trusted_skill_servers.push(server_id);
                }
                i += 2;
            }
            "--defer-tools" => {
                harness.deferred_tools = next(i)?
                    .split(',')
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(ToOwned::to_owned)
                    .collect();
                i += 2;
            }
            "--background-agents" => {
                harness.background_agents = true;
                i += 1;
            }
            "--agent-path" => {
                harness.custom_agent_paths.push(PathBuf::from(next(i)?));
                i += 2;
            }
            "--auto-compact-at" => {
                harness.auto_compact_threshold = Some(
                    next(i)?
                        .parse::<u64>()
                        .map_err(|_| "Invalid --auto-compact-at".to_owned())?,
                );
                i += 2;
            }
            "--autocompact-buffer" => {
                harness.autocompact_buffer = Some(
                    next(i)?
                        .parse::<u64>()
                        .map_err(|_| "Invalid --autocompact-buffer".to_owned())?,
                );
                i += 2;
            }
            "--ca-file" => {
                ca_file = Some(PathBuf::from(next(i)?));
                i += 2;
            }
            "--tool-execution" => {
                let v = next(i)?.trim().to_ascii_lowercase();
                harness.tool_execution_mode = match v.as_str() {
                    "parallel" => ToolExecutionMode::Parallel,
                    "sequential" => ToolExecutionMode::Sequential,
                    _ => {
                        return Err(
                            "Invalid --tool-execution (expected parallel or sequential)".into()
                        );
                    }
                };
                i += 2;
            }
            "--trust" => {
                harness.trust_override = Some(true);
                trust_explicit = true;
                i += 1;
            }
            "--untrusted" => {
                harness.trust_override = Some(false);
                trust_explicit = true;
                i += 1;
            }
            "--project-trust" => {
                harness.default_project_trust = DefaultProjectTrust::parse_str(next(i)?)?;
                trust_explicit = true;
                i += 2;
            }
            "--permission-mode" => {
                harness.permission_mode = PermissionMode::parse_str(next(i)?)?;
                permission_explicit = true;
                i += 2;
            }
            "--bypass-permissions" | "--dangerously-skip-permissions" => {
                harness.permission_mode = PermissionMode::Bypass;
                explicit_bypass = true;
                permission_explicit = true;
                i += 1;
            }
            "--non-interactive" => {
                harness.non_interactive = true;
                i += 1;
            }
            "--cache-retention" => {
                cache_retention = CacheRetention::parse_str(next(i)?)?;
                i += 2;
            }
            _ => {
                rest.push(args[i].clone());
                i += 1;
            }
        }
    }

    if bypass_implies_trust && explicit_bypass && harness.trust_override.is_none() {
        harness.trust_override = Some(true);
    }

    harness.model = SystemPromptModel {
        id: model_id.clone(),
        name: model_id.clone(),
        provider: provider_name.clone(),
    };

    if skill_tools {
        if harness.selected_tools.is_empty() {
            harness.selected_tools.push("read".into());
        }
        harness.selected_tools.extend(
            crate::tools::ALL_TOOL_NAMES
                .iter()
                .filter(|n| n.starts_with("skill_"))
                .map(|n| n.to_string()),
        );
    }
    if let Some(mode) = adaptive_mode {
        let mut cfg = match adaptive_path {
            Some(path) => crate::adaptive::Adaptive::load(&mode, &path, pin.as_deref(), fallback)?,
            None if pin.is_some() || fallback => {
                return Err("pin and fallback require --adaptive-catalog".into());
            }
            None => crate::adaptive::Adaptive::new(&mode)?,
        };
        cfg.require_json = adaptive_json;
        cfg.options = semantic.unwrap_or_default();
        cfg.options.validate()?;
        harness.adaptive = Some(cfg);
    } else if semantic.is_some()
        || adaptive_path.is_some()
        || adaptive_json
        || pin.is_some()
        || fallback
    {
        return Err("adaptive options require --adaptive".into());
    }
    if !trusted_skill_servers.is_empty() {
        if no_mcp {
            return Err("--trusted-skill-server cannot be used with --no-mcp".into());
        }
        if harness.trust_override == Some(false) {
            return Err("--trusted-skill-server cannot be used with --untrusted".into());
        }
        if harness.default_project_trust == DefaultProjectTrust::Never {
            return Err(
                "--trusted-skill-server cannot be used when --project-trust is never".into(),
            );
        }
        if harness.achl.is_some() {
            return Err("--trusted-skill-server is forbidden in ACHL mode".into());
        }
    }
    harness.trusted_skill_servers = trusted_skill_servers;
    if harness.background_agents {
        validate_background_agents(&harness)?;
    }
    Ok(CommonOptions {
        harness,
        api_url,
        api_key_env,
        model_id,
        provider_name,
        api_protocol,
        temperature,
        max_tokens,
        timeout_secs,
        max_retries,
        auto_retry,
        extra_headers,
        available_models,
        ca_file,
        cache_retention,
        no_shell,
        allow_shell,
        permission_explicit,
        trust_explicit,
        rest,
    })
}

fn validate_background_agents(harness: &HarnessConfig) -> Result<(), String> {
    if harness.achl.is_some() {
        return Err("--background-agents is forbidden in ACHL mode".into());
    }
    if harness.trust_override == Some(false) {
        return Err("--background-agents cannot be used with --untrusted".into());
    }
    if harness.default_project_trust == DefaultProjectTrust::Never {
        return Err("--background-agents cannot be used when --project-trust is never".into());
    }
    if harness.read_only {
        return Err("--background-agents cannot be used with --read-only".into());
    }
    if harness.lock_permissions {
        return Err("--background-agents cannot be used with --lock-permissions".into());
    }
    if !harness.command_wrapper.is_empty() {
        return Err("--background-agents cannot be used with command_wrapper".into());
    }
    Ok(())
}

/// Why one `wss-serve` client could read another's files (D-67, D-76). Every client answers
/// its own permission prompts, so a shell tool, file tools outside the workspace, or a
/// sessions dir inside the workspace each defeat the per-client session dirs / unguessable
/// session names. A `--client-wrapper` is where shell isolation happens, so it silences
/// the shell warning; file tools still run in-process, hence the workspace warnings.
pub fn wss_isolation_warnings(
    h: &HarnessConfig,
    clients: usize,
    client_workspaces: Option<&Path>,
    wrapper: bool,
) -> Vec<String> {
    let mut out = Vec::new();
    let shell = |t: &String| t == "bash" || t == "powershell";
    if (h.selected_tools.is_empty() && !h.read_only || h.selected_tools.iter().any(shell))
        && !(clients > 1 && wrapper)
    {
        out.push(
            "shell tools are enabled: any client can read every file this process can, including other clients' sessions (use --no-shell, or --client-wrapper with several clients)".to_owned(),
        );
    }
    if h.allow_outside_cwd {
        out.push(
            "file tools may leave the workspace (--allow-outside-cwd): any client can read other clients' files and sessions".to_owned(),
        );
    }
    if clients > 1 && client_workspaces.is_none() {
        out.push(
            "several clients share one workspace (--cwd): they can read and overwrite each other's files (use --client-workspaces)".to_owned(),
        );
    }
    let key = |p: &Path| {
        let p = std::path::absolute(p).unwrap_or_else(|_| p.to_path_buf());
        PathBuf::from(crate::agent::skills::canonical_key(&p))
    };
    // With --client-workspaces every client root lies under that dir.
    if let Some(dir) = h.base_sessions_dir()
        && key(&dir).starts_with(key(client_workspaces.unwrap_or(&h.cwd)))
    {
        out.push(format!(
            "sessions dir {} is inside the workspace: file tools can list and read other clients' sessions (put --session outside it)",
            dir.display()
        ));
    }
    out
}

fn apply_shell_flags(harness: &mut HarnessConfig, no_shell: bool, allow_shell: bool) {
    if no_shell {
        if harness.selected_tools.is_empty() {
            let base = if harness.read_only {
                READ_ONLY_TOOLS
            } else {
                DEFAULT_CODING_TOOLS
            };
            harness.selected_tools = base.iter().map(|s| (*s).to_owned()).collect();
        }
        harness.selected_tools.retain(|t| {
            !matches!(
                t.as_str(),
                "bash" | "powershell" | "shell_output" | "shell_kill"
            )
        });
        return;
    }
    if allow_shell
        && !harness.read_only
        && !harness.selected_tools.is_empty()
        && !harness
            .selected_tools
            .iter()
            .any(|t| t == "bash" || t == "powershell")
    {
        harness.selected_tools.push("bash".into());
    }
}

fn build_provider_config(common: &CommonOptions) -> Result<OpenAiCompatibleConfig, String> {
    let base_url = common
        .api_url
        .clone()
        .ok_or_else(|| "Missing --api-url (or OPENAI_BASE_URL)".to_owned())?;
    let mut cfg = OpenAiCompatibleConfig::new(base_url, common.model_id.clone());
    cfg.provider_name = common.provider_name.clone();
    cfg.api_protocol = common.api_protocol;
    cfg.temperature = common.temperature;
    cfg.max_tokens = common.max_tokens;
    cfg.context_window = common.harness.context_window;
    cfg.timeout = std::time::Duration::from_secs(common.timeout_secs);
    cfg.apply_timeout_env()?;
    cfg.max_retries = common.max_retries;
    cfg.auto_retry = common.auto_retry;
    cfg.extra_headers = common.extra_headers.clone();
    cfg.available_models = common.available_models.clone();
    cfg.api_key = std::env::var(&common.api_key_env).ok();
    cfg.ca_file = common.ca_file.clone();
    cfg.cache_retention = common.cache_retention;
    Ok(cfg)
}

fn parse_inspect(args: &[String]) -> Result<Command, String> {
    let mut common = parse_common(args)?;
    let mut json = false;
    for r in common.rest {
        if r == "--json" {
            json = true;
        } else {
            return Err(format!("Unexpected inspect argument: {r}"));
        }
    }
    apply_shell_flags(&mut common.harness, common.no_shell, common.allow_shell);
    Ok(Command::Inspect {
        harness: common.harness,
        json,
    })
}

fn parse_skills(args: &[String]) -> Result<Command, String> {
    let common = parse_common(args)?;
    let mut json = false;
    let mut positional = Vec::new();
    for r in common.rest {
        if r == "--json" {
            json = true;
        } else if r.starts_with('-') {
            return Err(format!("Unknown skills flag: {r}"));
        } else {
            positional.push(r);
        }
    }
    let action = match positional.first().map(String::as_str) {
        None | Some("list") => SkillsAction::List,
        Some("validate") => SkillsAction::Validate,
        Some("show") => {
            let Some(name) = positional.get(1) else {
                return Err("skills show requires <NAME>".into());
            };
            SkillsAction::Show { name: name.clone() }
        }
        Some(other) => {
            return Err(format!(
                "Unknown skills subcommand {other:?} (expected list, validate, or show)"
            ));
        }
    };
    Ok(Command::Skills {
        harness: common.harness,
        action,
        json,
    })
}

fn parse_trust(args: &[String]) -> Result<Command, String> {
    let common = parse_common(args)?;
    let mut json = false;
    let mut positional = Vec::new();
    for r in common.rest {
        if r == "--json" {
            json = true;
        } else if r.starts_with('-') {
            return Err(format!("Unknown trust flag: {r}"));
        } else {
            positional.push(r);
        }
    }
    let action = match positional.first().map(String::as_str) {
        None | Some("status") => TrustAction::Status,
        Some("allow") | Some("trust") => TrustAction::Allow,
        Some("deny") | Some("untrust") => TrustAction::Deny,
        Some("reset") | Some("clear") => TrustAction::Reset,
        Some(other) => {
            return Err(format!(
                "Unknown trust subcommand {other:?} (expected status, allow, deny, or reset)"
            ));
        }
    };
    Ok(Command::Trust {
        harness: common.harness,
        action,
        json,
    })
}

fn parse_chat(args: &[String]) -> Result<Command, String> {
    let mut common = parse_common(args)?;
    if let Some(unexpected) = common.rest.first() {
        return Err(format!("Unexpected chat argument: {unexpected}"));
    }
    apply_shell_flags(&mut common.harness, common.no_shell, common.allow_shell);
    let provider = build_provider_config(&common)?;
    Ok(Command::Chat {
        harness: common.harness,
        provider,
    })
}

fn parse_run(args: &[String]) -> Result<Command, String> {
    let mut achl_assignment: Option<PathBuf> = None;
    let mut achl_package: Option<PathBuf> = None;
    let mut has_rpc = false;
    let mut cwd_override: Option<PathBuf> = None;
    let mut j = 0;
    while j < args.len() {
        match args[j].as_str() {
            "--achl-assignment" => {
                let val = args
                    .get(j + 1)
                    .ok_or_else(|| "Flag --achl-assignment requires a value".to_owned())?;
                achl_assignment = Some(PathBuf::from(val));
                j += 2;
            }
            "--achl-package" => {
                let val = args
                    .get(j + 1)
                    .ok_or_else(|| "Flag --achl-package requires a value".to_owned())?;
                achl_package = Some(PathBuf::from(val));
                j += 2;
            }
            "--rpc" => {
                has_rpc = true;
                j += 1;
            }
            "--cwd" => {
                let val = args
                    .get(j + 1)
                    .ok_or_else(|| "Flag --cwd requires a value".to_owned())?;
                cwd_override = Some(PathBuf::from(val));
                j += 2;
            }
            _ => {
                j += 1;
            }
        }
    }

    if achl_assignment.is_some() || achl_package.is_some() {
        if !has_rpc {
            return Err("ACHL flags require run --rpc".to_owned());
        }
        let (Some(assign_path), Some(pkg_dir)) = (achl_assignment, achl_package) else {
            return Err(
                "Both --achl-assignment and --achl-package are required together".to_owned(),
            );
        };
        // Strict flag allowlist in ACHL mode (rejects all unlisted flags including --flag=val forms).
        let mut k = 0;
        while k < args.len() {
            match args[k].as_str() {
                "--rpc" => k += 1,
                "--achl-assignment" | "--achl-package" | "--cwd" => {
                    if args.get(k + 1).is_none() {
                        return Err(format!("Flag {} requires a value", args[k]));
                    }
                    k += 2;
                }
                other => {
                    return Err(format!("Flag {other} is forbidden in ACHL mode"));
                }
            }
        }
        const FORBIDDEN_ENVS: &[&str] = &[
            "OPENAI_BASE_URL",
            "AGENT_API_URL",
            "AGENT_MODEL",
            "AGENT_PROVIDER",
            "AGENT_API_PROTOCOL",
            "AGENT_API_KEY_ENV",
            "AGENT_EXTRA_HEADERS",
            "AGENT_BYPASS_PERMISSIONS",
            "AGENT_PERMISSION_MODE",
            "AGENT_TRUST_PROJECT",
            "AGENT_PROJECT_TRUST",
            "AGENT_MCP_SERVERS_JSON",
            "AGENT_MODELS_JSON",
            "AGENT_DEFER_TOOLS",
            "OPENAI_API_KEY",
            "ANTHROPIC_API_KEY",
            "DEEPSEEK_API_KEY",
            "ZAI_API_KEY",
            "GOOGLE_API_KEY",
            "AZURE_OPENAI_API_KEY",
            "HTTP_PROXY",
            "HTTPS_PROXY",
            "ALL_PROXY",
            "http_proxy",
            "https_proxy",
            "all_proxy",
        ];
        for key in FORBIDDEN_ENVS {
            if std::env::var(key).is_ok_and(|v| !v.trim().is_empty()) {
                return Err(format!(
                    "Environment override {key} is forbidden in ACHL mode"
                ));
            }
        }

        let launch =
            crate::achl::load_launch(&assign_path, &pkg_dir).map_err(|e| e.code().to_owned())?;
        let route = launch
            .route()
            .ok_or_else(|| crate::achl::LaunchError::InvalidRoute.code().to_owned())?
            .clone();

        let mut provider =
            OpenAiCompatibleConfig::new(route.proxy_url.clone(), route.model_id.clone());
        provider.provider_name = route.provider.clone();
        provider.api_protocol = ApiProtocol::OpenaiCompletions;
        provider.context_window = route.context_window;
        provider.max_tokens = Some(route.max_tokens);
        provider.auto_retry = false;
        provider.max_retries = 0;
        provider.proxy = crate::net::ProxyConfig::default();
        crate::achl::validate_profile(&launch, &provider.active_model_spec())
            .map_err(|e| e.code().to_owned())?;
        if let Some(ref grant_env) = route.scoped_grant_env {
            provider.api_key = Some(
                std::env::var(grant_env)
                    .ok()
                    .filter(|v| !v.trim().is_empty())
                    .ok_or("missing scoped grant")?,
            );
        }

        // Do NOT inject "read" when a launch is MCP-only; Harness::new clears builtins when empty.
        let selected_tools: Vec<String> = launch
            .active_tools()
            .iter()
            .chain(launch.deferred_tools().iter())
            .filter(|t| !t.starts_with("mcp__"))
            .cloned()
            .collect();
        let deferred_tools: Vec<String> = launch
            .deferred_tools()
            .iter()
            .filter(|t| !t.starts_with("mcp__"))
            .cloned()
            .collect();

        let mut harness = HarnessConfig::default();
        if let Some(cwd) = cwd_override {
            harness.cwd = cwd;
        }
        harness.agent_dir = None;
        harness.session_path = None;
        harness.include_default_skills = false;
        harness.load_instructions = false;
        harness.auto_discover_mcp = false;
        harness.auto_compaction = false;
        harness.mcp_servers = launch.mcp_servers().to_vec();
        harness.selected_tools = selected_tools;
        harness.deferred_tools = deferred_tools;
        harness.trust_override = Some(false);
        harness.default_project_trust = DefaultProjectTrust::Never;
        harness.permission_mode = PermissionMode::Ask;
        harness.non_interactive = true;
        harness.lock_permissions = true;
        harness.max_turns = Some(launch.limits().turns);
        harness.context_window = route.context_window;
        harness.model = SystemPromptModel {
            id: route.model_id,
            name: route.profile_id,
            provider: route.provider,
        };
        harness.achl = Some(std::sync::Arc::new(launch));

        return Ok(Command::Run {
            harness,
            provider,
            format: OutputFormat::Jsonl,
            rpc: true,
            prompt: None,
        });
    }

    let mut common = parse_common(args)?;
    let mut format = OutputFormat::Text;
    let mut rpc = false;
    let mut prompt_parts = Vec::new();
    let mut i = 0;
    while i < common.rest.len() {
        match common.rest[i].as_str() {
            "--format" => {
                let val = common
                    .rest
                    .get(i + 1)
                    .ok_or_else(|| "--format requires text or jsonl".to_owned())?;
                format = match val.as_str() {
                    "text" => OutputFormat::Text,
                    "jsonl" => OutputFormat::Jsonl,
                    other => return Err(format!("Invalid --format {other:?}")),
                };
                i += 2;
            }
            "--rpc" => {
                rpc = true;
                i += 1;
            }
            other if other.starts_with('-') => {
                return Err(format!("Unknown run flag: {other}"));
            }
            other => {
                prompt_parts.push(other.to_owned());
                i += 1;
            }
        }
    }
    apply_shell_flags(&mut common.harness, common.no_shell, common.allow_shell);
    let provider = build_provider_config(&common)?;
    let prompt = if prompt_parts.is_empty() {
        None
    } else {
        Some(prompt_parts.join(" "))
    };
    Ok(Command::Run {
        harness: common.harness,
        provider,
        format,
        rpc,
        prompt,
    })
}

fn parse_wss_serve(args: &[String]) -> Result<Command, String> {
    let mut common = parse_common_with(args, false)?;
    // Remote-safe defaults (D-5): ask for tools and workspace trust unless explicitly set.
    if !common.permission_explicit {
        common.harness.permission_mode = PermissionMode::Ask;
    }
    if !common.trust_explicit {
        common.harness.default_project_trust = DefaultProjectTrust::Ask;
    }
    let mut listen: SocketAddr = "127.0.0.1:8443".parse().unwrap();
    let mut cert_file = None;
    let mut key_file = None;
    let mut token_file = None;
    let mut client_workspaces = None;
    let mut client_wrapper = Vec::new();
    let mut limits = WssLimits::default();
    if std::env::var("AGENT_LOCK_PERMISSIONS").is_ok_and(|v| {
        matches!(
            v.trim().to_ascii_lowercase().as_str(),
            "1" | "true" | "yes" | "on"
        )
    }) {
        common.harness.lock_permissions = true;
    }
    let mut i = 0;
    while i < common.rest.len() {
        let arg = common.rest[i].as_str();
        let next = |idx: usize| -> Result<&str, String> {
            common
                .rest
                .get(idx + 1)
                .map(String::as_str)
                .ok_or_else(|| format!("Flag {arg} requires a value"))
        };
        match arg {
            "--listen" => {
                listen = next(i)?
                    .parse()
                    .map_err(|e| format!("Invalid --listen address: {e}"))?;
                i += 2;
            }
            "--tls-cert" => {
                cert_file = Some(PathBuf::from(next(i)?));
                i += 2;
            }
            "--tls-key" => {
                key_file = Some(PathBuf::from(next(i)?));
                i += 2;
            }
            "--token-file" => {
                token_file = Some(PathBuf::from(next(i)?));
                i += 2;
            }
            "--client-workspaces" => {
                client_workspaces = Some(PathBuf::from(next(i)?));
                i += 2;
            }
            "--client-wrapper" => {
                // Plain whitespace split, no shell parsing.
                client_wrapper = next(i)?.split_whitespace().map(str::to_owned).collect();
                if client_wrapper.is_empty() {
                    return Err("--client-wrapper must not be empty".to_owned());
                }
                i += 2;
            }
            "--lock-permissions" => {
                common.harness.lock_permissions = true;
                i += 1;
            }
            "--max-connections" => {
                limits.max_connections = next(i)?
                    .parse::<usize>()
                    .ok()
                    .filter(|n| *n > 0)
                    .ok_or("--max-connections must be a positive integer")?;
                i += 2;
            }
            "--resume-grace-secs" => {
                let secs = next(i)?
                    .parse::<u64>()
                    .map_err(|_| "--resume-grace-secs must be a non-negative integer")?;
                limits.resume_grace = std::time::Duration::from_secs(secs);
                i += 2;
            }
            "--idle-timeout-secs" => {
                let secs = next(i)?
                    .parse::<u64>()
                    .ok()
                    .filter(|n| *n > 0)
                    .ok_or("--idle-timeout-secs must be a positive integer")?;
                limits.idle_timeout = std::time::Duration::from_secs(secs);
                i += 2;
            }
            "--ping-interval-secs" => {
                let secs = next(i)?
                    .parse::<u64>()
                    .ok()
                    .filter(|n| *n > 0)
                    .ok_or("--ping-interval-secs must be a positive integer")?;
                limits.ping_interval = std::time::Duration::from_secs(secs);
                i += 2;
            }
            other => return Err(format!("Unknown wss-serve argument: {other}")),
        }
    }
    apply_shell_flags(&mut common.harness, common.no_shell, common.allow_shell);
    if common.harness.background_agents {
        validate_background_agents(&common.harness)?;
        if !client_wrapper.is_empty() {
            return Err("--background-agents cannot be used with --client-wrapper".into());
        }
    }
    if !common.harness.trusted_skill_servers.is_empty() && !client_wrapper.is_empty() {
        return Err("--trusted-skill-server cannot be used with --client-wrapper".into());
    }
    let provider = build_provider_config(&common)?;
    Ok(Command::WssServe {
        listen,
        cert_file: cert_file.ok_or_else(|| "Missing --tls-cert".to_owned())?,
        key_file: key_file.ok_or_else(|| "Missing --tls-key".to_owned())?,
        token_file: token_file.ok_or_else(|| "Missing --token-file".to_owned())?,
        client_workspaces,
        client_wrapper,
        harness: common.harness,
        provider,
        limits,
    })
}

/// Provider error text carried on an assistant message whose stop reason is `Error`.
fn assistant_error_text(metadata: &Fields) -> &str {
    metadata
        .get("errorMessage")
        .and_then(|v| v.as_str())
        .unwrap_or("unknown error")
}

async fn stream_events_to_terminal(
    mut ev_rx: mpsc::UnboundedReceiver<AgentEvent>,
    format: OutputFormat,
) {
    let mut stdout = io::stdout();
    let mut stderr = io::stderr();
    while let Some(ev) = ev_rx.recv().await {
        match format {
            OutputFormat::Jsonl => {
                let _ = writeln!(stdout, "{}", serde_json::to_string(&ev).unwrap());
                let _ = stdout.flush();
            }
            OutputFormat::Text => match &ev {
                AgentEvent::MessageUpdate {
                    assistant_message_event,
                    ..
                } => {
                    if assistant_message_event["type"] == "text_delta"
                        && let Some(delta) = assistant_message_event["delta"].as_str()
                    {
                        let _ = write!(stdout, "{delta}");
                        let _ = stdout.flush();
                    }
                }
                AgentEvent::AdaptiveProgress { family, stage, .. } => {
                    let _ = writeln!(stderr, "[adaptive:{family}] {stage}");
                }
                AgentEvent::ToolExecutionStart { tool_name, .. } => {
                    let _ = writeln!(stderr, "[tool:start] {tool_name}");
                }
                AgentEvent::ToolExecutionEnd {
                    tool_name,
                    is_error,
                    ..
                } => {
                    let status = if *is_error { "error" } else { "ok" };
                    let _ = writeln!(stderr, "[tool:{status}] {tool_name}");
                }
                AgentEvent::MessageEnd { message } => {
                    if let Message::Assistant { content, .. } = message
                        && content.iter().any(|b| matches!(b, Block::Text { .. }))
                    {
                        let _ = writeln!(stdout);
                    }
                }
                _ => {}
            },
        }
    }
}

fn execute_skills(harness: HarnessConfig, action: SkillsAction, json_out: bool) -> ExitCode {
    let h = match Harness::new(harness) {
        Ok(h) => h,
        Err(err) => {
            eprintln!("skills init failed: {err}");
            return ExitCode::FAILURE;
        }
    };
    let info = h.inspect();
    match action {
        SkillsAction::List => {
            if json_out {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json!({
                        "skills": info.skills,
                        "diagnostics": info.diagnostics,
                    }))
                    .unwrap()
                );
            } else {
                println!("skills ({}):", info.skills.len());
                for s in &info.skills {
                    println!(
                        "  - {} [{}] ({}): {}",
                        s.name,
                        s.source,
                        s.file_path.display(),
                        s.description
                    );
                }
                if !info.diagnostics.is_empty() {
                    println!("diagnostics ({}):", info.diagnostics.len());
                    for d in &info.diagnostics {
                        println!("  - [{:?}] {}: {}", d.kind, d.path.display(), d.message);
                    }
                }
            }
            ExitCode::SUCCESS
        }
        SkillsAction::Validate => {
            let valid = info.diagnostics.is_empty();
            if json_out {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json!({
                        "valid": valid,
                        "skillCount": info.skills.len(),
                        "diagnostics": info.diagnostics,
                    }))
                    .unwrap()
                );
            } else if valid {
                println!("ok: {} skill(s) valid, 0 diagnostics", info.skills.len());
            } else {
                for d in &info.diagnostics {
                    eprintln!("[{:?}] {}: {}", d.kind, d.path.display(), d.message);
                }
            }
            if valid {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            }
        }
        SkillsAction::Show { name } => {
            let cmd = format!("/skill:{name}");
            match expand_skill_command(&cmd, &info.skills) {
                Ok(Some(expanded)) => {
                    println!("{expanded}");
                    ExitCode::SUCCESS
                }
                Ok(None) => {
                    eprintln!("skill not found: {name}");
                    ExitCode::FAILURE
                }
                Err(err) => {
                    eprintln!("failed to read skill {name}: {err}");
                    ExitCode::FAILURE
                }
            }
        }
    }
}

fn execute_trust(harness: HarnessConfig, action: TrustAction, json_out: bool) -> ExitCode {
    let cwd = std::fs::canonicalize(&harness.cwd).unwrap_or_else(|_| harness.cwd.clone());
    let store = ProjectTrustStore::default_store(harness.agent_dir.as_deref());
    match action {
        TrustAction::Allow | TrustAction::Deny | TrustAction::Reset => {
            let Some(ref st) = store else {
                eprintln!("trust failed: cannot locate agent directory or HOME for trust.json");
                return ExitCode::FAILURE;
            };
            let val = match action {
                TrustAction::Allow => Some(true),
                TrustAction::Deny => Some(false),
                TrustAction::Reset | TrustAction::Status => None,
            };
            if let Err(err) = st.set(&cwd, val) {
                eprintln!("trust update failed: {err}");
                return ExitCode::FAILURE;
            }
        }
        TrustAction::Status => {}
    }

    let (decision, diagnostics) = resolve_project_trust(
        &cwd,
        harness.agent_dir.as_deref(),
        harness.trust_override,
        harness.default_project_trust,
    );
    if json_out {
        println!(
            "{}",
            serde_json::to_string_pretty(&json!({
                "cwd": cwd,
                "decision": decision,
                "diagnostics": diagnostics,
            }))
            .unwrap()
        );
    } else {
        println!(
            "cwd: {}\ntrusted: {} (source: {}, hasProjectResources: {})",
            cwd.display(),
            decision.trusted,
            decision.source,
            decision.has_project_resources
        );
        if let Some(ref sp) = decision.store_path {
            println!("store: {}", sp.display());
        }
        for r in &decision.gated_resources {
            println!("  - resource: {r}");
        }
    }
    ExitCode::SUCCESS
}

async fn execute_chat(
    harness_cfg: HarnessConfig,
    provider_cfg: OpenAiCompatibleConfig,
    cancel: CancellationToken,
) -> ExitCode {
    let mut h = match Harness::new(harness_cfg) {
        Ok(h) => h,
        Err(err) => {
            eprintln!("chat init failed: {err}");
            return ExitCode::FAILURE;
        }
    };
    if let Err(err) = h.connect_mcp().await {
        eprintln!("mcp init failed: {err}");
        return ExitCode::FAILURE;
    }
    let mut p = OpenAiCompatibleProvider::new(provider_cfg);

    eprintln!(
        "Lightweight coding-agent REPL (cwd: {}, tools: {}, skills: {}). Type /exit to quit.",
        h.workspace().root().display(),
        h.registry().selected_names().join(","),
        h.skills().len()
    );

    let (line_tx, mut line_rx) = mpsc::channel::<String>(8);
    std::thread::spawn(move || {
        let stdin = io::stdin();
        for line in stdin.lock().lines() {
            match line {
                Ok(text) => {
                    if line_tx.blocking_send(text).is_err() {
                        break;
                    }
                }
                Err(_) => break,
            }
        }
    });

    loop {
        eprint!("> ");
        let _ = io::stderr().flush();
        let next = tokio::select! {
            biased;
            _ = cancel.cancelled() => break,
            res = line_rx.recv() => res,
        };
        let Some(raw) = next else {
            break;
        };
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            continue;
        }
        match trimmed {
            "/exit" | "/quit" => break,
            "/skills" => {
                for s in h.skills() {
                    println!("- {}: {}", s.name, s.description);
                }
                continue;
            }
            "/commands" => {
                for c in h.commands() {
                    println!("- /{} ({}): {}", c.name, c.source, c.description);
                }
                continue;
            }
            "/state" => {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&h.state_snapshot()).unwrap()
                );
                continue;
            }
            "/context" => {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json!({
                        "context": h.context_breakdown(),
                        "cacheStats": h.cache_stats(),
                        "projectTrust": h.project_trust(),
                        "toolExecutionMode": h.config().tool_execution_mode,
                    }))
                    .unwrap()
                );
                continue;
            }
            "/plan" => {
                println!("{}", render_plan_markdown(&h.plan()));
                continue;
            }
            "/compact" => {
                let res = h.compact_with_provider(&mut p, None, cancel.clone()).await;
                println!(
                    "compacted={} mode={} removed={} tokens={}->{}",
                    res.compacted,
                    res.mode,
                    res.removed_messages,
                    res.before_tokens,
                    res.after_tokens
                );
                continue;
            }
            "/reset" => {
                h.reset();
                println!("conversation reset");
                continue;
            }
            s if s.starts_with("/model ") => {
                let target = s.strip_prefix("/model ").unwrap().trim();
                let spec = p
                    .available_models()
                    .into_iter()
                    .find(|m| m.id == target)
                    .unwrap_or_else(|| ModelSpec {
                        id: target.to_owned(),
                        name: target.to_owned(),
                        provider: h.state_snapshot().model.provider,
                        base_url: None,
                        api_key_env: None,
                        api_protocol: p.config().api_protocol,
                        context_window: h.config().context_window,
                        max_tokens: p.config().max_tokens,
                        reasoning: false,
                        cost_input_per_m: p.config().cost_input_per_m,
                        cost_output_per_m: p.config().cost_output_per_m,
                        cost_cache_read_per_m: p.config().cost_cache_read_per_m,
                        cost_cache_write_per_m: p.config().cost_cache_write_per_m,
                        cache_retention: Some(p.config().cache_retention),
                    });
                match h.set_model(&mut p, spec) {
                    Ok(()) => println!("switched model to {}", h.state_snapshot().model.id),
                    Err(err) => eprintln!("model switch failed: {err}"),
                }
                continue;
            }
            s if s.starts_with("/thinking ") => {
                let lvl = s.strip_prefix("/thinking ").unwrap().trim();
                match h.set_thinking_level(lvl) {
                    Ok(()) => println!("thinking={}", h.state_snapshot().thinking_level),
                    Err(err) => eprintln!("thinking error: {err}"),
                }
                continue;
            }
            _ => {}
        }

        let (ev_tx, ev_rx) = mpsc::unbounded_channel::<AgentEvent>();
        let printer = tokio::spawn(stream_events_to_terminal(ev_rx, OutputFormat::Text));
        let turn_res = h.prompt(trimmed, &mut p, Some(ev_tx), cancel.clone()).await;
        let _ = printer.await;
        if let Err(err) = turn_res {
            eprintln!("error: {err}");
        }
    }

    ExitCode::SUCCESS
}

#[cfg(test)]
mod trusted_skill_server_tests {
    use super::*;

    fn s(args: &[&str]) -> Vec<String> {
        args.iter().map(|a| (*a).to_owned()).collect()
    }

    #[test]
    fn trusted_skill_server_flag_rules() {
        let empty = parse_common(&s(&[])).unwrap();
        assert!(empty.harness.trusted_skill_servers.is_empty());

        let parsed = parse_common(&s(&[
            "--trusted-skill-server",
            "alpha",
            "--trusted-skill-server",
            "beta",
            "--trusted-skill-server",
            "alpha",
        ]))
        .unwrap();
        assert_eq!(parsed.harness.trusted_skill_servers, vec!["alpha", "beta"]);

        assert!(parse_common(&s(&["--trusted-skill-server", ""])).is_err());
        assert!(parse_common(&s(&["--trusted-skill-server", "a/b"])).is_err());
        assert!(parse_common(&s(&["--trusted-skill-server", ".hidden"])).is_err());
        assert!(parse_common(&s(&["--trusted-skill-server", "alpha", "--no-mcp"])).is_err());
        assert!(parse_common(&s(&["--no-mcp", "--trusted-skill-server", "alpha"])).is_err());
        assert!(parse_common(&s(&["--trusted-skill-server", "alpha", "--untrusted"])).is_err());
        assert!(
            parse_common(&s(&[
                "--trusted-skill-server",
                "alpha",
                "--project-trust",
                "never"
            ]))
            .is_err()
        );
        assert!(
            parse_run(&s(&[
                "--rpc",
                "--achl-assignment",
                "a.json",
                "--achl-package",
                "pkg",
                "--trusted-skill-server",
                "alpha"
            ]))
            .is_err()
        );
    }

    #[test]
    fn background_agents_flag_rules() {
        let default = parse_common(&s(&[])).unwrap();
        assert!(!default.harness.background_agents);

        let enabled = parse_common(&s(&["--background-agents"])).unwrap();
        assert!(enabled.harness.background_agents);

        assert!(parse_common(&s(&["--background-agents", "--untrusted"])).is_err());
        assert!(
            parse_common(&s(&["--background-agents", "--project-trust", "never"])).is_err()
        );
        assert!(parse_common(&s(&["--background-agents", "--read-only"])).is_err());
        assert!(
            parse_wss_serve(&s(&[
                "--background-agents",
                "--lock-permissions",
                "--api-url",
                "http://127.0.0.1:9",
                "--tls-cert",
                "c.pem",
                "--tls-key",
                "k.pem",
                "--token-file",
                "t.txt",
            ]))
            .is_err()
        );
        assert!(
            parse_wss_serve(&s(&[
                "--background-agents",
                "--client-wrapper",
                "wrap",
                "--api-url",
                "http://127.0.0.1:9",
                "--tls-cert",
                "c.pem",
                "--tls-key",
                "k.pem",
                "--token-file",
                "t.txt",
            ]))
            .is_err()
        );
        assert!(
            parse_run(&s(&[
                "--rpc",
                "--achl-assignment",
                "a.json",
                "--achl-package",
                "pkg",
                "--background-agents",
            ]))
            .is_err()
        );
    }
}
