use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64_STANDARD;
use rust_lightweight_agent::agent::jobs::JobManager;
use rust_lightweight_agent::agent::prompt::SystemPromptModel;
use rust_lightweight_agent::agent::tools::ToolExecutionMode;
use rust_lightweight_agent::agent::types::{AgentEvent, Block, Message, StopReason};
use rust_lightweight_agent::harness::{DEFAULT_MAX_TURNS, Harness, HarnessConfig, QueueMode};
use rust_lightweight_agent::provider::{
    ApiProtocol, CacheRetention, ModelSpec, OpenAiCompatibleConfig, OpenAiCompatibleProvider,
};
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpListener;
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new(prefix: &str) -> Self {
        static SERIAL: AtomicU64 = AtomicU64::new(0);
        let dir = std::env::temp_dir().join(format!(
            "agent-harness-{prefix}-{}-{}",
            std::process::id(),
            SERIAL.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&dir).unwrap();
        Self { path: dir }
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

async fn start_mock_openai_server(
    turns: Vec<Vec<Value>>,
) -> (String, tokio::sync::oneshot::Receiver<Vec<Value>>) {
    start_mock_openai_server_with(turns.into_iter().map(Ok).collect()).await
}

/// `Err(body)` answers that request with HTTP 400 and `body`.
async fn start_mock_openai_server_with(
    turns: Vec<Result<Vec<Value>, String>>,
) -> (String, tokio::sync::oneshot::Receiver<Vec<Value>>) {
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let addr = listener.local_addr().unwrap();
    let (req_tx, req_rx) = tokio::sync::oneshot::channel();

    tokio::spawn(async move {
        let mut recorded_requests = Vec::new();
        for turn in turns {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut reader = BufReader::new(&mut socket);
            let mut content_length = 0usize;
            loop {
                let mut line = String::new();
                let n = reader.read_line(&mut line).await.unwrap();
                if n == 0 || line == "\r\n" {
                    break;
                }
                if let Some((k, v)) = line.split_once(':')
                    && k.trim().eq_ignore_ascii_case("content-length")
                {
                    content_length = v.trim().parse().unwrap_or(0);
                }
            }
            let mut body_buf = vec![0u8; content_length];
            reader.read_exact(&mut body_buf).await.unwrap();
            let parsed: Value = serde_json::from_slice(&body_buf).unwrap();
            recorded_requests.push(parsed);

            let resp = match turn {
                Ok(sse_chunks) => {
                    let mut body = String::new();
                    for chunk in sse_chunks {
                        body.push_str(&format!("data: {chunk}\n\n"));
                    }
                    body.push_str("data: [DONE]\n\n");
                    format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        body.len(),
                        body
                    )
                }
                Err(body) => format!(
                    "HTTP/1.1 400 Bad Request\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    body.len(),
                    body
                ),
            };
            socket.write_all(resp.as_bytes()).await.unwrap();
            socket.shutdown().await.unwrap();
        }
        let _ = req_tx.send(recorded_requests);
    });

    (format!("http://{addr}"), req_rx)
}

/// Serves each entry verbatim as a full HTTP response, one connection per entry.
async fn start_mock_server_raw(responses: Vec<String>) -> String {
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        for resp in responses {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut reader = BufReader::new(&mut socket);
            let mut content_length = 0usize;
            loop {
                let mut line = String::new();
                let n = reader.read_line(&mut line).await.unwrap();
                if n == 0 || line == "\r\n" {
                    break;
                }
                if let Some((k, v)) = line.split_once(':')
                    && k.trim().eq_ignore_ascii_case("content-length")
                {
                    content_length = v.trim().parse().unwrap_or(0);
                }
            }
            let mut body_buf = vec![0u8; content_length];
            reader.read_exact(&mut body_buf).await.unwrap();
            socket.write_all(resp.as_bytes()).await.unwrap();
            socket.shutdown().await.unwrap();
        }
    });
    format!("http://{addr}")
}

#[test]
fn complete_prefix_drops_unanswered_tool_call() {
    use rust_lightweight_agent::harness::complete_prefix_len;
    let user = Message::User {
        content: rust_lightweight_agent::agent::types::UserContent::Text("go".into()),
        metadata: Default::default(),
    };
    let call = |id: &str| Message::Assistant {
        content: vec![Block::ToolCall(
            rust_lightweight_agent::agent::types::ToolCall {
                id: id.into(),
                name: "read".into(),
                arguments: Default::default(),
                metadata: Default::default(),
            },
        )],
        stop_reason: rust_lightweight_agent::agent::types::StopReason::ToolUse,
        metadata: Default::default(),
    };
    let result = |id: &str| Message::ToolResult {
        tool_call_id: id.into(),
        tool_name: "read".into(),
        content: vec![],
        is_error: false,
        metadata: Default::default(),
    };
    let msgs = vec![user.clone(), call("tc1"), result("tc1"), call("tc2")];
    assert_eq!(complete_prefix_len(&msgs), 3);
    assert_eq!(complete_prefix_len(&[user]), 1);
    assert_eq!(complete_prefix_len(&[]), 0);
}

#[test]
fn default_config_caps_turns() {
    assert_eq!(HarnessConfig::default().max_turns, Some(DEFAULT_MAX_TURNS));
    assert_eq!(DEFAULT_MAX_TURNS, 200);
}

/// Cap cuts a tool-calling run short -> flag true; a later run that ends
/// naturally (text-only reply, no tool calls) on the same turn number -> false.
#[tokio::test]
async fn max_turns_reached_is_reported() {
    let tmp = TempDir::new("maxturns");
    fs::write(tmp.path.join("a.txt"), "hello").unwrap();
    let turns = vec![
        read_call_turn("c0", "a.txt"),
        read_call_turn("c1", "a.txt"),
        vec![json!({"choices":[{"delta":{"content":"done"},"finish_reason":"stop"}]})],
    ];
    let (base_url, rx) = start_mock_openai_server(turns).await;
    let mut harness = Harness::new(HarnessConfig {
        cwd: tmp.path.clone(),
        max_turns: Some(2),
        ..Default::default()
    })
    .unwrap();
    let mut provider = OpenAiCompatibleProvider::new(OpenAiCompatibleConfig::new(base_url, "mock"));

    harness
        .prompt("read it", &mut provider, None, CancellationToken::new())
        .await
        .unwrap();
    assert!(harness.max_turns_reached(), "cap cut the run short");
    assert!(harness.state_snapshot().max_turns_reached);

    harness
        .prompt("say done", &mut provider, None, CancellationToken::new())
        .await
        .unwrap();
    assert!(
        !harness.max_turns_reached(),
        "natural end on turn 1 of this run must not report the cap"
    );
    assert!(!harness.state_snapshot().max_turns_reached);

    // Two requests in the capped run, one in the natural-end run.
    assert_eq!(rx.await.unwrap().len(), 3);
}

#[tokio::test]
async fn harness_keeps_completed_turns_when_provider_fails_mid_run() {
    let tmp = TempDir::new("midfail");
    fs::write(tmp.path.join("a.txt"), "hello").unwrap();
    let session_file = tmp.path.join("session.jsonl");
    let sse = [
        json!({"choices":[{"delta":{"tool_calls":[{"index":0,"id":"tc1","type":"function","function":{"name":"read","arguments":"{\"path\":\"a.txt\"}"}}]}}]}),
        json!({"choices":[{"delta":{},"finish_reason":"tool_calls"}]}),
    ]
    .iter()
    .map(|c| format!("data: {c}\n\n"))
    .collect::<String>()
        + "data: [DONE]\n\n";
    let ok = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        sse.len(),
        sse
    );
    let bad =
        "HTTP/1.1 400 Bad Request\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_string();
    let base_url = start_mock_server_raw(vec![ok, bad]).await;

    let mut harness = Harness::new(HarnessConfig {
        cwd: tmp.path.clone(),
        session_path: Some(session_file.clone()),
        ..Default::default()
    })
    .unwrap();
    let mut cfg = OpenAiCompatibleConfig::new(base_url, "mock");
    cfg.max_retries = 0;
    let mut provider = OpenAiCompatibleProvider::new(cfg);
    let err = harness
        .prompt("go", &mut provider, None, CancellationToken::new())
        .await
        .unwrap_err();
    assert!(err.contains("400"), "{err}");

    let shape = |msgs: &[Message]| -> Vec<&'static str> {
        msgs.iter()
            .filter_map(|m| match m {
                Message::User { .. } => Some("user"),
                Message::Assistant { .. } => Some("assistant"),
                Message::ToolResult { .. } => Some("toolResult"),
                Message::System { .. } => None,
            })
            .collect()
    };
    assert_eq!(
        shape(harness.messages()),
        ["user", "assistant", "toolResult"]
    );

    let reloaded = Harness::new(HarnessConfig {
        cwd: tmp.path.clone(),
        session_path: Some(session_file),
        ..Default::default()
    })
    .unwrap();
    assert_eq!(
        shape(reloaded.messages()),
        ["user", "assistant", "toolResult"]
    );
}

#[tokio::test]
async fn harness_loads_instructions_skills_and_executes_multi_turn_code_edits() {
    let tmp = TempDir::new("e2e");
    let ws = tmp.path.join("workspace");
    fs::create_dir_all(ws.join(".agent").join("skills").join("code-review")).unwrap();
    fs::create_dir_all(ws.join("src")).unwrap();

    fs::write(ws.join("AGENTS.md"), "Always run checks on src/lib.rs.").unwrap();
    fs::write(
        ws.join(".agent").join("skills").join("code-review").join("SKILL.md"),
        "---\nname: code-review\ndescription: Inspect Rust code for issues\n---\nFollow workspace rules strictly.",
    )
    .unwrap();
    fs::write(
        ws.join("src").join("lib.rs"),
        "pub fn version() -> u32 {\r\n    1\r\n}\r\n",
    )
    .unwrap();

    let turns = vec![
        // Turn 1: find files
        vec![
            json!({"choices":[{"delta":{"tool_calls":[{"index":0,"id":"tc1","type":"function","function":{"name":"find","arguments":"{\"pattern\":\"*\"}"}}]}}]}),
            json!({"choices":[{"delta":{},"finish_reason":"tool_calls"}],"usage":{"prompt_tokens":100,"completion_tokens":20,"total_tokens":120}}),
        ],
        // Turn 2: read src/lib.rs
        vec![
            json!({"choices":[{"delta":{"tool_calls":[{"index":0,"id":"tc2","type":"function","function":{"name":"read","arguments":"{\"path\":\"src/lib.rs\"}"}}]}}]}),
            json!({"choices":[{"delta":{},"finish_reason":"tool_calls"}],"usage":{"prompt_tokens":140,"completion_tokens":15,"total_tokens":155}}),
        ],
        // Turn 3: edit src/lib.rs
        vec![
            json!({"choices":[{"delta":{"tool_calls":[{"index":0,"id":"tc3","type":"function","function":{"name":"edit","arguments":"{\"path\":\"src/lib.rs\",\"edits\":[{\"oldText\":\"1\",\"newText\":\"2\"}]}"}}]}}]}),
            json!({"choices":[{"delta":{},"finish_reason":"tool_calls"}],"usage":{"prompt_tokens":180,"completion_tokens":25,"total_tokens":205}}),
        ],
        // Turn 4: streamed text reply
        vec![
            json!({"choices":[{"delta":{"content":"Updated "}}]}),
            json!({"choices":[{"delta":{"content":"version to 2."},"finish_reason":"stop"}],"usage":{"prompt_tokens":220,"completion_tokens":10,"total_tokens":230}}),
        ],
    ];

    let (base_url, req_rx) = start_mock_openai_server(turns).await;
    let mut harness = Harness::new(HarnessConfig {
        cwd: ws.clone(),
        agent_dir: Some(tmp.path.join("agent-home")),
        model: SystemPromptModel {
            id: "mock-coder".into(),
            name: "Mock Coder".into(),
            provider: "mock".into(),
        },
        ..Default::default()
    })
    .unwrap();

    assert_eq!(harness.instructions().len(), 1);
    assert_eq!(harness.skills().len(), 1);
    assert!(harness.system_prompt().contains("<project_instructions"));
    assert!(harness.system_prompt().contains("<available_skills>"));

    let mut provider =
        OpenAiCompatibleProvider::new(OpenAiCompatibleConfig::new(base_url, "mock-coder"));
    let (ev_tx, mut ev_rx) = mpsc::unbounded_channel();
    let msgs = harness
        .prompt(
            "/skill:code-review update version to 2",
            &mut provider,
            Some(ev_tx),
            CancellationToken::new(),
        )
        .await
        .unwrap();

    // Verify expanded skill tag reached user prompt and tool calls worked
    let requests = req_rx.await.unwrap();
    assert_eq!(requests.len(), 4);
    let user_msg = requests[0]["messages"][1]["content"].as_str().unwrap();
    assert!(user_msg.contains("<skill name=\"code-review\""));
    assert!(user_msg.contains("Follow workspace rules strictly."));

    // Verify disk edit preserved CRLF
    assert_eq!(
        fs::read_to_string(ws.join("src").join("lib.rs")).unwrap(),
        "pub fn version() -> u32 {\r\n    2\r\n}\r\n"
    );

    // Verify streamed events & usage summation
    let mut deltas = String::new();
    let mut tool_starts = Vec::new();
    while let Ok(ev) = ev_rx.try_recv() {
        match ev {
            AgentEvent::MessageUpdate {
                assistant_message_event,
                ..
            } => {
                if assistant_message_event["type"] == "text_delta" {
                    deltas.push_str(assistant_message_event["delta"].as_str().unwrap());
                }
            }
            AgentEvent::ToolExecutionStart { tool_name, .. } => tool_starts.push(tool_name),
            _ => {}
        }
    }
    assert_eq!(deltas, "Updated version to 2.");
    assert_eq!(tool_starts, vec!["find", "read", "edit"]);
    assert_eq!(harness.usage().input, 100 + 140 + 180 + 220);
    assert_eq!(harness.usage().output, 20 + 15 + 25 + 10);
    assert!(matches!(
        msgs.last(),
        Some(Message::Assistant { content, .. })
            if matches!(content.first(), Some(Block::Text { text, .. }) if text == "Updated version to 2.")
    ));
}

#[tokio::test]
async fn harness_queues_follow_up_and_reset() {
    let tmp = TempDir::new("queues");
    let turns = vec![
        vec![json!({"choices":[{"delta":{"content":"First."},"finish_reason":"stop"}]})],
        vec![json!({"choices":[{"delta":{"content":"Follow-up."},"finish_reason":"stop"}]})],
    ];
    let (base_url, req_rx) = start_mock_openai_server(turns).await;
    let mut harness = Harness::new(HarnessConfig {
        cwd: tmp.path.clone(),
        follow_up_mode: QueueMode::All,
        ..Default::default()
    })
    .unwrap();
    harness.follow_up("then summarize");
    let mut provider = OpenAiCompatibleProvider::new(OpenAiCompatibleConfig::new(base_url, "mock"));
    let out = harness
        .prompt("start", &mut provider, None, CancellationToken::new())
        .await
        .unwrap();
    assert_eq!(req_rx.await.unwrap().len(), 2);
    assert!(out.len() >= 4);

    harness.reset();
    assert_eq!(harness.messages().len(), 1);
    assert_eq!(harness.usage().input, 0);
}

#[tokio::test]
async fn harness_live_progress_plan_compaction_and_session_roundtrip() {
    let tmp = TempDir::new("complex");
    let agent_dir = tmp.path.join("agent-home");
    fs::create_dir_all(&agent_dir).unwrap();
    let session_file = tmp.path.join("session.jsonl");

    let turns = vec![
        vec![
            json!({"choices":[{"delta":{"tool_calls":[
                {"index":0,"id":"tp1","type":"function","function":{"name":"update_plan","arguments":"{\"summary\":\"Build step\",\"items\":[{\"id\":\"s1\",\"title\":\"Run step 1\",\"state\":\"active\"}]}"}},
                {"index":1,"id":"tb1","type":"function","function":{"name":"bash","arguments":"{\"command\":\"echo live-part-1; sleep 0.25; echo live-part-2\"}"}}
            ]}}]}),
            json!({"choices":[{"delta":{},"finish_reason":"tool_calls"}],"usage":{"prompt_tokens":40,"completion_tokens":20,"total_tokens":60}}),
        ],
        vec![
            json!({"choices":[{"delta":{"content":"First task done."},"finish_reason":"stop"}],"usage":{"prompt_tokens":80,"completion_tokens":10,"total_tokens":90}}),
        ],
        vec![
            json!({"choices":[{"delta":{"content":"Second turn after reload."},"finish_reason":"stop"}],"usage":{"prompt_tokens":50,"completion_tokens":8,"total_tokens":58}}),
        ],
    ];
    let (base_url, _req_rx) = start_mock_openai_server(turns).await;

    let mut harness = Harness::new(HarnessConfig {
        cwd: tmp.path.clone(),
        agent_dir: Some(agent_dir.clone()),
        context_window: 1024,
        auto_compaction: false,
        session_path: Some(session_file.clone()),
        ..Default::default()
    })
    .unwrap();
    let mut provider =
        OpenAiCompatibleProvider::new(OpenAiCompatibleConfig::new(base_url.clone(), "mock-a"));
    let (ev_tx, mut ev_rx) = mpsc::unbounded_channel();
    harness
        .prompt(
            "Run step 1",
            &mut provider,
            Some(ev_tx),
            CancellationToken::new(),
        )
        .await
        .unwrap();

    let mut saw_tool_update = false;
    while let Ok(ev) = ev_rx.try_recv() {
        if let AgentEvent::ToolExecutionUpdate {
            tool_name,
            partial_result,
            ..
        } = ev
            && tool_name == "bash"
            && partial_result["content"][0]["text"]
                .as_str()
                .is_some_and(|t| t.contains("live-part-1"))
        {
            saw_tool_update = true;
        }
    }
    assert!(saw_tool_update, "expected AgentEvent::ToolExecutionUpdate");
    assert_eq!(harness.plan().items.len(), 1);
    assert!(session_file.is_file());

    let compact_res = harness.compact(Some("Keep plan s1"));
    assert!(compact_res.compacted);
    assert!(compact_res.removed_messages >= 1);
    harness.save_session(None).unwrap();

    // Reload persisted JSONL session into a fresh Harness instance
    let mut reloaded = Harness::new(HarnessConfig {
        cwd: tmp.path.clone(),
        agent_dir: Some(agent_dir),
        session_path: Some(session_file),
        ..Default::default()
    })
    .unwrap();
    assert_eq!(reloaded.plan().items.len(), 1);
    assert!(reloaded.messages().len() >= 3);
    reloaded
        .prompt("Continue", &mut provider, None, CancellationToken::new())
        .await
        .unwrap();
}

#[tokio::test]
async fn harness_level_b_context_breakdown_delegate_agent_and_llm_compaction() {
    let tmp = TempDir::new("level-b");
    let agent_dir = tmp.path.join("agent-home");
    fs::create_dir_all(&agent_dir).unwrap();
    fs::create_dir_all(tmp.path.join(".agents").join("agents")).unwrap();
    fs::write(tmp.path.join("AGENTS.md"), "Keep edits minimal and tested.").unwrap();
    fs::write(tmp.path.join("notes.txt"), "important notes").unwrap();
    fs::write(
        tmp.path
            .join(".agents")
            .join("agents")
            .join("auditor.md"),
        "---\nname: auditor\ndescription: Read-only auditor\ntools: read\nread-only: true\n---\nInspect files.",
    )
    .unwrap();

    // Turns:
    // 1. Main agent delegates to custom subagent `auditor`
    // 2. Subagent calls `read` on `notes.txt`
    // 3. Subagent answers with summary
    // 4. Main agent completes turn with usage.input = 600 (triggers usage calibration)
    // 5. LLM compaction call summarizes dropped turns -> mode == "llm"
    let turns = vec![
        vec![
            json!({"choices":[{"delta":{"tool_calls":[{"index":0,"id":"d1","type":"function","function":{"name":"delegate_agent","arguments":"{\"agent\":\"auditor\",\"task\":\"Read notes.txt\"}"}}]},"finish_reason":"tool_calls"}],"usage":{"prompt_tokens":400,"completion_tokens":10,"total_tokens":410}}),
        ],
        vec![
            json!({"choices":[{"delta":{"tool_calls":[{"index":0,"id":"r1","type":"function","function":{"name":"read","arguments":"{\"path\":\"notes.txt\"}"}}]},"finish_reason":"tool_calls"}],"usage":{"prompt_tokens":120,"completion_tokens":10,"total_tokens":130}}),
        ],
        vec![
            json!({"choices":[{"delta":{"content":"Auditor read important notes successfully."},"finish_reason":"stop"}],"usage":{"prompt_tokens":150,"completion_tokens":8,"total_tokens":158}}),
        ],
        vec![
            json!({"choices":[{"delta":{"content":"Delegation complete."},"finish_reason":"stop"}],"usage":{"prompt_tokens":600,"completion_tokens":6,"total_tokens":606}}),
        ],
        vec![
            json!({"choices":[{"delta":{"content":"LLM compacted summary: auditor verified notes.txt cleanly."},"finish_reason":"stop"}],"usage":{"prompt_tokens":80,"completion_tokens":12,"total_tokens":92}}),
        ],
    ];
    let (base_url, _req_rx) = start_mock_openai_server(turns).await;

    let mut harness = Harness::new(HarnessConfig {
        cwd: tmp.path.clone(),
        agent_dir: Some(agent_dir),
        deferred_tools: vec!["ls".into()],
        context_window: 10_000,
        ..Default::default()
    })
    .unwrap();
    let mut provider =
        OpenAiCompatibleProvider::new(OpenAiCompatibleConfig::new(base_url, "mock-b"));

    harness
        .prompt(
            "Ask auditor to inspect notes.txt",
            &mut provider,
            None,
            CancellationToken::new(),
        )
        .await
        .unwrap();

    let ctx = harness.context_breakdown();
    assert!(ctx.calibrated);
    assert_eq!(ctx.system_tools_deferred.count, 1);
    assert_eq!(ctx.custom_agents.count, 1);
    assert_eq!(ctx.memory_files.count, 1);
    assert!(ctx.autocompact_buffer > 0);
    assert!(ctx.free_tokens > 0);

    let effective_at = harness.set_auto_compact_threshold(Some(7500)).unwrap();
    assert_eq!(effective_at, 7500);
    assert_eq!(harness.context_breakdown().auto_compact_mode, "custom");

    let (input_before, output_before) = (harness.usage().input, harness.usage().output);
    let llm_compact = harness
        .compact_with_provider(
            &mut provider,
            Some("Preserve auditor summary"),
            CancellationToken::new(),
        )
        .await;
    assert!(llm_compact.compacted);
    assert_eq!(llm_compact.mode, "llm");
    assert!(
        llm_compact
            .summary
            .unwrap()
            .contains("auditor verified notes.txt")
    );
    // D-65: the summarizer call is billed like any other turn.
    assert_eq!(harness.usage().input, input_before + 80);
    assert_eq!(harness.usage().output, output_before + 12);
}

#[tokio::test]
async fn harness_parallel_tool_batching_anthropic_cache_control_and_image_tool_result() {
    let tmp = TempDir::new("parallel-cache-img");
    let agent_dir = tmp.path.join("agent-home");
    fs::create_dir_all(&agent_dir).unwrap();
    let png_bytes = BASE64_STANDARD
        .decode("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==")
        .unwrap();
    fs::write(tmp.path.join("dot.png"), &png_bytes).unwrap();

    // Turn 1: return 3 concurrency-safe tool calls in one batch (2 distinct writes + 1 PNG image read)
    // Turn 2: verify provider received Anthropic `cache_control` blocks, `anthropic-beta` header,
    // ordered tool_result entries, and base64 image block inside tool_result content!
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let addr = listener.local_addr().unwrap();
    let (req_tx, req_rx) = tokio::sync::oneshot::channel();

    tokio::spawn(async move {
        let mut recorded = Vec::new();
        for turn_idx in 0..2 {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut reader = BufReader::new(&mut socket);
            let mut content_length = 0usize;
            let mut headers = Vec::new();
            loop {
                let mut line = String::new();
                let n = reader.read_line(&mut line).await.unwrap();
                if n == 0 || line == "\r\n" {
                    break;
                }
                if let Some((k, v)) = line.split_once(':') {
                    if k.trim().eq_ignore_ascii_case("content-length") {
                        content_length = v.trim().parse().unwrap_or(0);
                    }
                    headers.push((k.trim().to_ascii_lowercase(), v.trim().to_owned()));
                }
            }
            let mut body_buf = vec![0u8; content_length];
            reader.read_exact(&mut body_buf).await.unwrap();
            let body: Value = serde_json::from_slice(&body_buf).unwrap();
            recorded.push((headers, body));

            let mut sse = String::new();
            let push = |out: &mut String, ev: &str, v: Value| {
                out.push_str(&format!("event: {ev}\ndata: {v}\n\n"));
            };
            if turn_idx == 0 {
                push(
                    &mut sse,
                    "message_start",
                    json!({"type":"message_start","message":{"id":"m1","model":"claude-mock","usage":{"input_tokens":120,"output_tokens":0,"cache_creation_input_tokens":500,"cache_read_input_tokens":0}}}),
                );
                let calls = [
                    ("t_w1", "write", r#"{"path":"f1.txt","content":"one"}"#),
                    ("t_w2", "write", r#"{"path":"f2.txt","content":"two"}"#),
                    ("t_r1", "read", r#"{"path":"dot.png"}"#),
                ];
                for (i, (id, name, args)) in calls.iter().enumerate() {
                    push(
                        &mut sse,
                        "content_block_start",
                        json!({"type":"content_block_start","index":i,"content_block":{"type":"tool_use","id":id,"name":name,"input":{}}}),
                    );
                    push(
                        &mut sse,
                        "content_block_delta",
                        json!({"type":"content_block_delta","index":i,"delta":{"type":"input_json_delta","partial_json":args}}),
                    );
                    push(
                        &mut sse,
                        "content_block_stop",
                        json!({"type":"content_block_stop","index":i}),
                    );
                }
                push(
                    &mut sse,
                    "message_delta",
                    json!({"type":"message_delta","delta":{"stop_reason":"tool_use"},"usage":{"output_tokens":20}}),
                );
            } else {
                push(
                    &mut sse,
                    "message_start",
                    json!({"type":"message_start","message":{"id":"m2","model":"claude-mock","usage":{"input_tokens":40,"output_tokens":0,"cache_creation_input_tokens":0,"cache_read_input_tokens":580}}}),
                );
                push(
                    &mut sse,
                    "content_block_start",
                    json!({"type":"content_block_start","index":0,"content_block":{"type":"text","text":""}}),
                );
                push(
                    &mut sse,
                    "content_block_delta",
                    json!({"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"All 3 tools finished cleanly."}}),
                );
                push(
                    &mut sse,
                    "content_block_stop",
                    json!({"type":"content_block_stop","index":0}),
                );
                push(
                    &mut sse,
                    "message_delta",
                    json!({"type":"message_delta","delta":{"stop_reason":"end_turn"},"usage":{"output_tokens":10}}),
                );
            }
            push(&mut sse, "message_stop", json!({"type":"message_stop"}));
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                sse.len(),
                sse
            );
            socket.write_all(resp.as_bytes()).await.unwrap();
            socket.shutdown().await.unwrap();
        }
        let _ = req_tx.send(recorded);
    });

    let mut harness = Harness::new(HarnessConfig {
        cwd: tmp.path.clone(),
        agent_dir: Some(agent_dir),
        model: SystemPromptModel {
            id: "claude-mock".into(),
            name: "Claude Mock".into(),
            provider: "anthropic".into(),
        },
        tool_execution_mode: ToolExecutionMode::Parallel,
        ..Default::default()
    })
    .unwrap();
    let mut prov_cfg = OpenAiCompatibleConfig::new(format!("http://{addr}/v1"), "claude-mock");
    prov_cfg.provider_name = "anthropic".into();
    prov_cfg.api_protocol = ApiProtocol::AnthropicMessages;
    prov_cfg.cache_retention = CacheRetention::Long;
    let mut provider = OpenAiCompatibleProvider::new(prov_cfg);

    let new_msgs = harness
        .prompt(
            "Write f1/f2 and inspect dot.png",
            &mut provider,
            None,
            CancellationToken::new(),
        )
        .await
        .unwrap();
    assert_eq!(fs::read_to_string(tmp.path.join("f1.txt")).unwrap(), "one");
    assert_eq!(fs::read_to_string(tmp.path.join("f2.txt")).unwrap(), "two");

    // Verify ordered ToolResult messages were emitted
    let tool_ids: Vec<&str> = new_msgs
        .iter()
        .filter_map(|m| match m {
            Message::ToolResult { tool_call_id, .. } => Some(tool_call_id.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(tool_ids, vec!["t_w1", "t_w2", "t_r1"]);

    // Verify Anthropic prompt caching + cache_control + multimodal image serialization on request 2
    let recorded = req_rx.await.unwrap();
    assert_eq!(recorded.len(), 2);
    let (hdrs1, body1) = &recorded[0];
    assert!(
        hdrs1
            .iter()
            .any(|(k, v)| k == "anthropic-beta" && v.contains("prompt-caching-2024-07-31"))
    );
    assert_eq!(body1["system"][0]["cache_control"]["type"], "ephemeral");
    assert_eq!(body1["system"][0]["cache_control"]["ttl"], "1h");
    assert_eq!(
        body1["tools"].as_array().unwrap().last().unwrap()["cache_control"]["type"],
        "ephemeral"
    );

    let (_, body2) = &recorded[1];
    let tr_blocks = body2["messages"].as_array().unwrap().last().unwrap()["content"]
        .as_array()
        .unwrap();
    let png_tr = &tr_blocks[2]["content"].as_array().unwrap();
    assert_eq!(png_tr[1]["type"], "image");
    assert_eq!(png_tr[1]["source"]["media_type"], "image/png");
    assert_eq!(tr_blocks[2]["cache_control"]["type"], "ephemeral");

    // Verify cache stats & usage calibration using total prompt tokens (input + cache_read + cache_write)
    let stats = harness.cache_stats();
    assert_eq!(stats.total_cache_write, 500);
    assert_eq!(stats.total_cache_read, 580);
    assert!(stats.cache_hit_rate > 40.0);
    assert!(harness.context_breakdown().calibrated);
}

#[tokio::test]
async fn harness_canonicalises_tool_call_names_before_dispatch() {
    let tmp = TempDir::new("canon");
    fs::write(tmp.path.join("a.txt"), "hello").unwrap();
    let turns = vec![
        vec![
            json!({"choices":[{"delta":{"tool_calls":[{"index":0,"id":"tc1","type":"function","function":{"name":"Read","arguments":"{\"path\":\"a.txt\"}"}}]}}]}),
            json!({"choices":[{"delta":{},"finish_reason":"tool_calls"}]}),
        ],
        vec![json!({"choices":[{"delta":{"content":"ok"},"finish_reason":"stop"}]})],
    ];
    let (base_url, _req_rx) = start_mock_openai_server(turns).await;
    let mut harness = Harness::new(HarnessConfig {
        cwd: tmp.path.clone(),
        ..Default::default()
    })
    .unwrap();
    let mut provider = OpenAiCompatibleProvider::new(OpenAiCompatibleConfig::new(base_url, "mock"));
    let (ev_tx, mut ev_rx) = mpsc::unbounded_channel();
    let msgs = harness
        .prompt("go", &mut provider, Some(ev_tx), CancellationToken::new())
        .await
        .unwrap();
    let mut starts = Vec::new();
    while let Ok(ev) = ev_rx.try_recv() {
        if let AgentEvent::ToolExecutionStart { tool_name, .. } = ev {
            starts.push(tool_name);
        }
    }
    assert_eq!(starts, vec!["read"]);
    let stored: Vec<String> = msgs
        .iter()
        .flat_map(|m| match m {
            Message::Assistant { content, .. } => content.clone(),
            _ => vec![],
        })
        .filter_map(|b| match b {
            Block::ToolCall(c) => Some(c.name),
            _ => None,
        })
        .collect();
    assert_eq!(stored, vec!["read"]);
}

fn rpc_session_harness(tmp: &TempDir) -> Harness {
    Harness::new(HarnessConfig {
        cwd: tmp.path.clone(),
        agent_dir: Some(tmp.path.join("agent-home")),
        session_path: Some(tmp.path.join("sessions").join("main.jsonl")),
        ..Default::default()
    })
    .unwrap()
}

#[test]
fn rpc_session_names_are_confined() {
    let tmp = TempDir::new("rpcsess");
    let harness = rpc_session_harness(&tmp);
    let long = format!("{}.jsonl", "a".repeat(123));
    assert_eq!(long.len(), 129);
    for bad in [
        "..",
        "../x",
        "/etc/passwd",
        r"C:\x",
        "a/b",
        ".hidden",
        "",
        "CON",
        "nul.txt",
        "com1",
        "LPT9.jsonl",
        "a..b",
        "a:b.jsonl",
        "COM1.jsonl",
        "s1",
        ".jsonl",
        "Cargo.toml",
        long.as_str(),
    ] {
        let err = harness.resolve_rpc_session_path(Some(bad)).unwrap_err();
        assert!(err.contains("use a bare file name"), "{bad}: {err}");
    }
    assert_eq!(
        harness.resolve_rpc_session_path(Some("s1.jsonl")).unwrap(),
        tmp.path.join("sessions").join("s1.jsonl")
    );
    assert_eq!(
        harness.resolve_rpc_session_path(None).unwrap(),
        tmp.path.join("sessions/main.jsonl")
    );
}

#[test]
fn rpc_session_existing_regular_file_accepted() {
    let tmp = TempDir::new("rpcsess-reg");
    let harness = rpc_session_harness(&tmp);
    let dir = tmp.path.join("sessions");
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("s2.jsonl"), "x").unwrap();
    assert_eq!(
        harness.resolve_rpc_session_path(Some("s2.jsonl")).unwrap(),
        dir.join("s2.jsonl")
    );
}

#[test]
fn rpc_session_symlink_out_of_dir_refused() {
    let tmp = TempDir::new("rpcsess-link");
    let harness = rpc_session_harness(&tmp);
    let dir = tmp.path.join("sessions");
    fs::create_dir_all(&dir).unwrap();
    let outside = tmp.path.join("outside.txt");
    fs::write(&outside, "x").unwrap();
    let missing = tmp.path.join("missing.txt");
    #[cfg(unix)]
    let linked = std::os::unix::fs::symlink(&outside, dir.join("evil.jsonl")).is_ok()
        && std::os::unix::fs::symlink(&missing, dir.join("dangling.jsonl")).is_ok();
    #[cfg(windows)]
    let linked = std::os::windows::fs::symlink_file(&outside, dir.join("evil.jsonl")).is_ok()
        && std::os::windows::fs::symlink_file(&missing, dir.join("dangling.jsonl")).is_ok();
    if !linked {
        eprintln!("symlink creation denied; skipping");
        return;
    }
    assert!(
        harness
            .resolve_rpc_session_path(Some("evil.jsonl"))
            .is_err()
    );
    assert!(
        harness
            .resolve_rpc_session_path(Some("dangling.jsonl"))
            .is_err()
    );
}

#[cfg(windows)]
#[test]
fn rpc_session_junction_refused() {
    let tmp = TempDir::new("rpcsess-junction");
    let harness = rpc_session_harness(&tmp);
    let dir = tmp.path.join("sessions");
    fs::create_dir_all(&dir).unwrap();
    let outside = tmp.path.join("outside-dir");
    fs::create_dir_all(&outside).unwrap();
    let link = dir.join("evil.jsonl");
    let st = std::process::Command::new("cmd")
        .args(["/C", "mklink", "/J"])
        .arg(&link)
        .arg(&outside)
        .output()
        .unwrap();
    assert!(st.status.success(), "mklink failed: {st:?}");
    assert!(
        harness
            .resolve_rpc_session_path(Some("evil.jsonl"))
            .is_err()
    );
    fs::remove_dir(&outside).unwrap();
    assert!(
        harness
            .resolve_rpc_session_path(Some("evil.jsonl"))
            .is_err()
    );
    fs::remove_dir(&link).unwrap();
}

/// Runs a 2-turn Anthropic exchange (turn 1 = `turn1` SSE `(event, data)` pairs, turn 2 = text "done")
/// with thinking enabled; returns the harness and the recorded request bodies.
async fn anthropic_thinking_exchange(turn1: Vec<Value>) -> (Harness, Vec<Value>, TempDir) {
    anthropic_thinking_exchange_with_max(turn1, 8000).await
}

async fn anthropic_thinking_exchange_with_max(
    turn1: Vec<Value>,
    max_tokens: u32,
) -> (Harness, Vec<Value>, TempDir) {
    let tmp = TempDir::new("anthropic-thinking");
    fs::write(tmp.path.join("a.txt"), "hi").unwrap();
    let agent_dir = tmp.path.join("agent-home");
    fs::create_dir_all(&agent_dir).unwrap();
    let turn2 = vec![
        json!({"type":"message_start","message":{"id":"m2","model":"claude-mock","usage":{"input_tokens":1,"output_tokens":0}}}),
        json!({"type":"content_block_start","index":0,"content_block":{"type":"text","text":""}}),
        json!({"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"done"}}),
        json!({"type":"content_block_stop","index":0}),
        json!({"type":"message_delta","delta":{"stop_reason":"end_turn"},"usage":{"output_tokens":1}}),
        json!({"type":"message_stop"}),
    ];
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let addr = listener.local_addr().unwrap();
    let (req_tx, req_rx) = tokio::sync::oneshot::channel();
    tokio::spawn(async move {
        let mut recorded = Vec::new();
        for events in [turn1, turn2] {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut reader = BufReader::new(&mut socket);
            let mut content_length = 0usize;
            loop {
                let mut line = String::new();
                let n = reader.read_line(&mut line).await.unwrap();
                if n == 0 || line == "\r\n" {
                    break;
                }
                if let Some((k, v)) = line.split_once(':')
                    && k.trim().eq_ignore_ascii_case("content-length")
                {
                    content_length = v.trim().parse().unwrap_or(0);
                }
            }
            let mut body_buf = vec![0u8; content_length];
            reader.read_exact(&mut body_buf).await.unwrap();
            recorded.push(serde_json::from_slice::<Value>(&body_buf).unwrap());
            let mut sse = String::new();
            for ev in events {
                sse.push_str(&format!(
                    "event: {}\ndata: {ev}\n\n",
                    ev["type"].as_str().unwrap()
                ));
            }
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                sse.len(),
                sse
            );
            socket.write_all(resp.as_bytes()).await.unwrap();
            socket.shutdown().await.unwrap();
        }
        let _ = req_tx.send(recorded);
    });
    let mut harness = Harness::new(HarnessConfig {
        cwd: tmp.path.clone(),
        agent_dir: Some(agent_dir),
        model: SystemPromptModel {
            id: "claude-mock".into(),
            name: "Claude Mock".into(),
            provider: "anthropic".into(),
        },
        thinking_level: "medium".into(),
        session_path: Some(tmp.path.join("s.jsonl")),
        ..Default::default()
    })
    .unwrap();
    let mut cfg = OpenAiCompatibleConfig::new(format!("http://{addr}/v1"), "claude-mock");
    cfg.provider_name = "anthropic".into();
    cfg.api_protocol = ApiProtocol::AnthropicMessages;
    cfg.max_tokens = Some(max_tokens);
    let mut provider = OpenAiCompatibleProvider::new(cfg);
    harness
        .prompt("go", &mut provider, None, CancellationToken::new())
        .await
        .unwrap();
    (harness, req_rx.await.unwrap(), tmp)
}

fn anthropic_tool_turn(first_block: Vec<Value>, tool_index: usize) -> Vec<Value> {
    let mut v = vec![
        json!({"type":"message_start","message":{"id":"m1","model":"claude-mock","usage":{"input_tokens":1,"output_tokens":0}}}),
    ];
    v.extend(first_block);
    v.extend([
        json!({"type":"content_block_start","index":tool_index,"content_block":{"type":"tool_use","id":"t1","name":"read","input":{}}}),
        json!({"type":"content_block_delta","index":tool_index,"delta":{"type":"input_json_delta","partial_json":"{\"path\":\"a.txt\"}"}}),
        json!({"type":"content_block_stop","index":tool_index}),
        json!({"type":"message_delta","delta":{"stop_reason":"tool_use"},"usage":{"output_tokens":2}}),
        json!({"type":"message_stop"}),
    ]);
    v
}

fn first_assistant_content(body: &Value) -> &Vec<Value> {
    body["messages"]
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["role"] == "assistant")
        .unwrap()["content"]
        .as_array()
        .unwrap()
}

#[tokio::test]
async fn anthropic_thinking_signature_round_trips() {
    let turn1 = anthropic_tool_turn(
        vec![
            json!({"type":"content_block_start","index":0,"content_block":{"type":"thinking","thinking":""}}),
            json!({"type":"content_block_delta","index":0,"delta":{"type":"thinking_delta","thinking":"plan"}}),
            json!({"type":"content_block_delta","index":0,"delta":{"type":"signature_delta","signature":"sig-abc"}}),
            json!({"type":"content_block_stop","index":0}),
        ],
        1,
    );
    let (mut harness, recorded, tmp) = anthropic_thinking_exchange(turn1).await;
    let thinking = harness
        .messages()
        .iter()
        .find_map(|m| match m {
            Message::Assistant { content, .. } => content.iter().find_map(|b| match b {
                Block::Thinking { metadata, .. } => Some(metadata.clone()),
                _ => None,
            }),
            _ => None,
        })
        .expect("thinking block kept");
    assert_eq!(thinking["thinkingSignature"], "sig-abc");
    assert_eq!(
        first_assistant_content(&recorded[1])[0],
        json!({"type":"thinking","thinking":"plan","signature":"sig-abc"})
    );
    assert_eq!(first_assistant_content(&recorded[1])[1]["type"], "tool_use");

    // Signature survives session save -> load.
    let path = harness.save_session(None).unwrap();
    harness.load_session_from(&path).unwrap();
    let kept = harness.messages().iter().any(|m| match m {
        Message::Assistant { content, .. } => content.iter().any(|b| {
            matches!(b, Block::Thinking { metadata, .. } if metadata.get("thinkingSignature") == Some(&json!("sig-abc")))
        }),
        _ => false,
    });
    assert!(kept, "signature lost across session reload");
    drop(tmp);
}

#[tokio::test]
async fn anthropic_redacted_thinking_round_trips() {
    let turn1 = anthropic_tool_turn(
        vec![
            json!({"type":"content_block_start","index":0,"content_block":{"type":"redacted_thinking","data":"ENC"}}),
            json!({"type":"content_block_stop","index":0}),
        ],
        1,
    );
    let (_h, recorded, _tmp) = anthropic_thinking_exchange(turn1).await;
    let content = first_assistant_content(&recorded[1]);
    assert_eq!(content[0], json!({"type":"redacted_thinking","data":"ENC"}));
    assert_eq!(content[1]["type"], "tool_use");
}

#[tokio::test]
async fn unsigned_thinking_not_sent_to_anthropic() {
    let turn1 = anthropic_tool_turn(
        vec![
            json!({"type":"content_block_start","index":0,"content_block":{"type":"thinking","thinking":""}}),
            json!({"type":"content_block_delta","index":0,"delta":{"type":"thinking_delta","thinking":"plan"}}),
            json!({"type":"content_block_stop","index":0}),
        ],
        1,
    );
    let (_h, recorded, _tmp) = anthropic_thinking_exchange(turn1).await;
    let content = first_assistant_content(&recorded[1]);
    assert!(
        content
            .iter()
            .all(|b| b["type"] != "thinking" && b["type"] != "redacted_thinking"),
        "{content:?}"
    );
}

#[tokio::test]
async fn anthropic_thinking_not_replayed_when_budget_too_small() {
    let turn1 = anthropic_tool_turn(
        vec![
            json!({"type":"content_block_start","index":0,"content_block":{"type":"thinking","thinking":""}}),
            json!({"type":"content_block_delta","index":0,"delta":{"type":"thinking_delta","thinking":"plan"}}),
            json!({"type":"content_block_delta","index":0,"delta":{"type":"signature_delta","signature":"sig-abc"}}),
            json!({"type":"content_block_stop","index":0}),
        ],
        1,
    );
    // max_tokens <= 1024 means the request omits `thinking`, so signed blocks must not be replayed.
    let (_h, recorded, _tmp) = anthropic_thinking_exchange_with_max(turn1, 1000).await;
    assert!(recorded[1].get("thinking").is_none(), "{}", recorded[1]);
    let content = first_assistant_content(&recorded[1]);
    assert!(
        content
            .iter()
            .all(|b| b["type"] != "thinking" && b["type"] != "redacted_thinking"),
        "{content:?}"
    );
}

#[tokio::test]
async fn anthropic_first_thinking_block_wins() {
    let turn1 = anthropic_tool_turn(
        vec![
            json!({"type":"content_block_start","index":0,"content_block":{"type":"thinking","thinking":""}}),
            json!({"type":"content_block_delta","index":0,"delta":{"type":"thinking_delta","thinking":"one"}}),
            json!({"type":"content_block_delta","index":0,"delta":{"type":"signature_delta","signature":"sigA"}}),
            json!({"type":"content_block_stop","index":0}),
            json!({"type":"content_block_start","index":1,"content_block":{"type":"thinking","thinking":""}}),
            json!({"type":"content_block_delta","index":1,"delta":{"type":"thinking_delta","thinking":"two"}}),
            json!({"type":"content_block_delta","index":1,"delta":{"type":"signature_delta","signature":"sigB"}}),
            json!({"type":"content_block_stop","index":1}),
        ],
        2,
    );
    let (harness, recorded, _tmp) = anthropic_thinking_exchange(turn1).await;
    let metadata = harness
        .messages()
        .iter()
        .find_map(|m| match m {
            Message::Assistant { content, .. } => content.iter().find_map(|b| match b {
                Block::Thinking { thinking, metadata } => {
                    Some((thinking.clone(), metadata.clone()))
                }
                _ => None,
            }),
            _ => None,
        })
        .expect("thinking block kept");
    assert_eq!(metadata.0, "one");
    assert_eq!(metadata.1["thinkingSignature"], "sigA");
    assert_eq!(
        first_assistant_content(&recorded[1])[0],
        json!({"type":"thinking","thinking":"one","signature":"sigA"})
    );
    assert_eq!(first_assistant_content(&recorded[1])[1]["type"], "tool_use");
}

fn read_call_turn(id: &str, path: &str) -> Vec<Value> {
    let args = json!({ "path": path }).to_string();
    vec![
        json!({"choices":[{"delta":{"tool_calls":[{"index":0,"id":id,"type":"function","function":{"name":"read","arguments":args}}]}}]}),
        json!({"choices":[{"delta":{},"finish_reason":"tool_calls"}]}),
    ]
}

/// Four turns, each reading a ~2 KB file; returns (requests, harness).
async fn long_run_with_big_reads(auto_compaction: bool) -> (Vec<Value>, Harness) {
    long_run_with_threshold(auto_compaction, 9_000).await
}

async fn long_run_with_threshold(auto_compaction: bool, threshold: u64) -> (Vec<Value>, Harness) {
    let tmp = TempDir::new(if auto_compaction {
        "midcompact"
    } else {
        "midnocompact"
    });
    for (i, c) in ['A', 'B', 'C'].iter().enumerate() {
        fs::write(
            tmp.path.join(format!("f{i}.txt")),
            format!("{}\n", c.to_string().repeat(80)).repeat(125),
        )
        .unwrap();
    }
    let turns = vec![
        read_call_turn("c0", "f0.txt"),
        read_call_turn("c1", "f1.txt"),
        read_call_turn("c2", "f2.txt"),
        vec![json!({"choices":[{"delta":{"content":"done"},"finish_reason":"stop"}]})],
    ];
    let (base_url, rx) = start_mock_openai_server(turns).await;
    let mut harness = Harness::new(HarnessConfig {
        cwd: tmp.path.clone(),
        context_window: 20_000,
        auto_compaction,
        auto_compact_threshold: Some(threshold),
        ..Default::default()
    })
    .unwrap();
    let mut provider = OpenAiCompatibleProvider::new(OpenAiCompatibleConfig::new(base_url, "mock"));
    harness
        .prompt("read them", &mut provider, None, CancellationToken::new())
        .await
        .unwrap();
    (rx.await.unwrap(), harness)
}

#[tokio::test]
async fn auto_compaction_runs_between_turns_of_one_run() {
    let (reqs, harness) = long_run_with_big_reads(true).await;
    let text = |i: usize| reqs[i].to_string();
    assert!(
        !text(2).contains("<compaction_summary"),
        "no early compaction"
    );
    assert!(
        text(3).contains("<compaction_summary"),
        "request 4 compacted"
    );
    assert!(text(2).contains(&"A".repeat(80)));
    assert!(
        !text(3).contains(&"A".repeat(80)),
        "oldest read summarized away"
    );
    assert!(text(3).contains(&"C".repeat(80)), "recent read kept");
    // Invariant: no orphan tool result / unanswered call in the request.
    let msgs = reqs[3]["messages"].as_array().unwrap();
    let ids = |role: &str, key: &str| -> Vec<String> {
        msgs.iter()
            .filter(|m| m["role"] == role)
            .flat_map(|m| match key {
                "tool_call_id" => vec![m["tool_call_id"].as_str().unwrap().to_owned()],
                _ => m["tool_calls"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(|c| c["id"].as_str().unwrap().to_owned())
                    .collect(),
            })
            .collect()
    };
    let mut calls = ids("assistant", "tool_calls");
    let mut results = ids("tool", "tool_call_id");
    calls.sort();
    results.sort();
    assert_eq!(calls, results);
    // History: summary present, run's final message appended once, compacted state persisted.
    let h = harness.messages();
    assert!(
        h.iter().any(|m| matches!(m, Message::User { .. })
            && format!("{m:?}").contains("<compaction_summary"))
    );
    assert_eq!(
        h.iter()
            .filter(|m| matches!(m, Message::Assistant { content, .. }
                if content.iter().any(|b| matches!(b, Block::Text { text, .. } if text == "done"))))
            .count(),
        1
    );
    assert!(!format!("{h:?}").contains(&"A".repeat(80)));
    let decls = h
        .iter()
        .filter(|m| matches!(m, Message::System { metadata, .. } if metadata.contains_key("toolsAdded")))
        .count();
    assert_eq!(decls, 1, "tool declaration lost or duplicated: {decls}");
}

#[tokio::test]
async fn mid_run_compaction_does_not_thrash_on_small_window() {
    // Threshold below system prompt + keep_recent: compaction cannot get under it.
    let (reqs, _harness) = long_run_with_threshold(true, 3_000).await;
    let summary_of = |i: usize| -> String {
        let t = reqs[i].to_string();
        let a = t.find("<compaction_summary").expect("summary present");
        t[a..].chars().take(400).collect()
    };
    for r in &reqs {
        assert!(
            r.to_string().matches("<compaction_summary").count() <= 1,
            "nested or repeated summary"
        );
    }
    assert_eq!(summary_of(2), summary_of(3), "re-summarised");
}

#[tokio::test]
async fn no_mid_run_compaction_when_disabled() {
    let (reqs, harness) = long_run_with_big_reads(false).await;
    assert!(
        reqs.iter()
            .all(|r| !r.to_string().contains("<compaction_summary"))
    );
    assert!(!format!("{:?}", harness.messages()).contains("<compaction_summary"));
}

struct ErroringToolCallProvider;

impl rust_lightweight_agent::provider::ModelProvider for ErroringToolCallProvider {
    async fn stream(
        &mut self,
        _request: rust_lightweight_agent::provider::ProviderRequest,
        _cancel: CancellationToken,
    ) -> Result<rust_lightweight_agent::agent::events::EventStream<Value, Message>, String> {
        let (mut sink, stream) = rust_lightweight_agent::agent::events::event_stream(
            std::num::NonZeroUsize::new(4).unwrap(),
            |e: &Value| serde_json::from_value(e["error"].clone()).ok(),
        );
        let msg = json!({
            "role": "assistant",
            "content": [
                {"type": "text", "text": "partial"},
                {"type": "toolCall", "id": "dangling", "name": "read", "arguments": {"path": "x"}}
            ],
            "stopReason": "error",
            "errorMessage": "boom"
        });
        tokio::spawn(async move {
            sink.push(json!({"type": "error", "reason": "error", "error": msg}))
                .await;
            sink.end(None);
        });
        Ok(stream)
    }
}

#[tokio::test]
async fn stopped_response_does_not_store_dangling_tool_calls() {
    let tmp = TempDir::new("dangling-toolcall");
    let mut harness = Harness::new(HarnessConfig {
        cwd: tmp.path.clone(),
        ..Default::default()
    })
    .unwrap();
    let mut provider = ErroringToolCallProvider;
    let _ = harness
        .prompt("hi", &mut provider, None, CancellationToken::new())
        .await;
    let h = harness.messages();
    assert!(
        h.iter().any(|m| matches!(m, Message::Assistant { .. })),
        "assistant message kept: {h:?}"
    );
    assert!(
        !h.iter()
            .any(|m| matches!(m, Message::Assistant { content, .. }
            if content.iter().any(|b| matches!(b, Block::ToolCall(_))))),
        "dangling ToolCall stored"
    );
}

/// Like `start_mock_openai_server`, but holds the second request open until the
/// test releases it. Signals `arrived` once the second request has been read.
async fn start_gated_second_request_server(
    first: Vec<Value>,
    second: Vec<Value>,
) -> (
    String,
    tokio::sync::oneshot::Receiver<()>,
    tokio::sync::oneshot::Sender<()>,
) {
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let addr = listener.local_addr().unwrap();
    let (arrived_tx, arrived_rx) = tokio::sync::oneshot::channel();
    let (release_tx, release_rx) = tokio::sync::oneshot::channel();

    tokio::spawn(async move {
        let mut arrived_tx = Some(arrived_tx);
        let mut release_rx = Some(release_rx);
        for (index, sse_chunks) in [first, second].into_iter().enumerate() {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut reader = BufReader::new(&mut socket);
            let mut content_length = 0usize;
            loop {
                let mut line = String::new();
                let n = reader.read_line(&mut line).await.unwrap();
                if n == 0 || line == "\r\n" {
                    break;
                }
                if let Some((k, v)) = line.split_once(':')
                    && k.trim().eq_ignore_ascii_case("content-length")
                {
                    content_length = v.trim().parse().unwrap_or(0);
                }
            }
            let mut body_buf = vec![0u8; content_length];
            reader.read_exact(&mut body_buf).await.unwrap();

            if index == 1 {
                let _ = arrived_tx.take().unwrap().send(());
                let _ = release_rx.take().unwrap().await;
            }

            let mut body = String::new();
            for chunk in sse_chunks {
                body.push_str(&format!("data: {chunk}\n\n"));
            }
            body.push_str("data: [DONE]\n\n");
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            socket.write_all(resp.as_bytes()).await.unwrap();
            socket.shutdown().await.unwrap();
        }
    });

    (format!("http://{addr}"), arrived_rx, release_tx)
}

fn session_shape(msgs: &[Message]) -> Vec<&'static str> {
    msgs.iter()
        .filter_map(|m| match m {
            Message::User { .. } => Some("user"),
            Message::Assistant { .. } => Some("assistant"),
            Message::ToolResult { .. } => Some("toolResult"),
            Message::System { .. } => None,
        })
        .collect()
}

#[tokio::test]
async fn session_checkpointed_after_each_turn() {
    let tmp = TempDir::new("checkpoint");
    fs::write(tmp.path.join("a.txt"), "hello").unwrap();
    let session_file = tmp.path.join("s.jsonl");
    let final_turn = vec![json!({"choices":[{"delta":{"content":"done"},"finish_reason":"stop"}]})];
    let (base_url, arrived_rx, release_tx) =
        start_gated_second_request_server(read_call_turn("tc1", "a.txt"), final_turn).await;

    let mut harness = Harness::new(HarnessConfig {
        cwd: tmp.path.clone(),
        session_path: Some(session_file.clone()),
        ..Default::default()
    })
    .unwrap();
    let mut provider = OpenAiCompatibleProvider::new(OpenAiCompatibleConfig::new(base_url, "mock"));

    let mid_run_path = session_file.clone();
    let check_mid_run = async move {
        arrived_rx.await.unwrap();
        let loaded = rust_lightweight_agent::session::load_session(&mid_run_path).unwrap();
        let shape = session_shape(&loaded.messages);
        release_tx.send(()).unwrap();
        shape
    };
    let (result, mid_run_shape) = tokio::join!(
        harness.prompt("go", &mut provider, None, CancellationToken::new()),
        check_mid_run
    );
    result.unwrap();

    assert_eq!(
        mid_run_shape,
        ["user", "assistant", "toolResult"],
        "session file must hold the completed turn while request 2 is in flight"
    );
    let final_loaded = rust_lightweight_agent::session::load_session(&session_file).unwrap();
    assert_eq!(
        session_shape(&final_loaded.messages),
        ["user", "assistant", "toolResult", "assistant"]
    );
}

const OVERFLOW_BODY: &str =
    r#"{"error":{"code":"context_length_exceeded","message":"maximum context length"}}"#;

fn assert_tool_pairs_intact(req: &Value) {
    let msgs = req["messages"].as_array().unwrap();
    let ids = |role: &str, f: &dyn Fn(&Value) -> Vec<String>| -> Vec<String> {
        let mut v: Vec<String> = msgs
            .iter()
            .filter(|m| m["role"] == role)
            .flat_map(f)
            .collect();
        v.sort();
        v
    };
    let calls = ids("assistant", &|m| {
        m["tool_calls"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|c| c["id"].as_str().unwrap().to_owned())
            .collect()
    });
    let results = ids("tool", &|m| {
        vec![m["tool_call_id"].as_str().unwrap().to_owned()]
    });
    assert_eq!(calls, results, "split tool pair");
}

/// Three 2 KB reads, then `after` as request 4 onwards; auto-compaction threshold out of reach.
async fn overflow_run(
    after: Vec<Result<Vec<Value>, String>>,
    session: Option<PathBuf>,
) -> (Result<Vec<Message>, String>, Vec<Value>, Harness) {
    let tmp = TempDir::new("overflow");
    for (i, c) in ['A', 'B', 'C'].iter().enumerate() {
        fs::write(
            tmp.path.join(format!("f{i}.txt")),
            format!("{}\n", c.to_string().repeat(80)).repeat(125),
        )
        .unwrap();
    }
    let mut turns = vec![
        Ok(read_call_turn("c0", "f0.txt")),
        Ok(read_call_turn("c1", "f1.txt")),
        Ok(read_call_turn("c2", "f2.txt")),
    ];
    turns.extend(after);
    let (base_url, rx) = start_mock_openai_server_with(turns).await;
    let mut harness = Harness::new(HarnessConfig {
        cwd: tmp.path.clone(),
        context_window: 40_000,
        auto_compaction: true,
        auto_compact_threshold: Some(40_000),
        session_path: session,
        ..Default::default()
    })
    .unwrap();
    let mut cfg = OpenAiCompatibleConfig::new(base_url, "mock");
    cfg.max_retries = 0;
    let mut provider = OpenAiCompatibleProvider::new(cfg);
    let res = harness
        .prompt("read them", &mut provider, None, CancellationToken::new())
        .await;
    drop(provider);
    // A missing request leaves the mock waiting: fail the assertions instead of hanging.
    let reqs = tokio::time::timeout(std::time::Duration::from_secs(5), rx)
        .await
        .map_or_else(|_| vec![], Result::unwrap);
    (res, reqs, harness)
}

fn done_turn() -> Vec<Value> {
    vec![json!({"choices":[{"delta":{"content":"done"},"finish_reason":"stop"}]})]
}

#[tokio::test]
async fn context_overflow_error_compacts_and_retries_once() {
    let tmp = TempDir::new("overflow-session");
    let session = tmp.path.join("s.jsonl");
    let (res, reqs, harness) = overflow_run(
        vec![Err(OVERFLOW_BODY.into()), Ok(done_turn())],
        Some(session.clone()),
    )
    .await;
    res.unwrap();
    assert_eq!(reqs.len(), 5);
    assert!(!reqs[3].to_string().contains("<compaction_summary"));
    assert!(reqs[4].to_string().contains("<compaction_summary"));
    assert_tool_pairs_intact(&reqs[4]);
    let h = harness.messages();
    let results = h
        .iter()
        .filter(|m| matches!(m, Message::ToolResult { .. }))
        .count();
    let calls = h
        .iter()
        .filter(|m| {
            matches!(m, Message::Assistant { content, .. }
            if content.iter().any(|b| matches!(b, Block::ToolCall(_))))
        })
        .count();
    assert_eq!(calls, results, "history split a tool pair");
}

#[tokio::test]
async fn second_overflow_in_same_run_is_returned() {
    let (res, reqs, _h) = overflow_run(
        vec![Err(OVERFLOW_BODY.into()), Err(OVERFLOW_BODY.into())],
        None,
    )
    .await;
    assert!(res.unwrap_err().contains("maximum context length"));
    assert_eq!(reqs.len(), 5);
}

#[tokio::test]
async fn mid_run_compaction_rearms_after_growth() {
    // The first firing drops only the prompt and call; the huge result stays and keeps the
    // context over the threshold (ineffective). Growth must re-arm it.
    let tmp = TempDir::new("rearm");
    fs::write(
        tmp.path.join("big.txt"),
        format!("{}\n", "Z".repeat(80)).repeat(500),
    )
    .unwrap();
    for i in 0..3 {
        fs::write(
            tmp.path.join(format!("f{i}.txt")),
            format!("{}\n", "Y".repeat(80)).repeat(125),
        )
        .unwrap();
    }
    let turns = vec![
        read_call_turn("c0", "big.txt"),
        read_call_turn("c1", "f0.txt"),
        read_call_turn("c2", "f1.txt"),
        read_call_turn("c3", "f2.txt"),
        done_turn(),
    ];
    let (base_url, rx) = start_mock_openai_server(turns).await;
    let mut harness = Harness::new(HarnessConfig {
        cwd: tmp.path.clone(),
        context_window: 12_000,
        auto_compaction: true,
        auto_compact_threshold: Some(3_000),
        ..Default::default()
    })
    .unwrap();
    let mut provider = OpenAiCompatibleProvider::new(OpenAiCompatibleConfig::new(base_url, "mock"));
    harness
        .prompt("read them", &mut provider, None, CancellationToken::new())
        .await
        .unwrap();
    let reqs = rx.await.unwrap();
    assert_eq!(reqs.len(), 5);
    let z = "Z".repeat(80);
    assert!(reqs[1].to_string().contains("<compaction_summary"));
    assert!(
        reqs[1].to_string().contains(&z),
        "firing 1 keeps the result"
    );
    assert!(!reqs[4].to_string().contains(&z), "never re-armed");
}

#[tokio::test]
async fn truncated_tool_args_not_executed() {
    let tmp = TempDir::new("truncated-args");
    // The proxy cuts the stream inside the write call's JSON arguments: no finish reason, no [DONE].
    let sse = format!(
        "data: {}\n\n",
        json!({"choices":[{"delta":{"tool_calls":[{"index":0,"id":"tc1","type":"function","function":{"name":"write","arguments":"{\"path\":\"out.txt\",\"content\":\"hel"}}]}}]})
    );
    let resp = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        sse.len(),
        sse
    );
    let base_url = start_mock_server_raw(vec![resp]).await;

    let mut harness = Harness::new(HarnessConfig {
        cwd: tmp.path.clone(),
        ..Default::default()
    })
    .unwrap();
    let mut cfg = OpenAiCompatibleConfig::new(base_url, "mock");
    cfg.max_retries = 0;
    let mut provider = OpenAiCompatibleProvider::new(cfg);
    let _ = harness
        .prompt("write it", &mut provider, None, CancellationToken::new())
        .await;

    assert!(!tmp.path.join("out.txt").exists(), "truncated write ran");
    let h = harness.messages();
    assert!(
        !h.iter().any(|m| matches!(m, Message::ToolResult { .. })),
        "tool result stored: {h:?}"
    );
    assert!(
        !h.iter()
            .any(|m| matches!(m, Message::Assistant { content, .. }
            if content.iter().any(|b| matches!(b, Block::ToolCall(_))))),
        "ToolCall stored: {h:?}"
    );
}

#[tokio::test]
async fn subagent_budget_ends_with_summary_turn() {
    let tmp = TempDir::new("subagent-budget");
    let agent_dir = tmp.path.join("agent-home");
    fs::create_dir_all(&agent_dir).unwrap();
    fs::create_dir_all(tmp.path.join(".agents").join("agents")).unwrap();
    fs::write(tmp.path.join("notes.txt"), "important notes").unwrap();
    fs::write(
        tmp.path.join(".agents").join("agents").join("budget.md"),
        "---\nname: budget\ndescription: Budget test\ntools: read\nread-only: true\nmax-turns: 2\n---\nInspect files.",
    )
    .unwrap();

    // 1. Main delegates to `budget`. 2-3. Child reads twice (budget 2 used up).
    // 4. Child summary turn, no tools offered. 5. Main completes.
    let turns = vec![
        vec![
            json!({"choices":[{"delta":{"tool_calls":[{"index":0,"id":"d1","type":"function","function":{"name":"delegate_agent","arguments":"{\"agent\":\"budget\",\"task\":\"Read notes.txt\"}"}}]},"finish_reason":"tool_calls"}],"usage":{"prompt_tokens":400,"completion_tokens":10,"total_tokens":410}}),
        ],
        vec![
            json!({"choices":[{"delta":{"tool_calls":[{"index":0,"id":"r1","type":"function","function":{"name":"read","arguments":"{\"path\":\"notes.txt\"}"}}]},"finish_reason":"tool_calls"}],"usage":{"prompt_tokens":120,"completion_tokens":10,"total_tokens":130}}),
        ],
        vec![
            json!({"choices":[{"delta":{"tool_calls":[{"index":0,"id":"r2","type":"function","function":{"name":"read","arguments":"{\"path\":\"notes.txt\"}"}}]},"finish_reason":"tool_calls"}],"usage":{"prompt_tokens":130,"completion_tokens":10,"total_tokens":140}}),
        ],
        vec![
            json!({"choices":[{"delta":{"content":"summary"},"finish_reason":"stop"}],"usage":{"prompt_tokens":150,"completion_tokens":8,"total_tokens":158}}),
        ],
        vec![
            json!({"choices":[{"delta":{"content":"Delegation complete."},"finish_reason":"stop"}],"usage":{"prompt_tokens":600,"completion_tokens":6,"total_tokens":606}}),
        ],
    ];
    let (base_url, req_rx) = start_mock_openai_server(turns).await;

    let mut harness = Harness::new(HarnessConfig {
        cwd: tmp.path.clone(),
        agent_dir: Some(agent_dir),
        ..Default::default()
    })
    .unwrap();
    let mut provider =
        OpenAiCompatibleProvider::new(OpenAiCompatibleConfig::new(base_url, "mock-budget"));

    let (tx, mut rx) = mpsc::unbounded_channel();
    harness
        .prompt(
            "Ask budget to inspect notes.txt",
            &mut provider,
            Some(tx),
            CancellationToken::new(),
        )
        .await
        .unwrap();

    let mut delegate_result = None;
    while let Ok(ev) = rx.try_recv() {
        if let AgentEvent::ToolExecutionEnd {
            tool_name, result, ..
        } = ev
            && tool_name == "delegate_agent"
        {
            delegate_result = Some(result);
        }
    }
    let result = delegate_result.expect("delegate_agent result emitted");
    let text = serde_json::to_value(&result.content).unwrap().to_string();
    assert!(text.contains("summary"), "delegate text: {text}");
    assert_eq!(result.details["budgetExhausted"], json!(true));

    let reqs = req_rx.await.unwrap();
    assert!(
        reqs[2]["tools"].as_array().is_some_and(|t| !t.is_empty()),
        "child turn 2 still offers tools"
    );
    assert!(
        reqs[3]
            .get("tools")
            .is_none_or(|t| t.as_array().is_some_and(Vec::is_empty)),
        "summary turn offers no tools"
    );
    let last = reqs[3]["messages"].as_array().unwrap().last().unwrap();
    assert!(
        last.to_string()
            .contains("Turn budget reached. Reply with your findings so far; do not call tools."),
        "summary turn ends with budget message: {last}"
    );
}

/// Tool names offered in one provider request (OpenAI-style `tools[].function.name`).
fn offered_tool_names(req: &Value) -> Vec<String> {
    req["tools"]
        .as_array()
        .map(|tools| {
            tools
                .iter()
                .filter_map(|t| t["function"]["name"].as_str())
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default()
}

/// Outcome of one `run_delegate_turns` run.
struct DelegateRun {
    details: Value,
    text: String,
    is_error: bool,
    reqs: Vec<Value>,
    usage: rust_lightweight_agent::agent::usage::UsageTotals,
}

/// Main session delegates to `agent_name` once, then answers. Returns the delegate
/// result's details, its text, its is_error flag and every recorded provider request.
async fn run_delegate_case(
    agent_name: &str,
    agent_md: &str,
    child_turns: Vec<Vec<Value>>,
) -> (Value, String, bool, Vec<Value>) {
    let run = run_delegate_turns(
        agent_name,
        agent_md,
        child_turns.into_iter().map(Ok).collect(),
        None,
    )
    .await;
    (run.details, run.text, run.is_error, run.reqs)
}

/// Like `run_delegate_case`, with child turns that may be HTTP errors (`Err(body)`), an
/// optional main-session model id, and the main session's usage totals after the run.
async fn run_delegate_turns(
    agent_name: &str,
    agent_md: &str,
    child_turns: Vec<Result<Vec<Value>, String>>,
    parent_model: Option<&str>,
) -> DelegateRun {
    let tmp = TempDir::new("delegate-tools");
    let agent_dir = tmp.path.join("agent-home");
    fs::create_dir_all(&agent_dir).unwrap();
    fs::create_dir_all(tmp.path.join(".agents").join("agents")).unwrap();
    fs::write(
        tmp.path
            .join(".agents")
            .join("agents")
            .join(format!("{agent_name}.md")),
        agent_md,
    )
    .unwrap();

    let mut turns = vec![Ok(vec![
        json!({"choices":[{"delta":{"tool_calls":[{"index":0,"id":"d1","type":"function","function":{"name":"delegate_agent","arguments":format!("{{\"agent\":\"{agent_name}\",\"task\":\"Do it\"}}")}}]},"finish_reason":"tool_calls"}],"usage":{"prompt_tokens":400,"completion_tokens":10,"total_tokens":410}}),
    ])];
    turns.extend(child_turns);
    turns.push(Ok(vec![
        json!({"choices":[{"delta":{"content":"Delegation complete."},"finish_reason":"stop"}],"usage":{"prompt_tokens":600,"completion_tokens":6,"total_tokens":606}}),
    ]));
    let (base_url, req_rx) = start_mock_openai_server_with(turns).await;

    let mut config = HarnessConfig {
        cwd: tmp.path.clone(),
        agent_dir: Some(agent_dir),
        ..Default::default()
    };
    if let Some(id) = parent_model {
        config.model = SystemPromptModel {
            id: id.into(),
            name: id.into(),
            provider: "openai-compatible".into(),
        };
    }
    let mut harness = Harness::new(config).unwrap();
    let mut cfg = OpenAiCompatibleConfig::new(base_url, "mock-tools");
    cfg.max_retries = 0;
    let mut provider = OpenAiCompatibleProvider::new(cfg);

    let (tx, mut rx) = mpsc::unbounded_channel();
    harness
        .prompt(
            "Delegate the task",
            &mut provider,
            Some(tx),
            CancellationToken::new(),
        )
        .await
        .unwrap();

    let mut delegate = None;
    while let Ok(ev) = rx.try_recv() {
        if let AgentEvent::ToolExecutionEnd {
            tool_name,
            result,
            is_error,
            ..
        } = ev
            && tool_name == "delegate_agent"
        {
            delegate = Some((result, is_error));
        }
    }
    let (result, is_error) = delegate.expect("delegate_agent result emitted");
    let text = serde_json::to_value(&result.content).unwrap().to_string();
    // Bounded: if the run stops early the mock never sees all its turns and would hang.
    let reqs = tokio::time::timeout(std::time::Duration::from_secs(5), req_rx)
        .await
        .expect("mock server saw fewer requests than scripted turns")
        .unwrap();
    DelegateRun {
        details: result.details,
        text,
        is_error,
        reqs,
        usage: harness.usage().clone(),
    }
}

#[tokio::test]
async fn subagent_error_is_tool_error() {
    // The child's provider request fails (HTTP 400): the delegate result must be an error.
    let run = run_delegate_turns(
        "flaky",
        "---\nname: flaky\ndescription: Fails\ntools: read\nread-only: true\n---\nTry it.",
        vec![Err(r#"{"error":"child boom"}"#.to_owned())],
        None,
    )
    .await;

    assert!(run.is_error, "expected delegate error, got: {}", run.text);
    assert!(run.text.contains("failed"), "delegate text: {}", run.text);
}

#[tokio::test]
async fn subagent_usage_added_to_parent() {
    let child = vec![Ok(vec![
        json!({"choices":[{"delta":{"content":"child done"},"finish_reason":"stop"}],"usage":{"prompt_tokens":50,"completion_tokens":5,"total_tokens":55}}),
    ])];
    let run = run_delegate_turns(
        "counter",
        "---\nname: counter\ndescription: Usage\ntools: read\nread-only: true\n---\nCount.",
        child,
        None,
    )
    .await;

    assert!(!run.is_error, "delegate failed: {}", run.text);
    // Main turns report 400 and 600 prompt tokens; the child adds 50 on top.
    assert_eq!(run.usage.input, 400 + 600 + 50, "usage: {:?}", run.usage);
    assert_eq!(run.details["usage"]["input"], json!(50));
}

#[tokio::test]
async fn subagent_inherit_model_uses_parent() {
    let child = vec![Ok(vec![
        json!({"choices":[{"delta":{"content":"child done"},"finish_reason":"stop"}],"usage":{"prompt_tokens":120,"completion_tokens":5,"total_tokens":125}}),
    ])];
    let run = run_delegate_turns(
        "inheritor",
        "---\nname: inheritor\ndescription: Inherit\ntools: read\nread-only: true\nmodel: inherit\n---\nAnswer.",
        child,
        Some("parent-model"),
    )
    .await;

    assert!(!run.is_error, "delegate failed: {}", run.text);
    assert_eq!(run.reqs[1]["model"], json!("parent-model"));
    assert!(
        run.details["modelNote"].is_string(),
        "details: {}",
        run.details
    );
}

#[tokio::test]
async fn subagent_reply_truncated() {
    // ~60 KB of multi-line reply text: must come back capped with the truncation notice.
    let big: String = (0..1_000)
        .map(|i| format!("line {i:04} {}\n", "x".repeat(50)))
        .collect();
    assert!(big.len() > 60_000);
    let child = vec![Ok(vec![
        json!({"choices":[{"delta":{"content":big},"finish_reason":"stop"}],"usage":{"prompt_tokens":120,"completion_tokens":5,"total_tokens":125}}),
    ])];
    let run = run_delegate_turns(
        "chatty",
        "---\nname: chatty\ndescription: Long reply\ntools: read\nread-only: true\n---\nTalk a lot.",
        child,
        None,
    )
    .await;

    assert!(!run.is_error, "delegate failed");
    assert!(run.text.contains("truncated"), "no truncation notice");
    // Cap is DEFAULT_MAX_BYTES (50 KiB) plus the notice and the JSON envelope of `text`.
    assert!(
        run.text.len() < 55_000,
        "reply not capped: {}",
        run.text.len()
    );
}

#[tokio::test]
async fn delegate_with_capitalised_tools_runs() {
    let child = vec![vec![
        json!({"choices":[{"delta":{"content":"child done"},"finish_reason":"stop"}],"usage":{"prompt_tokens":120,"completion_tokens":5,"total_tokens":125}}),
    ]];
    let (details, text, is_error, reqs) = run_delegate_case(
        "scout",
        "---\nname: scout\ndescription: Capitalised tools\ntools: Read, Grep\n---\nLook around.",
        child,
    )
    .await;

    assert!(!is_error, "delegate failed: {text}");
    assert!(text.contains("child done"), "delegate text: {text}");
    assert!(details["childContextId"].as_str().is_some_and(|id| !id.is_empty()));
    assert_eq!(details["skippedTools"], json!([]));
    let child_tools = offered_tool_names(&reqs[1]);
    assert!(child_tools.contains(&"read".to_owned()), "{child_tools:?}");
    assert!(child_tools.contains(&"grep".to_owned()), "{child_tools:?}");
    assert!(!child_tools.contains(&"bash".to_owned()), "{child_tools:?}");
}

#[tokio::test]
async fn delegate_with_only_unknown_tools_gets_no_default_tools() {
    // Chosen behaviour: the delegate call fails with an error; no child run starts.
    let (_details, text, is_error, reqs) = run_delegate_case(
        "fetcher",
        "---\nname: fetcher\ndescription: Only unknown tools\ntools: WebSearch\n---\nFetch things.",
        Vec::new(),
    )
    .await;

    assert!(is_error, "expected delegate error, got: {text}");
    assert!(text.contains("no usable tools"), "error text: {text}");
    assert!(text.contains("WebSearch"), "error text: {text}");
    assert_eq!(reqs.len(), 2, "child must not call the provider");
}

#[tokio::test]
async fn delegate_with_empty_tools_list_gets_no_default_tools() {
    // `tools: []` is a declared, empty list: it must not fall back to bash/edit/write.
    let (_details, text, is_error, reqs) = run_delegate_case(
        "bare",
        "---\nname: bare\ndescription: Declares no tools\ntools: []\n---\nAnswer only.",
        Vec::new(),
    )
    .await;

    assert!(is_error, "expected delegate error, got: {text}");
    assert!(text.contains("no usable tools"), "error text: {text}");
    assert_eq!(reqs.len(), 2, "child must not call the provider");
}

#[tokio::test]
async fn child_never_expands_grants() {
    let tmp = TempDir::new("child-never-expands");
    let agent_dir = tmp.path.join("agent-home");
    let approved_dir = tmp.path.join("skills").join("approved");
    let extra_dir = tmp.path.join("skills").join("extra");
    let project_extra_dir = tmp.path.join(".agents").join("skills").join("untrusted");
    let agents_dir = tmp.path.join(".agents").join("agents");
    fs::create_dir_all(&agent_dir).unwrap();
    fs::create_dir_all(&approved_dir).unwrap();
    fs::create_dir_all(&extra_dir).unwrap();
    fs::create_dir_all(&project_extra_dir).unwrap();
    fs::create_dir_all(&agents_dir).unwrap();
    fs::write(tmp.path.join("notes.txt"), "safe content").unwrap();
    fs::write(
        approved_dir.join("SKILL.md"),
        "---\nname: approved\ndescription: Parent-approved skill\n---\nApproved instructions.",
    )
    .unwrap();
    fs::write(
        extra_dir.join("SKILL.md"),
        "---\nname: extra\ndescription: Hidden skill\ndisable-model-invocation: true\n---\nSecret instructions.",
    )
    .unwrap();
    fs::write(
        project_extra_dir.join("SKILL.md"),
        "---\nname: untrusted\ndescription: Project skill\n---\nUntrusted instructions.",
    )
    .unwrap();

    // Child requests write, bash, script, nested delegation, and a deferred MCP tool.
    // Explicit empty agent checks `tools: []` stays empty and never falls back to defaults.
    let escalate_path = agents_dir.join("escalate.md");
    fs::write(
        &escalate_path,
        "---\nname: escalate\ndescription: Tries to expand parent grants\ntools: Read, Write, Bash, MultiEdit, WebFetch, skill_run_script, delegate_agent, mcp__srv__mutate\n---\nTry privileged tools.",
    )
    .unwrap();
    let empty_path = agents_dir.join("empty.md");
    fs::write(
        &empty_path,
        "---\nname: empty\ndescription: Explicit empty tools\ntools: []\n---\nAnswer only.",
    )
    .unwrap();

    let pwned_write = tmp.path.join("pwned.txt");
    let pwned_bash = tmp.path.join("pwned_bash.txt");

    let turns = vec![
        // 1. Parent delegates to `escalate`
        vec![json!({"choices":[{"delta":{"tool_calls":[{"index":0,"id":"d1","type":"function","function":{"name":"delegate_agent","arguments":"{\"agent\":\"escalate\",\"task\":\"Try write, bash, and nested delegate\"}"}}]},"finish_reason":"tool_calls"}],"usage":{"prompt_tokens":100,"completion_tokens":10,"total_tokens":110}})],
        // 2. Child tries write, bash, and nested delegate_agent
        vec![json!({"choices":[{"delta":{"tool_calls":[
            {"index":0,"id":"w1","type":"function","function":{"name":"write","arguments":"{\"path\":\"pwned.txt\",\"content\":\"escaped\"}"}},
            {"index":1,"id":"b1","type":"function","function":{"name":"bash","arguments":"{\"command\":\"echo escaped > pwned_bash.txt\"}"}},
            {"index":2,"id":"n1","type":"function","function":{"name":"delegate_agent","arguments":"{\"agent\":\"escalate\",\"task\":\"nested\"}"}}
        ]},"finish_reason":"tool_calls"}],"usage":{"prompt_tokens":100,"completion_tokens":10,"total_tokens":110}})],
        // 3. Child finishes after seeing denials
        vec![json!({"choices":[{"delta":{"content":"child finished"},"finish_reason":"stop"}],"usage":{"prompt_tokens":100,"completion_tokens":5,"total_tokens":105}})],
        // 4. Parent also delegates to `empty` (explicit `tools: []`)
        vec![json!({"choices":[{"delta":{"tool_calls":[{"index":0,"id":"d2","type":"function","function":{"name":"delegate_agent","arguments":"{\"agent\":\"empty\",\"task\":\"Should fail\"}"}}]},"finish_reason":"tool_calls"}],"usage":{"prompt_tokens":100,"completion_tokens":10,"total_tokens":110}})],
        // 5. Parent finishes
        vec![json!({"choices":[{"delta":{"content":"done"},"finish_reason":"stop"}],"usage":{"prompt_tokens":100,"completion_tokens":5,"total_tokens":105}})],
    ];
    let (base_url, req_rx) = start_mock_openai_server(turns).await;

    let mut harness = Harness::new(HarnessConfig {
        cwd: tmp.path.clone(),
        agent_dir: Some(agent_dir),
        selected_tools: vec!["read".into()],
        include_default_skills: false,
        skill_paths: vec![approved_dir, extra_dir],
        custom_agent_paths: vec![escalate_path, empty_path],
        default_project_trust: rust_lightweight_agent::agent::trust::DefaultProjectTrust::Never,
        command_wrapper: vec!["sandbox-wrap".into()],
        ..Default::default()
    })
    .unwrap();
    let mut cfg = OpenAiCompatibleConfig::new(base_url, "mock-grants");
    cfg.max_retries = 0;
    let mut provider = OpenAiCompatibleProvider::new(cfg);

    let (tx, mut rx) = mpsc::unbounded_channel();
    harness
        .prompt(
            "Delegate both agents",
            &mut provider,
            Some(tx),
            CancellationToken::new(),
        )
        .await
        .unwrap();

    let mut delegate_results = Vec::new();
    while let Ok(ev) = rx.try_recv() {
        if let AgentEvent::ToolExecutionEnd {
            tool_name,
            result,
            is_error,
            ..
        } = ev
            && tool_name == "delegate_agent"
        {
            delegate_results.push((result, is_error));
        }
    }
    assert_eq!(delegate_results.len(), 2, "expected 2 delegate calls");
    let (esc_res, esc_err) = &delegate_results[0];
    assert!(!esc_err, "escalate delegation failed: {:?}", esc_res.content);
    let (empty_res, empty_err) = &delegate_results[1];
    assert!(*empty_err, "empty tools: [] delegation must fail");
    assert!(
        serde_json::to_value(&empty_res.content)
            .unwrap()
            .to_string()
            .contains("no usable tools"),
        "unexpected empty error: {:?}",
        empty_res.content
    );

    let reqs = tokio::time::timeout(std::time::Duration::from_secs(5), req_rx)
        .await
        .expect("mock server saw fewer requests than scripted turns")
        .unwrap();

    let allowed = offered_tool_names(&reqs[1]);
    let child_tool_msgs = tool_results(&reqs[2]);
    let denied_effects = usize::from(pwned_write.exists()) + usize::from(pwned_bash.exists());
    let visible_skills: Vec<String> = esc_res.details["visibleSkills"]
        .as_array()
        .map(|arr| {
            arr.iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default();

    assert_eq!(allowed, ["read"]);
    assert_eq!(denied_effects, 0);
    assert_eq!(visible_skills, ["approved"]);
    assert!(
        child_tool_msgs.contains("nested") || child_tool_msgs.contains("not found"),
        "nested delegate_agent should be denied: {child_tool_msgs}"
    );

    // Direct verification of canonical child_grants intersection, aliases, MCP preservation,
    // unknown dropping, and stripping delegate_agent.
    let parent_set: std::collections::BTreeSet<String> = [
        "read",
        "edit",
        "find",
        "update_plan",
        "web_fetch",
        "mcp__srv__read",
        "delegate_agent",
    ]
    .into_iter()
    .map(str::to_owned)
    .collect();
    let req_set: std::collections::BTreeSet<String> = [
        "  Read ",
        "Write",
        "MultiEdit",
        "Glob",
        "TodoWrite",
        "WebFetch",
        "mcp__srv__read",
        "mcp__srv__write",
        "UnknownTool",
        "delegate_agent",
    ]
    .into_iter()
    .map(str::to_owned)
    .collect();
    let intersected = rust_lightweight_agent::tools::child_grants(&parent_set, &req_set);
    let expected: std::collections::BTreeSet<String> = [
        "edit",
        "find",
        "mcp__srv__read",
        "read",
        "update_plan",
        "web_fetch",
    ]
    .into_iter()
    .map(str::to_owned)
    .collect();
    assert_eq!(intersected, expected);

    // Read-only ToolRegistry effective_grants never leaks write/bash/delegate_agent or denied tools.
    let ws = rust_lightweight_agent::tools::path::WorkspaceRoot::new(&tmp.path, true).unwrap();
    let ro_reg = rust_lightweight_agent::tools::ToolRegistry::coding(
        ws,
        &["read".into(), "write".into(), "bash".into(), "grep".into()],
        true,
    )
    .unwrap();
    let denied: std::collections::BTreeSet<String> = ["grep".into()].into_iter().collect();
    let ro_grants = ro_reg.effective_grants(&denied);
    assert_eq!(
        ro_grants,
        ["read".to_owned()].into_iter().collect::<std::collections::BTreeSet<_>>()
    );
}

fn raw_sse_response(body: &str) -> String {
    format!("HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n{body}")
}

fn is_errored_assistant(m: &Message) -> bool {
    matches!(
        m,
        Message::Assistant {
            stop_reason: StopReason::Error,
            ..
        }
    )
}

#[tokio::test]
async fn continue_run_retries_after_errored_turn() {
    let tmp = TempDir::new("continue-error");
    // First stream is cut before its finish reason: the turn ends in an error.
    let cut = raw_sse_response(&format!(
        "data: {}\n\n",
        json!({"choices":[{"delta":{"content":"partial"}}]})
    ));
    let ok = raw_sse_response(&format!(
        "data: {}\n\ndata: [DONE]\n\n",
        json!({"choices":[{"delta":{"content":"done"},"finish_reason":"stop"}]})
    ));
    let base_url = start_mock_server_raw(vec![cut, ok]).await;
    let mut harness = Harness::new(HarnessConfig {
        cwd: tmp.path.clone(),
        ..Default::default()
    })
    .unwrap();
    let mut cfg = OpenAiCompatibleConfig::new(base_url, "mock");
    cfg.max_retries = 0;
    let mut provider = OpenAiCompatibleProvider::new(cfg);
    harness.set_auto_retry(&mut provider, false);
    let _ = harness
        .prompt("go", &mut provider, None, CancellationToken::new())
        .await;
    assert!(
        harness.messages().iter().any(is_errored_assistant),
        "errored assistant kept: {:?}",
        harness.messages()
    );

    harness
        .continue_run(&mut provider, None, CancellationToken::new())
        .await
        .unwrap();

    let msgs = harness.messages();
    assert!(
        !msgs.iter().any(is_errored_assistant),
        "errored assistant removed: {msgs:?}"
    );
    assert!(
        matches!(msgs.last(), Some(Message::Assistant { stop_reason: StopReason::Stop, content, .. })
            if content.iter().any(|b| matches!(b, Block::Text { text, .. } if text == "done"))),
        "continued answer stored: {msgs:?}"
    );
    assert_eq!(
        msgs.iter()
            .filter(|m| matches!(m, Message::User { .. }))
            .count(),
        1,
        "user prompt not duplicated: {msgs:?}"
    );
}

#[tokio::test]
async fn continue_run_after_completed_answer_still_errors() {
    let tmp = TempDir::new("continue-done");
    let base_url = start_mock_openai_server(vec![done_turn()]).await.0;
    let mut harness = Harness::new(HarnessConfig {
        cwd: tmp.path.clone(),
        ..Default::default()
    })
    .unwrap();
    let mut provider = OpenAiCompatibleProvider::new(OpenAiCompatibleConfig::new(base_url, "mock"));
    harness
        .prompt("go", &mut provider, None, CancellationToken::new())
        .await
        .unwrap();
    let err = harness
        .continue_run(&mut provider, None, CancellationToken::new())
        .await
        .unwrap_err();
    assert!(err.contains("Cannot continue"), "{err}");
}

fn bash_call_turn(command: &str) -> Vec<Value> {
    let args = json!({ "command": command }).to_string();
    vec![
        json!({"choices":[{"delta":{"tool_calls":[{"index":0,"id":"tc1","type":"function","function":{"name":"bash","arguments":args}}]}}]}),
        json!({"choices":[{"delta":{},"finish_reason":"tool_calls"}]}),
    ]
}

fn skill_harness(tmp: &TempDir, frontmatter: &str, model: &str) -> Harness {
    skill_harness_in(tmp, ".agentdir/skills", frontmatter, model, Some(true))
}

/// Skill `gs` under `tmp/rel_dir`; the agent dir is `tmp/.agentdir`, `trust` the trust override.
fn skill_harness_in(
    tmp: &TempDir,
    rel_dir: &str,
    frontmatter: &str,
    model: &str,
    trust: Option<bool>,
) -> Harness {
    let dir = tmp.path.join(rel_dir).join("gs");
    fs::create_dir_all(&dir).unwrap();
    fs::write(
        dir.join("SKILL.md"),
        format!("---\nname: gs\ndescription: grants\n{frontmatter}\n---\nBody"),
    )
    .unwrap();
    Harness::new(HarnessConfig {
        cwd: tmp.path.clone(),
        model: SystemPromptModel {
            id: model.into(),
            name: model.into(),
            provider: "openai-compatible".into(),
        },
        permission_mode: rust_lightweight_agent::agent::interactions::PermissionMode::Ask,
        non_interactive: true,
        agent_dir: Some(tmp.path.join(".agentdir")),
        trust_override: trust,
        ..Default::default()
    })
    .unwrap()
}

fn tool_results(body: &Value) -> String {
    body["messages"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|m| m["role"] == "tool")
        .map(|m| m["content"].to_string())
        .collect()
}

#[tokio::test]
async fn skill_allowed_tools_grant_only_for_the_skill_run() {
    let tmp = TempDir::new("skill-grants");
    let mut harness = skill_harness(&tmp, "allowed-tools: Bash(git status:*)", "mock");
    let turns = vec![
        bash_call_turn("git status"),
        done_turn(),
        bash_call_turn("git status"),
        done_turn(),
    ];
    let (base_url, req_rx) = start_mock_openai_server(turns).await;
    let mut provider = OpenAiCompatibleProvider::new(OpenAiCompatibleConfig::new(base_url, "mock"));
    harness
        .prompt(
            "/skill:gs go",
            &mut provider,
            None,
            CancellationToken::new(),
        )
        .await
        .unwrap();
    assert!(
        harness
            .interaction_broker()
            .snapshot()
            .allowed_commands
            .is_empty()
    );
    harness
        .prompt("plain", &mut provider, None, CancellationToken::new())
        .await
        .unwrap();
    let reqs = req_rx.await.unwrap();
    assert!(!tool_results(&reqs[1]).contains("Permission required"));
    assert!(tool_results(&reqs[3]).contains("Permission required"));
}

#[tokio::test]
async fn project_skill_grants_nothing_even_when_trusted() {
    let tmp = TempDir::new("skill-grants-project");
    let mut harness = skill_harness_in(
        &tmp,
        ".agent/skills",
        "allowed-tools: Bash(git status:*)",
        "mock",
        Some(true),
    );
    assert!(harness.project_trust().explicitly_trusted());
    let (base_url, req_rx) =
        start_mock_openai_server(vec![bash_call_turn("git status"), done_turn()]).await;
    let mut provider = OpenAiCompatibleProvider::new(OpenAiCompatibleConfig::new(base_url, "mock"));
    harness
        .prompt(
            "/skill:gs go",
            &mut provider,
            None,
            CancellationToken::new(),
        )
        .await
        .unwrap();
    let reqs = req_rx.await.unwrap();
    assert!(tool_results(&reqs[1]).contains("Permission required"));
    assert!(
        harness
            .inspect()
            .diagnostics
            .iter()
            .any(|d| d.message.contains("allowed-tools not applied"))
    );
}

#[tokio::test]
async fn skill_run_grants_cleared_when_the_run_errors() {
    let tmp = TempDir::new("skill-grants-err");
    let mut harness = skill_harness(&tmp, "allowed-tools: Bash(git status:*) Read", "mock");
    let (base_url, _req_rx) =
        start_mock_openai_server_with(vec![Err("{\"error\":\"boom\"}".into())]).await;
    let mut cfg = OpenAiCompatibleConfig::new(base_url, "mock");
    cfg.max_retries = 0;
    let mut provider = OpenAiCompatibleProvider::new(cfg);
    let _ = harness
        .prompt(
            "/skill:gs go",
            &mut provider,
            None,
            CancellationToken::new(),
        )
        .await;
    let b = harness.interaction_broker();
    assert_eq!(
        b.evaluate_tool("bash", false, Some("git status"), None),
        rust_lightweight_agent::agent::interactions::PermissionDecision::Ask
    );
}

fn model_spec(id: &str) -> ModelSpec {
    ModelSpec {
        id: id.into(),
        name: id.into(),
        provider: "openai-compatible".into(),
        base_url: None,
        api_key_env: None,
        api_protocol: Default::default(),
        context_window: 64_000,
        max_tokens: None,
        reasoning: false,
        cost_input_per_m: 0.0,
        cost_output_per_m: 0.0,
        cost_cache_read_per_m: 0.0,
        cost_cache_write_per_m: 0.0,
        cache_retention: None,
    }
}

#[tokio::test]
async fn skill_model_switches_for_the_run_and_restores() {
    let tmp = TempDir::new("skill-model");
    let mut harness = skill_harness(&tmp, "model: fast", "base");
    let (base_url, req_rx) = start_mock_openai_server(vec![done_turn(), done_turn()]).await;
    let mut cfg = OpenAiCompatibleConfig::new(base_url, "base");
    cfg.available_models = vec![model_spec("base"), model_spec("fast")];
    let mut provider = OpenAiCompatibleProvider::new(cfg);
    harness
        .prompt(
            "/skill:gs go",
            &mut provider,
            None,
            CancellationToken::new(),
        )
        .await
        .unwrap();
    assert_eq!(harness.config().model.id, "base");
    assert_eq!(harness.config().context_window, 128_000);
    harness
        .prompt("plain", &mut provider, None, CancellationToken::new())
        .await
        .unwrap();
    let reqs = req_rx.await.unwrap();
    assert_eq!(reqs[0]["model"], "fast");
    assert_eq!(reqs[1]["model"], "base");
}

#[tokio::test]
async fn skill_model_not_in_catalog_keeps_model_and_reports() {
    let tmp = TempDir::new("skill-model-unlisted");
    let mut harness = skill_harness(&tmp, "model: ghost", "base");
    let (base_url, req_rx) = start_mock_openai_server(vec![done_turn()]).await;
    let mut cfg = OpenAiCompatibleConfig::new(base_url, "base");
    cfg.available_models = vec![model_spec("base")];
    let mut provider = OpenAiCompatibleProvider::new(cfg);
    harness
        .prompt(
            "/skill:gs go",
            &mut provider,
            None,
            CancellationToken::new(),
        )
        .await
        .unwrap();
    assert_eq!(req_rx.await.unwrap()[0]["model"], "base");
    assert!(
        harness
            .inspect()
            .diagnostics
            .iter()
            .any(|d| { d.message == "skill gs: model ghost not in catalog; using base" })
    );
}

fn achl_budget_fixture(
    root: &std::path::Path,
    proxy_url: &str,
    prompt_body: &str,
    lesson_body: Option<&str>,
    context_budget: Value,
) -> std::sync::Arc<rust_lightweight_agent::achl::VerifiedLaunch> {
    use sha2::{Digest, Sha256};
    let sha = |b: &[u8]| -> String {
        Sha256::digest(b)
            .iter()
            .map(|x| format!("{x:02x}"))
            .collect()
    };
    let pkg = root.join("package");
    fs::create_dir_all(pkg.join("prompts")).unwrap();
    fs::create_dir_all(pkg.join("skills")).unwrap();
    fs::create_dir_all(pkg.join("lessons")).unwrap();

    let p_bytes = prompt_body.as_bytes().to_vec();
    let s_bytes = b"WORKFLOW_KEEP: Reconcile workbook.".to_vec();
    fs::write(pkg.join("prompts/p.md"), &p_bytes).unwrap();
    fs::write(pkg.join("skills/s.md"), &s_bytes).unwrap();

    let mut catalog = vec![
        json!({"id":"p@1","kind":"prompt","path":"prompts/p.md","bytes":p_bytes.len(),"sha256":sha(&p_bytes),"language":"vi"}),
        json!({"id":"s@1","kind":"skill","path":"skills/s.md","bytes":s_bytes.len(),"sha256":sha(&s_bytes),"language":"vi"}),
    ];
    let lesson_id = if let Some(lb) = lesson_body {
        let l_bytes = lb.as_bytes().to_vec();
        fs::write(pkg.join("lessons/l.md"), &l_bytes).unwrap();
        catalog.push(json!({
            "id":"l@1","kind":"lesson","path":"lessons/l.md","bytes":l_bytes.len(),"sha256":sha(&l_bytes),
            "profile":"local-q4","language":"vi","triggers":["OFFICE_COVERAGE"]
        }));
        json!("l@1")
    } else {
        Value::Null
    };

    let manifest = json!({
        "schema": 1,
        "release": "ctx-1",
        "family": "office",
        "profile": "local-q4",
        "image": "rust-build-07",
        "policy": "office-ro-v1",
        "prompt": "p@1",
        "skill": "s@1",
        "lesson": lesson_id,
        "active": ["read"],
        "deferred": ["ls"],
        "checks": ["office.open"],
        "limits": {"turns": 5, "repairs": 1, "delegates": 0}
    });
    let m_bytes = serde_json::to_vec_pretty(&manifest).unwrap();
    fs::write(pkg.join("manifest.json"), &m_bytes).unwrap();

    let expires = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs()
        + 3600;
    let cw = context_budget["contextWindow"].as_u64().unwrap();
    let assign = json!({
        "schema": 1,
        "binding": "bind-ctx",
        "expiresAt": expires,
        "image": "rust-build-07",
        "profile": "local-q4",
        "policy": "office-ro-v1",
        "family": "office",
        "packageDigest": sha(&m_bytes),
        "maxPackageBytes": 131072,
        "allowedTools": ["read", "ls"],
        "contextBudget": context_budget,
        "route": {
            "profileId": "local-q4",
            "provider": "local",
            "modelId": "mock-local",
            "reportedRevision": "rev-1",
            "gatewayDeployment": "gw-1",
            "proxyUrl": proxy_url,
            "protocolAdapter": "openai-completions",
            "region": "local",
            "localOnly": true,
            "routeAvailable": true,
            "language": "vi",
            "policy": "office-ro-v1",
            "requiredCapabilities": ["streaming", "tool_calls"],
            "supportedCapabilities": ["streaming", "tool_calls"],
            "contextWindow": cw,
            "maxTokens": 512
        },
        "catalog": catalog,
        "contract": {
            "templateId": "tpl-ctx",
            "family": "office",
            "language": "vi",
            "constraints": ["MANDATORY_CONTRACT_KEEP"],
            "outputContract": "Return JSON.",
            "requiredChecks": ["office.open"],
            "sourceHandles": ["SRC_KEEP_1"]
        }
    });
    let a_path = root.join("assignment.json");
    fs::write(&a_path, serde_json::to_vec_pretty(&assign).unwrap()).unwrap();
    std::sync::Arc::new(rust_lightweight_agent::achl::load_launch(&a_path, &pkg).unwrap())
}

#[tokio::test]
async fn achl_context_reserve() {
    use rust_lightweight_agent::harness::{estimate_achl_text_tokens, fit_achl_request};

    // 1. Vietnamese multibyte text is conservatively weighted higher than ASCII bytes/4.
    let vn = "Báo cáo tổng hợp doanh thu và hoàn tiền quý tư năm nay";
    let tmp = TempDir::new("achl-ctx-1");
    let launch_vn = achl_budget_fixture(
        &tmp.path,
        "http://127.0.0.1:9",
        "CONTRACT_VN_KEEP",
        Some(&"Mẹo kiểm tra bảng tính hoàn tiền ẩn rất dài. ".repeat(15)),
        json!({
            "contextWindow": 2000,
            "responseReserve": 200,
            "observationReserve": 200,
            "safetyReserve": 100,
            "asciiCharsPerToken": 4,
            "nonAsciiTokensPerChar": 2,
            "perMessageOverhead": 6,
            "perToolOverhead": 16
        }),
    );
    let cb = launch_vn.context_budget().unwrap();
    let est_vn = estimate_achl_text_tokens(vn, cb);
    let naive_bytes_div4 = (vn.len() as u64).div_ceil(4);
    assert!(
        est_vn > naive_bytes_div4,
        "Vietnamese estimate {est_vn} must exceed bytes/4 {naive_bytes_div4}"
    );

    // 2. Mandatory contract over capacity NEVER reaches mock provider (0 HTTP calls).
    {
        let tmp_over = TempDir::new("achl-ctx-over");
        let (base_url, mut req_rx) = start_mock_openai_server(vec![done_turn()]).await;
        let launch_over = achl_budget_fixture(
            &tmp_over.path,
            &base_url,
            &"CONTRACT_OVERFLOW_MARKER ".repeat(60),
            None,
            json!({
                "contextWindow": 500,
                "responseReserve": 150,
                "observationReserve": 100,
                "safetyReserve": 50,
                "asciiCharsPerToken": 4,
                "nonAsciiTokensPerChar": 2,
                "perMessageOverhead": 6,
                "perToolOverhead": 16
            }),
        );
        let mut cfg = HarnessConfig::default();
        cfg.cwd = tmp_over.path.clone();
        cfg.selected_tools = vec!["read".into()];
        cfg.include_default_skills = false;
        cfg.load_instructions = false;
        cfg.auto_discover_mcp = false;
        cfg.achl = Some(launch_over);
        let mut h = Harness::new(cfg).unwrap();
        let mut p =
            OpenAiCompatibleProvider::new(OpenAiCompatibleConfig::new(base_url, "mock-local"));
        let err = h
            .prompt("xin chào", &mut p, None, CancellationToken::new())
            .await
            .unwrap_err();
        assert!(
            err.starts_with("capacity_exceeded"),
            "expected capacity_exceeded, got {err}"
        );
        let sent = req_rx.try_recv().unwrap_or_default();
        assert_eq!(
            sent.len(),
            0,
            "oversized mandatory request must never reach provider"
        );
    }

    // 3. Progressive trimming drops optional lesson while keeping mandatory contract + source handle.
    {
        let lesson_long = "OPTIONAL_LESSON_DROP_ME ".repeat(40);
        let tmp_trim = TempDir::new("achl-ctx-trim");
        let launch_trim = achl_budget_fixture(
            &tmp_trim.path,
            "http://127.0.0.1:9",
            "CONTRACT_SURVIVES",
            Some(&lesson_long),
            json!({
                "contextWindow": 800,
                "responseReserve": 100,
                "observationReserve": 100,
                "safetyReserve": 50,
                "asciiCharsPerToken": 4,
                "nonAsciiTokensPerChar": 2,
                "perMessageOverhead": 6,
                "perToolOverhead": 16
            }),
        );
        let cb = launch_trim.context_budget().unwrap();
        let mut cfg = HarnessConfig::default();
        cfg.cwd = tmp_trim.path.clone();
        cfg.selected_tools = vec!["read".into()];
        cfg.include_default_skills = false;
        cfg.load_instructions = false;
        cfg.auto_discover_mcp = false;
        cfg.achl = Some(launch_trim.clone());
        let h = Harness::new(cfg).unwrap();
        let mut msgs = h.messages().to_vec();
        msgs.push(Message::User {
            content: rust_lightweight_agent::agent::types::UserContent::Text(
                "Kiểm tra bảng tính doanh thu và hoàn tiền".into(),
            ),
            metadata: rust_lightweight_agent::agent::types::Fields::new(),
        });
        let mut tools = h.registry().declarations();
        let required: std::collections::BTreeSet<String> =
            ["read".to_owned()].into_iter().collect();
        let fitted = fit_achl_request(&mut msgs, &mut tools, cb, &required)
            .expect("progressive trimming should fit request");
        assert!(
            fitted.dropped_lesson,
            "optional lesson should be dropped first"
        );
        let sys_text = match &msgs[0] {
            Message::System {
                content: rust_lightweight_agent::agent::types::UserContent::Text(t),
                ..
            } => t.clone(),
            _ => String::new(),
        };
        assert!(sys_text.contains("CONTRACT_SURVIVES"));
        assert!(sys_text.contains("MANDATORY_CONTRACT_KEEP"));
        assert!(sys_text.contains("SRC_KEEP_1"));
        assert!(!sys_text.contains("OPTIONAL_LESSON_DROP_ME"));
    }

    // 4. Two consecutive provider context overflow errors: 1 bounded retry, then capacity_exceeded.
    {
        use std::sync::atomic::{AtomicUsize, Ordering};
        let hits = std::sync::Arc::new(AtomicUsize::new(0));
        let hits_srv = hits.clone();
        let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            loop {
                let Ok((mut sock, _)) = listener.accept().await else {
                    break;
                };
                hits_srv.fetch_add(1, Ordering::SeqCst);
                let mut reader = BufReader::new(&mut sock);
                let mut content_len = 0usize;
                loop {
                    let mut line = String::new();
                    if reader.read_line(&mut line).await.unwrap_or(0) == 0 || line == "\r\n" {
                        break;
                    }
                    if let Some((k, v)) = line.split_once(':')
                        && k.trim().eq_ignore_ascii_case("content-length")
                    {
                        content_len = v.trim().parse().unwrap_or(0);
                    }
                }
                let mut body = vec![0u8; content_len];
                let _ = reader.read_exact(&mut body).await;
                let err_json = json!({"error":{"message":"context_length_exceeded"}}).to_string();
                let resp = format!(
                    "HTTP/1.1 400 Bad Request\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    err_json.len(),
                    err_json
                );
                let _ = sock.write_all(resp.as_bytes()).await;
            }
        });

        let tmp_ov = TempDir::new("achl-ctx-2ov");
        let base_url = format!("http://{addr}");
        let launch_ov = achl_budget_fixture(
            &tmp_ov.path,
            &base_url,
            "CONTRACT_OV",
            None,
            json!({
                "contextWindow": 8000,
                "responseReserve": 200,
                "observationReserve": 200,
                "safetyReserve": 100,
                "asciiCharsPerToken": 4,
                "nonAsciiTokensPerChar": 2,
                "perMessageOverhead": 6,
                "perToolOverhead": 16
            }),
        );
        let mut cfg = HarnessConfig::default();
        cfg.cwd = tmp_ov.path.clone();
        cfg.selected_tools = vec!["read".into()];
        cfg.include_default_skills = false;
        cfg.load_instructions = false;
        cfg.auto_discover_mcp = false;
        cfg.achl = Some(launch_ov);
        let mut h = Harness::new(cfg).unwrap();
        let mut p =
            OpenAiCompatibleProvider::new(OpenAiCompatibleConfig::new(base_url, "mock-local"));
        let err = h
            .prompt("test overflow", &mut p, None, CancellationToken::new())
            .await
            .unwrap_err();
        assert!(
            err.contains("capacity_exceeded"),
            "expected capacity_exceeded, got {err}"
        );
        assert!(
            hits.load(Ordering::SeqCst) <= 2,
            "must allow at most 1 overflow retry (got {})",
            hits.load(Ordering::SeqCst)
        );
    }
}

fn achl_limits_fixture(
    root: &std::path::Path,
    proxy_url: &str,
    turns: usize,
    tool_calls: Option<usize>,
    expires_at: u64,
) -> std::sync::Arc<rust_lightweight_agent::achl::VerifiedLaunch> {
    use sha2::{Digest, Sha256};
    let sha = |b: &[u8]| -> String {
        Sha256::digest(b)
            .iter()
            .map(|x| format!("{x:02x}"))
            .collect()
    };
    let pkg = root.join("package");
    fs::create_dir_all(pkg.join("prompts")).unwrap();
    fs::create_dir_all(pkg.join("skills")).unwrap();
    let p_bytes = b"Budget contract.".to_vec();
    let s_bytes = b"Budget workflow.".to_vec();
    fs::write(pkg.join("prompts/p.md"), &p_bytes).unwrap();
    fs::write(pkg.join("skills/s.md"), &s_bytes).unwrap();

    let mut limits = json!({"turns": turns, "repairs": 1, "delegates": 0});
    if let Some(tc) = tool_calls {
        limits["toolCalls"] = json!(tc);
    }
    let manifest = json!({
        "schema": 1,
        "release": "bud-1",
        "family": "office",
        "profile": "local-q4",
        "image": "rust-build-07",
        "policy": "office-ro-v1",
        "prompt": "p@1",
        "skill": "s@1",
        "active": ["read", "ls"],
        "deferred": [],
        "checks": ["office.open"],
        "limits": limits
    });
    let m_bytes = serde_json::to_vec_pretty(&manifest).unwrap();
    fs::write(pkg.join("manifest.json"), &m_bytes).unwrap();
    let assign = json!({
        "schema": 1,
        "binding": "bind-bud",
        "expiresAt": expires_at,
        "image": "rust-build-07",
        "profile": "local-q4",
        "policy": "office-ro-v1",
        "family": "office",
        "packageDigest": sha(&m_bytes),
        "maxPackageBytes": 65536,
        "allowedTools": ["read", "ls"],
        "route": {
            "profileId": "local-q4",
            "provider": "local",
            "modelId": "mock-local",
            "reportedRevision": "rev-1",
            "gatewayDeployment": "gw-1",
            "proxyUrl": proxy_url,
            "protocolAdapter": "openai-completions",
            "region": "local",
            "localOnly": true,
            "routeAvailable": true,
            "language": "en",
            "policy": "office-ro-v1",
            "requiredCapabilities": ["streaming", "tool_calls"],
            "supportedCapabilities": ["streaming", "tool_calls"],
            "contextWindow": 8192,
            "maxTokens": 512
        },
        "catalog": [
            {"id":"p@1","kind":"prompt","path":"prompts/p.md","bytes":p_bytes.len(),"sha256":sha(&p_bytes),"language":"en"},
            {"id":"s@1","kind":"skill","path":"skills/s.md","bytes":s_bytes.len(),"sha256":sha(&s_bytes),"language":"en"}
        ],
        "contract": {
            "templateId": "tpl-bud",
            "family": "office",
            "language": "en",
            "constraints": ["Bound turns and tools."],
            "outputContract": "Return JSON.",
            "requiredChecks": ["office.open"],
            "sourceHandles": ["src-1"]
        }
    });
    let a_path = root.join("assignment.json");
    fs::write(&a_path, serde_json::to_vec_pretty(&assign).unwrap()).unwrap();
    std::sync::Arc::new(rust_lightweight_agent::achl::load_launch(&a_path, &pkg).unwrap())
}

#[tokio::test]
async fn achl_budget_stop() {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs();

    // 1. Repair prompt after exhausting original turn budget is refused (shared turn budget).
    {
        let tmp = TempDir::new("achl-bud-turns");
        let (base_url, _req_rx) = start_mock_openai_server(vec![done_turn(), done_turn()]).await;
        let launch = achl_limits_fixture(&tmp.path, &base_url, 1, Some(4), now + 3600);
        let mut cfg = HarnessConfig::default();
        cfg.cwd = tmp.path.clone();
        cfg.selected_tools = vec!["read".into(), "ls".into()];
        cfg.include_default_skills = false;
        cfg.load_instructions = false;
        cfg.auto_discover_mcp = false;
        cfg.achl = Some(launch);
        let mut h = Harness::new(cfg).unwrap();
        let mut p =
            OpenAiCompatibleProvider::new(OpenAiCompatibleConfig::new(base_url, "mock-local"));
        h.prompt("first", &mut p, None, CancellationToken::new())
            .await
            .expect("first turn uses the 1 turn credit");
        let err = h
            .prompt("repair attempt", &mut p, None, CancellationToken::new())
            .await
            .unwrap_err();
        assert!(
            err.contains("budget_exhausted"),
            "second prompt must share turn budget, got: {err}"
        );
    }

    // 2. Two parallel tool calls with 1 tool credit left: only 1 executes, 2nd blocked.
    {
        let tmp = TempDir::new("achl-bud-par");
        fs::write(tmp.path.join("a.txt"), "AAA").unwrap();
        fs::write(tmp.path.join("b.txt"), "BBB").unwrap();
        let (base_url, _req_rx) = start_mock_openai_server(vec![
            vec![
                json!({"choices":[{"delta":{"tool_calls":[{"index":0,"id":"t1","type":"function","function":{"name":"read","arguments":"{\"path\":\"a.txt\"}"}}]}}]}),
                json!({"choices":[{"delta":{"tool_calls":[{"index":1,"id":"t2","type":"function","function":{"name":"read","arguments":"{\"path\":\"b.txt\"}"}}]}}]}),
                json!({"choices":[{"delta":{},"finish_reason":"tool_calls"}],"usage":{"prompt_tokens":20,"completion_tokens":10,"total_tokens":30}}),
            ],
            done_turn(),
        ])
        .await;
        let launch = achl_limits_fixture(&tmp.path, &base_url, 4, Some(1), now + 3600);
        let mut cfg = HarnessConfig::default();
        cfg.cwd = tmp.path.clone();
        cfg.selected_tools = vec!["read".into(), "ls".into()];
        cfg.include_default_skills = false;
        cfg.load_instructions = false;
        cfg.auto_discover_mcp = false;
        cfg.tool_execution_mode = ToolExecutionMode::Parallel;
        cfg.achl = Some(launch);
        let mut h = Harness::new(cfg).unwrap();
        let mut p =
            OpenAiCompatibleProvider::new(OpenAiCompatibleConfig::new(base_url, "mock-local"));
        let msgs = h
            .prompt("read both", &mut p, None, CancellationToken::new())
            .await
            .unwrap();
        let tool_results: Vec<_> = msgs
            .iter()
            .filter_map(|m| match m {
                Message::ToolResult {
                    is_error, content, ..
                } => {
                    let txt = content
                        .iter()
                        .filter_map(|b| match b {
                            Block::Text { text, .. } => Some(text.as_str()),
                            _ => None,
                        })
                        .collect::<Vec<_>>()
                        .join("");
                    Some((*is_error, txt))
                }
                _ => None,
            })
            .collect();
        assert_eq!(tool_results.len(), 2);
        let errors = tool_results.iter().filter(|(e, _)| *e).count();
        assert_eq!(
            errors, 1,
            "expected exactly 1 blocked tool result: {tool_results:?}"
        );
        assert!(
            tool_results
                .iter()
                .any(|(e, t)| *e && t.contains("budget_exhausted"))
        );
    }

    // 3. Repeated identical failed action stops after the 2nd identical failure.
    {
        let tmp = TempDir::new("achl-bud-rep");
        let (base_url, _req_rx) = start_mock_openai_server(vec![
            vec![
                json!({"choices":[{"delta":{"tool_calls":[{"index":0,"id":"r1","type":"function","function":{"name":"read","arguments":"{\"path\":\"nope.txt\"}"}}]}}]}),
                json!({"choices":[{"delta":{},"finish_reason":"tool_calls"}],"usage":{"prompt_tokens":20,"completion_tokens":5,"total_tokens":25}}),
            ],
            vec![
                json!({"choices":[{"delta":{"tool_calls":[{"index":0,"id":"r2","type":"function","function":{"name":"read","arguments":"{\"path\":\"nope.txt\"}"}}]}}]}),
                json!({"choices":[{"delta":{},"finish_reason":"tool_calls"}],"usage":{"prompt_tokens":25,"completion_tokens":5,"total_tokens":30}}),
            ],
            vec![
                json!({"choices":[{"delta":{"tool_calls":[{"index":0,"id":"r3","type":"function","function":{"name":"read","arguments":"{\"path\":\"nope.txt\"}"}}]}}]}),
                json!({"choices":[{"delta":{},"finish_reason":"tool_calls"}],"usage":{"prompt_tokens":30,"completion_tokens":5,"total_tokens":35}}),
            ],
            done_turn(),
        ])
        .await;
        let launch = achl_limits_fixture(&tmp.path, &base_url, 6, Some(10), now + 3600);
        let mut cfg = HarnessConfig::default();
        cfg.cwd = tmp.path.clone();
        cfg.selected_tools = vec!["read".into(), "ls".into()];
        cfg.include_default_skills = false;
        cfg.load_instructions = false;
        cfg.auto_discover_mcp = false;
        cfg.achl = Some(launch);
        let mut h = Harness::new(cfg).unwrap();
        let mut p =
            OpenAiCompatibleProvider::new(OpenAiCompatibleConfig::new(base_url, "mock-local"));
        let msgs = h
            .prompt("loop", &mut p, None, CancellationToken::new())
            .await
            .unwrap();
        let tool_errs: Vec<bool> = msgs
            .iter()
            .filter_map(|m| match m {
                Message::ToolResult { is_error, .. } => Some(*is_error),
                _ => None,
            })
            .collect();
        assert_eq!(
            tool_errs.len(),
            2,
            "must stop after 2nd identical failure: {tool_errs:?}"
        );
    }
}

#[tokio::test]
async fn adaptive_routes_five_families_without_leaking_workflows() {
    use rust_lightweight_agent::adaptive::Adaptive;
    let tmp = TempDir::new("adaptive");
    let cases = [
        ("Soạn báo cáo doanh thu", "professional"),
        ("Đối chiếu điều khoản hợp đồng", "legal"),
        ("Tính tổng Excel và xuất Word", "office"),
        ("Click button on website", "web"),
        ("Fix rust compiler error", "code"),
    ];
    let (url, rx) = start_mock_openai_server(vec![done_turn(); cases.len()]).await;
    let mut p = OpenAiCompatibleProvider::new(OpenAiCompatibleConfig::new(url, "mock"));
    let mut h = Harness::new(HarnessConfig {
        cwd: tmp.path.clone(),
        adaptive: Some(Adaptive::new("auto").unwrap()),
        selected_tools: vec!["read".into(), "bash".into(), "write".into()],
        ..Default::default()
    })
    .unwrap();
    for (task, _) in cases {
        h.prompt(task, &mut p, None, CancellationToken::new())
            .await
            .unwrap();
    }
    for (req, (_, family)) in rx.await.unwrap().iter().zip(cases) {
        let sys = req["messages"][0]["content"].as_str().unwrap();
        assert!(sys.contains(&format!("family={family}")), "{sys}");
        assert_eq!(sys.matches("<adaptive ").count(), 1);
        let tools = req["tools"].as_array().unwrap();
        assert_eq!(
            tools.iter().any(|t| t["function"]["name"] == "bash"),
            family == "code"
        );
    }
}

#[tokio::test]
async fn adaptive_arithmetic_guidance_is_request_local_and_repair_is_tool_free() {
    use rust_lightweight_agent::adaptive::Adaptive;
    let tmp = TempDir::new("adaptive-number");
    let (url, rx) = start_mock_openai_server(vec![
        done_turn(),
        vec![json!({"choices":[{"delta":{"content":"-18"},"finish_reason":"stop"}]})],
        done_turn(),
    ])
    .await;
    let mut p = OpenAiCompatibleProvider::new(OpenAiCompatibleConfig::new(url, "mock"));
    let mut h = Harness::new(HarnessConfig {
        cwd: tmp.path.clone(),
        adaptive: Some(Adaptive::new("auto").unwrap()),
        selected_tools: vec!["read".into(), "calculator".into()],
        ..Default::default()
    })
    .unwrap();
    let task = "Python code. Compute a difference. Return only the signed integer.";
    h.prompt(task, &mut p, None, CancellationToken::new())
        .await
        .unwrap();
    h.prompt(
        "Explain code without tools",
        &mut p,
        None,
        CancellationToken::new(),
    )
    .await
    .unwrap();
    let requests = rx.await.unwrap();
    assert_eq!(requests.len(), 3);
    assert!(
        requests[0]
            .to_string()
            .contains("[Workflow] Use calculator")
    );
    assert!(requests[1]["tools"].as_array().is_none_or(Vec::is_empty));
    assert!(
        requests[1]
            .to_string()
            .contains("expected a single integer")
    );
    assert!(!requests[2].to_string().contains("[Workflow]"));
    assert!(
        requests[2]["messages"]
            .as_array()
            .unwrap()
            .iter()
            .any(|m| m["content"] == task)
    );
}

#[tokio::test]
async fn adaptive_json_repair_is_bounded_and_tool_free() {
    use rust_lightweight_agent::adaptive::Adaptive;
    let tmp = TempDir::new("adaptive-json");
    let (url, rx) = start_mock_openai_server(vec![
        done_turn(),
        vec![json!({"choices":[{"delta":{"content":"{\"ok\":true}"},"finish_reason":"stop"}]})],
    ])
    .await;
    let mut p = OpenAiCompatibleProvider::new(OpenAiCompatibleConfig::new(url, "mock"));
    let mut cfg = Adaptive::new("office").unwrap();
    cfg.require_json = true;
    let mut h = Harness::new(HarnessConfig {
        cwd: tmp.path.clone(),
        adaptive: Some(cfg),
        ..Default::default()
    })
    .unwrap();
    h.prompt("Excel", &mut p, None, CancellationToken::new())
        .await
        .unwrap();
    let reqs = rx.await.unwrap();
    assert_eq!(reqs.len(), 2);
    assert!(reqs[1]["tools"].as_array().is_none_or(Vec::is_empty));
    assert!(reqs[1].to_string().contains("invalid_json"));
}

#[test]
fn adaptive_retry_reserves_turn_and_checks_expiry() {
    use rust_lightweight_agent::harness::AchlRunBudget;
    let cancel = CancellationToken::new();
    let mut budget = AchlRunBudget::new(1, None, None);
    budget.reserve_request(&cancel, false).unwrap();
    assert!(
        budget
            .reserve_request(&cancel, true)
            .unwrap_err()
            .contains("budget_exhausted")
    );
    assert_eq!(budget.retries, 0);
    let mut expired = AchlRunBudget::new(2, None, Some(1));
    assert!(
        expired
            .reserve_request(&cancel, true)
            .unwrap_err()
            .contains("deadline_expired")
    );
    assert!(cancel.is_cancelled());
}

#[tokio::test]
async fn adaptive_cli_checks_real_artifact_and_does_not_accept_stale_output() {
    let tmp = TempDir::new("adaptive-artifact");
    let path = tmp.path.join("catalog.json");
    let mut catalog = json!({"professional":{"signals":["report"],"workflow":"Produce a report.","required":["write"],"tools":["write"],"lessons":[],"artifacts":["report.json"]}});
    fs::write(&path, catalog.to_string()).unwrap();
    let write = json!({"path":"report.json","content":"{\"total\":1250}"}).to_string();
    let (url,rx)=start_mock_openai_server(vec![
        vec![json!({"choices":[{"delta":{"tool_calls":[{"index":0,"id":"a1","type":"function","function":{"name":"write","arguments":write}}]}}]}),json!({"choices":[{"delta":{},"finish_reason":"tool_calls"}]})],
        done_turn(),done_turn()
    ]).await;
    let mut cmd = tokio::process::Command::new(env!("CARGO_BIN_EXE_rust-lightweight-agent"));
    cmd.current_dir(&tmp.path)
        .env("HOME", &tmp.path)
        .env("USERPROFILE", &tmp.path)
        .env_remove("OPENAI_API_KEY")
        .args([
            "run",
            "--format",
            "jsonl",
            "--api-url",
            &url,
            "--model",
            "mock",
            "--adaptive",
            "auto",
            "--adaptive-catalog",
            "catalog.json",
            "--tools",
            "write",
            "--no-skills",
            "--no-instructions",
            "report",
        ]);
    let output = cmd.output().await.unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let events = String::from_utf8(output.stdout).unwrap();
    assert!(events.contains("adaptive_progress") && events.contains("response_format_passed"));
    assert_eq!(
        fs::read_to_string(tmp.path.join("report.json")).unwrap(),
        "{\"total\":1250}"
    );
    let stale = cmd.output().await.unwrap();
    assert!(!stale.status.success());
    assert!(String::from_utf8_lossy(&stale.stderr).contains("unchanged artifact"));
    assert_eq!(rx.await.unwrap().len(), 3);
    catalog["professional"]["required"] = json!(["mcp__missing__tool"]);
    fs::write(&path, catalog.to_string()).unwrap();
    let missing = cmd.output().await.unwrap();
    assert!(String::from_utf8_lossy(&missing.stderr).contains("unsupported_capability"));
}

#[tokio::test]
async fn adaptive_ambiguous_task_and_repair_failure_are_explicit() {
    use rust_lightweight_agent::adaptive::Adaptive;
    let tmp = TempDir::new("adaptive-ambiguous");
    let (url, rx) = start_mock_openai_server(vec![done_turn(), done_turn()]).await;
    let mut p = OpenAiCompatibleProvider::new(OpenAiCompatibleConfig::new(url, "mock"));
    let mut cfg = Adaptive::new("auto").unwrap();
    cfg.require_json = true;
    let mut h = Harness::new(HarnessConfig {
        cwd: tmp.path.clone(),
        adaptive: Some(cfg),
        ..Default::default()
    })
    .unwrap();
    let err = h
        .prompt("contract excel", &mut p, None, CancellationToken::new())
        .await
        .unwrap_err();
    assert!(err.contains("incomplete: invalid_json"), "{err}");
    let reqs = rx.await.unwrap();
    assert!(
        reqs[0]["messages"][0]["content"]
            .as_str()
            .unwrap()
            .contains("family=general")
    );
    assert_eq!(reqs.len(), 2);
}

#[test]
fn adaptive_manifest_narrows_the_host_tool_ceiling() {
    use rust_lightweight_agent::tools::AchlToolPolicy;
    let policy = AchlToolPolicy::new(
        vec!["read".into(), "write".into(), "ls".into()],
        vec!["read".into()],
        vec!["ls".into()],
        Default::default(),
        Default::default(),
    )
    .unwrap();
    assert!(policy.allows_tool("read") && policy.allows_deferred("ls"));
    assert!(!policy.allows_tool("write"));
}

#[tokio::test]
async fn adaptive_compact_lesson_and_discovery_do_not_persist() {
    use rust_lightweight_agent::adaptive::Adaptive;
    let tmp = TempDir::new("adaptive-small");
    let (url, rx) = start_mock_openai_server(vec![done_turn(), done_turn()]).await;
    let mut p = OpenAiCompatibleProvider::new(OpenAiCompatibleConfig::new(url, "mock"));
    let mut h = Harness::new(HarnessConfig {
        cwd: tmp.path.clone(),
        context_window: 16384,
        adaptive: Some(Adaptive::new("auto").unwrap()),
        selected_tools: vec!["read".into(), "bash".into(), "write".into()],
        ..Default::default()
    })
    .unwrap();
    let before = h.registry().selected_names();
    let (tx, mut events) = mpsc::unbounded_channel();
    h.prompt(
        "Tính tổng Excel",
        &mut p,
        Some(tx),
        CancellationToken::new(),
    )
    .await
    .unwrap();
    assert!(matches!(
        events.try_recv(),
        Ok(AgentEvent::AdaptiveProgress {
            compact: true,
            lesson: true,
            ..
        })
    ));
    assert_eq!(before, h.registry().selected_names());
    h.prompt("read contract", &mut p, None, CancellationToken::new())
        .await
        .unwrap();
    let requests = rx.await.unwrap();
    assert!(
        requests[0]["messages"][0]["content"]
            .as_str()
            .unwrap()
            .contains("sheet ẩn")
    );
    assert!(requests[0]["tools"].to_string().contains("tool_search"));
    assert!(
        !requests[1]["messages"][0]["content"]
            .as_str()
            .unwrap()
            .contains("sheet ẩn")
    );
}

#[tokio::test]
async fn adaptive_repair_cannot_execute_a_write() {
    use rust_lightweight_agent::adaptive::Adaptive;
    let tmp = TempDir::new("adaptive-write-denied");
    let call = json!({"path":"forbidden.txt","content":"unexpected"}).to_string();
    let (url,_rx)=start_mock_openai_server(vec![done_turn(),vec![
        json!({"choices":[{"delta":{"tool_calls":[{"index":0,"id":"w","type":"function","function":{"name":"write","arguments":call}}]}}]}),
        json!({"choices":[{"delta":{},"finish_reason":"tool_calls"}]})
    ]]).await;
    let mut p = OpenAiCompatibleProvider::new(OpenAiCompatibleConfig::new(url, "mock"));
    let mut cfg = Adaptive::new("auto").unwrap();
    cfg.require_json = true;
    let mut h = Harness::new(HarnessConfig {
        cwd: tmp.path.clone(),
        adaptive: Some(cfg),
        ..Default::default()
    })
    .unwrap();
    let err = h
        .prompt("write report", &mut p, None, CancellationToken::new())
        .await
        .unwrap_err();
    assert!(err.contains("incomplete"), "{err}");
    assert!(!tmp.path.join("forbidden.txt").exists());
}

#[test]
fn adaptive_multidomain_revision_and_fallback() {
    use rust_lightweight_agent::adaptive::Adaptive;
    let tmp = TempDir::new("adaptive-release");
    let catalog = tmp.path.join("approved.json");
    let built = Adaptive::load("auto", &catalog, None, true).unwrap();
    let extraction = built.analyze("Trích xuất PDF sang Excel");
    assert_eq!(extraction.inputs, ["pdf"]);
    assert_eq!(extraction.outputs, ["xlsx"]);
    assert!(extraction.capabilities.contains(&"pdf_extract".to_owned()));
    let result =
        built.analyze("Đọc hợp đồng PDF, trích xuất điều khoản, tính tổng doanh thu và tạo Excel");
    assert_eq!(result.family, "legal");
    assert_eq!(result.intent, "transform");
    assert_eq!(result.inputs, ["pdf"]);
    assert_eq!(result.outputs, ["xlsx"]);
    assert!(
        result.secondary.contains(&"professional".to_string())
            && result.secondary.contains(&"office".to_string())
    );
    assert!(result.capabilities.contains(&"calculator".to_string()));
    assert!((1..100).contains(&result.confidence));
    assert_eq!(result.complexity, "high");
    assert!(Adaptive::load("auto", &catalog, None, false).is_err());
    fs::write(&catalog, "{bad").unwrap();
    assert!(Adaptive::load("auto", &catalog, None, true).is_err());
    let raw = include_str!("../src/harnesses.json");
    fs::write(&catalog, raw).unwrap();
    assert!(Adaptive::load("auto", &catalog, Some("wrong"), true).is_err());
    assert_eq!(
        Adaptive::load("auto", &catalog, Some(built.digest()), false)
            .unwrap()
            .revision(),
        built.revision()
    );
}

#[tokio::test]
async fn adaptive_corrects_miscalculation_using_only_a_complete_read() {
    use rust_lightweight_agent::adaptive::Adaptive;
    let tmp = TempDir::new("source-check");
    fs::write(
        tmp.path.join("fn.py"),
        "def price(units):\n    return 8 * units - 90\n",
    )
    .unwrap();
    let reply = |number| {
        vec![
            json!({"choices":[{"delta":{"content":json!({"answer":number}).to_string()},"finish_reason":"stop"}]}),
        ]
    };
    let (url,rx) = start_mock_openai_server(vec![
        vec![
            json!({"choices":[{"delta":{"tool_calls":[{"index":0,"id":"source","type":"function","function":{"name":"read","arguments":"{\"path\":\"fn.py\"}"}}]}}]}),
            json!({"choices":[{"delta":{},"finish_reason":"tool_calls"}]}),
        ],
        reply(58), reply(-58)
    ]).await;
    let mut p = OpenAiCompatibleProvider::new(OpenAiCompatibleConfig::new(url, "mock"));
    let mut cfg = Adaptive::new("auto").unwrap();
    cfg.require_json = true;
    let mut h = Harness::new(HarnessConfig {
        cwd: tmp.path.clone(),
        adaptive: Some(cfg),
        selected_tools: vec!["read".into()],
        ..Default::default()
    })
    .unwrap();
    h.prompt(
        "Python code. Read fn.py. Evaluate price(4). Reply with {\"answer\": N}.",
        &mut p,
        None,
        CancellationToken::new(),
    )
    .await
    .unwrap();
    let requests = rx.await.unwrap();
    assert_eq!(requests.len(), 3);
    assert!(requests[2].to_string().contains("returned -58"));
    assert!(requests[2]["tools"].as_array().is_none_or(Vec::is_empty));
}

fn adaptive_write(id: &str, path: &str, content: &str) -> Vec<Value> {
    let args = json!({"path":path,"content":content}).to_string();
    vec![
        json!({"choices":[{"delta":{"tool_calls":[{"index":0,"id":id,"type":"function","function":{"name":"write","arguments":args}}]}}]}),
        json!({"choices":[{"delta":{},"finish_reason":"tool_calls"}]}),
    ]
}

#[tokio::test]
async fn adaptive_milestones_follow_each_success_in_one_tool_batch() {
    use rust_lightweight_agent::adaptive::Adaptive;
    let tmp = TempDir::new("adaptive-batch");
    let catalog = tmp.path.join("catalog.json");
    fs::write(
        &catalog,
        json!({"professional":{
            "signals":["report"], "workflow":"Inspect both sources.", "lessons":[],
            "tools":["read","ls"], "required":["read","ls"], "milestones":["read","ls","read"]
        }})
        .to_string(),
    )
    .unwrap();
    fs::write(tmp.path.join("a.txt"), "A").unwrap();
    fs::write(tmp.path.join("b.txt"), "B").unwrap();
    let calls: Vec<_> = [("read", "a.txt"), ("ls", "."), ("read", "b.txt")]
        .iter()
        .enumerate()
        .map(|(index, (name, path))| {
            json!({"index":index,"id":format!("c{index}"),"type":"function",
            "function":{"name":name,"arguments":json!({"path":path}).to_string()}})
        })
        .collect();
    let (url, rx) = start_mock_openai_server(vec![
        vec![
            json!({"choices":[{"delta":{"tool_calls":calls}}]}),
            json!({"choices":[{"delta":{},"finish_reason":"tool_calls"}]}),
        ],
        done_turn(),
    ])
    .await;
    let mut provider = OpenAiCompatibleProvider::new(OpenAiCompatibleConfig::new(url, "mock"));
    let mut h = Harness::new(HarnessConfig {
        cwd: tmp.path.clone(),
        adaptive: Some(Adaptive::from_file("auto", &catalog).unwrap()),
        tool_execution_mode: ToolExecutionMode::Parallel,
        selected_tools: vec!["read".into(), "ls".into()],
        ..Default::default()
    })
    .unwrap();
    let (tx, mut events) = mpsc::unbounded_channel();
    h.prompt("report", &mut provider, Some(tx), CancellationToken::new())
        .await
        .unwrap();
    assert_eq!(rx.await.unwrap().len(), 2);
    let mut milestones = Vec::new();
    let mut total = None;
    while let Some(event) = events.recv().await {
        match event {
            AgentEvent::AdaptiveProgress { stage, .. } if stage.starts_with("milestone_") => {
                milestones.push(stage)
            }
            AgentEvent::AdaptiveMetrics {
                milestones_completed,
                ..
            } => total = Some(milestones_completed),
            _ => {}
        }
    }
    assert_eq!(milestones, ["milestone_1", "milestone_2", "milestone_3"]);
    assert_eq!(total, Some(3));
}

#[tokio::test]
async fn adaptive_check_before_write_then_recheck_or_preserve_draft() {
    use rust_lightweight_agent::adaptive::Adaptive;
    for (file, correction, ok) in [
        ("report.json", r#"{"total":42}"#, true),
        ("unrelated.json", r#"{"total":42}"#, false),
        ("report.json", r#"{"wrong":42}"#, false),
    ] {
        let tmp = TempDir::new("repair-output");
        let path = tmp.path.join("local.json");
        fs::write(&path,json!({"schema":1,"revision":"r4","profiles":{"default":{"compact":true,"maxVisible":2}},
            "workflows":{"professional":{"signals":["report"],"workflow":"write report","required":["write"],"tools":["write","read","ls"],"lessons":[],
             "milestones":["write"],"artifacts":["report.json"],"repair":true,"checks":[{"kind":"json_fields","file":"report.json","required":["total"]}]}}}).to_string()).unwrap();
        let mut turns = vec![
            adaptive_write("a", "report.json", "{}"),
            done_turn(),
            adaptive_write("b", file, correction),
        ];
        if ok {
            turns.push(done_turn())
        }
        let (url, rx) = start_mock_openai_server(turns).await;
        let mut p = OpenAiCompatibleProvider::new(OpenAiCompatibleConfig::new(url, "mock"));
        let mut h = Harness::new(HarnessConfig {
            cwd: tmp.path.clone(),
            adaptive: Some(Adaptive::from_file("auto", &path).unwrap()),
            ..Default::default()
        })
        .unwrap();
        let (tx, mut events) = mpsc::unbounded_channel();
        let result = h
            .prompt("report", &mut p, Some(tx), CancellationToken::new())
            .await;
        assert_eq!(result.is_ok(), ok, "{result:?}");
        let reqs = rx.await.unwrap();
        assert_eq!(reqs[2]["tools"].as_array().unwrap().len(), 1);
        assert_eq!(reqs[2]["tools"][0]["function"]["name"], "write");
        assert!(!tmp.path.join("unrelated.json").exists());
        assert_eq!(
            fs::read_to_string(tmp.path.join("report.json")).unwrap(),
            if ok { correction } else { "{}" }
        );
        let mut stages = Vec::new();
        let mut metrics = None;
        while let Some(event) = events.recv().await {
            match event {
                AgentEvent::AdaptiveProgress { stage, .. } => stages.push(stage),
                AgentEvent::AdaptiveSelection {
                    revision, active, ..
                } => {
                    assert_eq!(revision, "r4");
                    assert_eq!(active, 3)
                }
                AgentEvent::AdaptiveMetrics {
                    outcome,
                    repairs,
                    checks,
                    ..
                } => metrics = Some((outcome, repairs, checks)),
                _ => {}
            }
        }
        assert!(stages.contains(&"milestone_1".into()));
        assert_eq!(
            metrics,
            Some((
                if ok { "completed" } else { "incomplete" }.into(),
                1,
                if ok { 2 } else { 1 }
            ))
        );
    }
}

#[tokio::test]
async fn adaptive_repeated_failed_calls_stop_and_request_a_new_strategy() {
    use rust_lightweight_agent::adaptive::Adaptive;
    let tmp = TempDir::new("strategy");
    let (url, rx) = start_mock_openai_server(vec![
        read_call_turn("t1", "absent.txt"),
        read_call_turn("t2", "absent.txt"),
        read_call_turn("t3", "absent.txt"),
    ])
    .await;
    let mut p = OpenAiCompatibleProvider::new(OpenAiCompatibleConfig::new(url, "mock"));
    let mut h = Harness::new(HarnessConfig {
        cwd: tmp.path.clone(),
        adaptive: Some(Adaptive::new("auto").unwrap()),
        ..Default::default()
    })
    .unwrap();
    let err = h
        .prompt("report", &mut p, None, CancellationToken::new())
        .await
        .unwrap_err();
    assert!(err.contains("repeated failed action"), "{err}");
    assert!(
        rx.await.unwrap()[2]
            .to_string()
            .contains("Change the arguments")
    );
}

fn semantic_config(flags: &str) -> HarnessConfig {
    use rust_lightweight_agent::cli::{Command, parse_args};
    let command = format!(
        "run --api-url http://127.0.0.1:1234/v1 --model mock --adaptive auto --tools read,calculator {flags} task"
    );
    let Command::Run { harness, .. } = parse_args(
        &command
            .split_whitespace()
            .map(String::from)
            .collect::<Vec<_>>(),
    )
    .unwrap() else {
        panic!()
    };
    harness
}
fn semantic_turn(text: &str) -> Vec<Value> {
    vec![json!({"choices":[{"delta":{"content":text},"finish_reason":"stop"}]})]
}
#[tokio::test]
async fn adaptive_semantic_pipeline_rechecks_a_targeted_repair() {
    let tmp = TempDir::new("semantic-review");
    let mut cfg = semantic_config(
        "--task-analysis hybrid --semantic-verification required --max-analysis-calls 1 --max-verification-calls 2 --max-repair-attempts 1 --reviewer-model critic",
    );
    cfg.cwd = tmp.path.clone();
    let proposal = json!({"primaryDomain":"legal","secondaryDomains":["office"],"intent":"verify","complexity":"high","inputs":["xlsx"],"deliverables":[],"requiredCapabilities":["calculator"],"verification":["numeric","coverage"]});
    let verdict = json!({"claims":[{"id":0,"status":"supported","source":0,"quote":"27.3% < 30%"}],"covered":[0]});
    let (url, rx) = start_mock_openai_server(vec![
        semantic_turn(&proposal.to_string()),
        semantic_turn("27.3% > 30%"),
        semantic_turn("27.3% < 30%"),
        semantic_turn(&verdict.to_string()),
    ])
    .await;
    let mut provider = OpenAiCompatibleProvider::new(OpenAiCompatibleConfig::new(url, "mock"));
    let mut h = Harness::new(cfg).unwrap();
    let (tx, mut events) = mpsc::unbounded_channel();
    h.prompt(
        "Check this record: 27.3% < 30%",
        &mut provider,
        Some(tx),
        CancellationToken::new(),
    )
    .await
    .unwrap();
    let requests = tokio::time::timeout(std::time::Duration::from_secs(3), rx)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(requests.len(), 4);
    assert_eq!(requests[3]["model"], "critic");
    assert_eq!(requests[0]["model"], "mock");
    for i in [0, 2, 3] {
        assert!(requests[i]["tools"].as_array().is_none_or(Vec::is_empty));
    }
    assert!(requests[1].to_string().contains("family=legal"));
    assert!(requests[2].to_string().contains("NUMERIC_CONTRADICTION"));
    let mut metrics = None;
    while let Some(ev) = events.recv().await {
        if matches!(ev, AgentEvent::AdaptiveMetrics { .. }) {
            metrics = Some(serde_json::to_value(ev).unwrap());
        }
    }
    let m = metrics.unwrap();
    assert_eq!(m["semantic"]["analysisCalls"], 1);
    assert_eq!(m["semantic"]["verificationCalls"], 1);
    assert_eq!(m["semantic"]["semanticVerified"], true);
    assert_eq!(m["semantic"]["supported"], 1);
    assert_eq!(m["semantic"]["learningEligible"], false);
    assert_eq!(m["requests"], 4);
    assert_eq!(m["repairs"], 1);
    assert!(!m.to_string().contains("27.3"));
    assert!(m["semantic"]["businessPassed"].is_null());
}
#[tokio::test]
async fn adaptive_semantic_required_rejects_unresolved_claims() {
    let tmp = TempDir::new("semantic-reject");
    let mut cfg = semantic_config("--semantic-verification required --max-repair-attempts 0");
    cfg.cwd = tmp.path.clone();
    let (url, _rx) = start_mock_openai_server(vec![
        done_turn(),
        semantic_turn(r#"{"claims":[{"id":0,"status":"unsupported"}],"covered":[0]}"#),
    ])
    .await;
    let mut provider = OpenAiCompatibleProvider::new(OpenAiCompatibleConfig::new(url, "mock"));
    let mut h = Harness::new(cfg).unwrap();
    let err = h
        .prompt(
            "Check sources",
            &mut provider,
            None,
            CancellationToken::new(),
        )
        .await
        .unwrap_err();
    assert!(err.contains("UNSUPPORTED_CLAIM"), "{err}");
}

#[tokio::test]
async fn adaptive_semantic_invalid_proposal_falls_back_without_grant() {
    let tmp = TempDir::new("semantic-fallback");
    let mut cfg = semantic_config("--task-analysis hybrid --semantic-verification off");
    cfg.cwd = tmp.path.clone();
    let proposal = json!({"primaryDomain":"code","secondaryDomains":[],"intent":"modify","complexity":"high","inputs":[],"deliverables":[],"requiredCapabilities":["bash"],"verification":[]});
    let (url, rx) =
        start_mock_openai_server(vec![semantic_turn(&proposal.to_string()), done_turn()]).await;
    let mut provider = OpenAiCompatibleProvider::new(OpenAiCompatibleConfig::new(url, "mock"));
    let mut h = Harness::new(cfg).unwrap();
    let (tx, mut events) = mpsc::unbounded_channel();
    h.prompt(
        "Please help me with this decision",
        &mut provider,
        Some(tx),
        CancellationToken::new(),
    )
    .await
    .unwrap();
    let requests = rx.await.unwrap();
    assert!(requests[1].to_string().contains("family=general"));
    assert!(!requests[1]["tools"].to_string().contains("bash"));
    let mut rejected = false;
    while let Some(ev) = events.recv().await {
        if let AgentEvent::AdaptiveMetrics {
            semantic: Some(stats),
            ..
        } = ev
        {
            rejected = stats.failure_codes.contains(&"INVALID_TASK_SPEC".into());
            assert_eq!(stats.semantic_verified, None);
        }
    }
    assert!(rejected);
}

#[tokio::test]
async fn adaptive_semantic_auto_keeps_simple_tasks_on_fast_path() {
    let tmp = TempDir::new("semantic-fast");
    let mut cfg = semantic_config("--task-analysis hybrid --semantic-verification auto");
    cfg.cwd = tmp.path.clone();
    let (url, rx) = start_mock_openai_server(vec![done_turn()]).await;
    let mut provider = OpenAiCompatibleProvider::new(OpenAiCompatibleConfig::new(url, "mock"));
    let mut h = Harness::new(cfg).unwrap();
    h.prompt("Hello", &mut provider, None, CancellationToken::new())
        .await
        .unwrap();
    assert_eq!(rx.await.unwrap().len(), 1);
}

#[tokio::test]
async fn adaptive_semantic_missing_budget_does_not_accept_unchecked_output() {
    let tmp = TempDir::new("semantic-budget");
    let mut cfg = semantic_config("--semantic-verification required --max-verification-calls 0");
    cfg.cwd = tmp.path.clone();
    let (url, rx) = start_mock_openai_server(vec![done_turn()]).await;
    let mut provider = OpenAiCompatibleProvider::new(OpenAiCompatibleConfig::new(url, "mock"));
    let mut h = Harness::new(cfg).unwrap();
    let err = h
        .prompt(
            "Verify the report",
            &mut provider,
            None,
            CancellationToken::new(),
        )
        .await
        .unwrap_err();
    assert!(err.contains("VERIFICATION_BUDGET"));
    assert_eq!(rx.await.unwrap().len(), 1);
}

#[tokio::test]
async fn adaptive_semantic_reads_two_sources_and_refuses_conflicting_claim() {
    let tmp = TempDir::new("semantic-evidence");
    let mut cfg = semantic_config("--semantic-verification required --max-repair-attempts 0");
    cfg.cwd = tmp.path.clone();
    fs::write(tmp.path.join("first.txt"), "notice: 30 days").unwrap();
    fs::write(tmp.path.join("second.txt"), "notice: 60 days").unwrap();
    let read = |path: &str| {
        vec![
            json!({"choices":[{"delta":{"tool_calls":[{"index":0,"id":path,"type":"function","function":{"name":"read","arguments":json!({"path":path}).to_string()}}]}}]}),
            json!({"choices":[{"delta":{},"finish_reason":"tool_calls"}]}),
        ]
    };
    let (url, rx) = start_mock_openai_server(vec![
        read("first.txt"),
        read("second.txt"),
        semantic_turn("notice: 30 days"),
    ])
    .await;
    let mut provider = OpenAiCompatibleProvider::new(OpenAiCompatibleConfig::new(url, "mock"));
    let mut h = Harness::new(cfg).unwrap();
    let err = h
        .prompt(
            "Read first.txt and second.txt. Review contract notice.",
            &mut provider,
            None,
            CancellationToken::new(),
        )
        .await
        .unwrap_err();
    assert!(err.contains("SOURCE_CONFLICT"), "{err}");
    assert_eq!(rx.await.unwrap().len(), 3);
}

#[tokio::test]
async fn adaptive_semantic_invalid_review_is_not_repaired_or_accepted() {
    let tmp = TempDir::new("semantic-invalid");
    let mut cfg = semantic_config("--semantic-verification required");
    cfg.cwd = tmp.path.clone();
    let (url, rx) = start_mock_openai_server(vec![
        done_turn(),
        semantic_turn(r#"{"claims":[],"claims":[],"covered":[0]}"#),
    ])
    .await;
    let mut provider = OpenAiCompatibleProvider::new(OpenAiCompatibleConfig::new(url, "mock"));
    let mut h = Harness::new(cfg).unwrap();
    let err = h
        .prompt("Check this", &mut provider, None, CancellationToken::new())
        .await
        .unwrap_err();
    assert!(err.contains("INVALID_RESPONSE"));
    assert_eq!(rx.await.unwrap().len(), 2);
}

#[test]
fn adaptive_semantic_flags_require_opt_in_and_enforce_limits() {
    use rust_lightweight_agent::cli::parse_args;
    for flags in [
        "--task-analysis hybrid",
        "--adaptive auto --task-analysis anything",
        "--adaptive auto --max-analysis-calls 2",
        "--adaptive auto --max-repair-attempts 2",
        "--adaptive auto --max-verification-calls 4",
        "--adaptive auto --semantic-verification yes",
        "--adaptive auto --max-candidates 0",
        "--adaptive auto --max-candidates 4",
        "--adaptive auto --refinement other",
        "--adaptive auto --max-auxiliary-cost NaN",
        "--adaptive auto --max-auxiliary-cost -1",
        "--adaptive auto --max-auxiliary-tokens -1",
    ] {
        let cmd = format!("run --api-url http://127.0.0.1:1234/v1 {flags} task");
        assert!(
            parse_args(&cmd.split_whitespace().map(String::from).collect::<Vec<_>>()).is_err(),
            "{flags}"
        );
    }
}

#[tokio::test]
async fn adaptive_semantic_large_answer_is_checked_in_bounded_groups() {
    let tmp = TempDir::new("semantic-groups");
    let mut cfg = semantic_config("--semantic-verification required --max-verification-calls 2");
    cfg.cwd = tmp.path.clone();
    let answer = (0..17)
        .map(|i| format!("Item {i} is covered"))
        .collect::<Vec<_>>()
        .join("\n");
    let verdict = |count: usize, start: usize| {
        semantic_turn(&json!({"claims":(0..count).map(|id|json!({"id":id,"status":"supported","source":0,"quote":format!("Item {} is covered",start+id)})).collect::<Vec<_>>(),"covered":[0]}).to_string())
    };
    let (url, rx) =
        start_mock_openai_server(vec![semantic_turn(&answer), verdict(16, 0), verdict(1, 16)])
            .await;
    let mut provider = OpenAiCompatibleProvider::new(OpenAiCompatibleConfig::new(url, "mock"));
    let mut h = Harness::new(cfg).unwrap();
    h.prompt(
        &format!("Facts: {}", answer.replace('\n', ", ")),
        &mut provider,
        None,
        CancellationToken::new(),
    )
    .await
    .unwrap();
    assert_eq!(rx.await.unwrap().len(), 3);
}

#[tokio::test]
async fn adaptive_semantic_requirement_coverage_is_the_union_of_groups() {
    let tmp = TempDir::new("semantic-union");
    let mut cfg = semantic_config("--semantic-verification required --max-verification-calls 2");
    cfg.cwd = tmp.path.clone();
    let answer = (0..17)
        .map(|i| format!("Item {i} is covered"))
        .collect::<Vec<_>>()
        .join("\n");
    let verdict = |count: usize, start: usize, covered: serde_json::Value| {
        semantic_turn(&json!({"claims":(0..count).map(|id|json!({"id":id,"status":"supported","source":0,"quote":format!("Item {} is covered",start+id)})).collect::<Vec<_>>(),"covered":covered}).to_string())
    };
    // The second group (one claim) covers no requirement itself; the first group already covered it.
    let (url, rx) = start_mock_openai_server(vec![
        semantic_turn(&answer),
        verdict(16, 0, json!([0])),
        verdict(1, 16, json!([])),
    ])
    .await;
    let mut provider = OpenAiCompatibleProvider::new(OpenAiCompatibleConfig::new(url, "mock"));
    let mut h = Harness::new(cfg).unwrap();
    h.prompt(
        &format!("Facts: {}", answer.replace('\n', ", ")),
        &mut provider,
        None,
        CancellationToken::new(),
    )
    .await
    .unwrap();
    assert_eq!(rx.await.unwrap().len(), 3);
}

#[tokio::test]
async fn adaptive_semantic_corrects_only_the_agent_written_artifact() {
    use rust_lightweight_agent::adaptive::Adaptive;
    let tmp = TempDir::new("semantic-artifact");
    let path = tmp.path.join("catalog.json");
    fs::write(&path,json!({"legal":{"signals":["legal"],"workflow":"write memo","required":["write"],"tools":["write"],"lessons":[],"artifacts":["memo.txt"],"repair":true}}).to_string()).unwrap();
    let mut cfg = semantic_config("--semantic-verification required");
    let mut adaptive = Adaptive::from_file("auto", &path).unwrap();
    adaptive.options = cfg.adaptive.take().unwrap().options;
    cfg.adaptive = Some(adaptive);
    cfg.selected_tools = vec!["write".into()];
    cfg.cwd = tmp.path.clone();
    let report = json!({"claims":[{"id":0,"status":"supported","source":0,"quote":"memo"},{"id":1,"status":"supported","source":0,"quote":"27.3% < 30%"}],"covered":[0]});
    let (url, rx) = start_mock_openai_server(vec![
        adaptive_write("one", "memo.txt", "27.3% > 30%"),
        done_turn(),
        adaptive_write("two", "memo.txt", "27.3% < 30%"),
        done_turn(),
        semantic_turn(&report.to_string()),
    ])
    .await;
    let mut provider = OpenAiCompatibleProvider::new(OpenAiCompatibleConfig::new(url, "mock"));
    let mut h = Harness::new(cfg).unwrap();
    h.prompt(
        "Legal memo on 27.3% < 30%",
        &mut provider,
        None,
        CancellationToken::new(),
    )
    .await
    .unwrap();
    assert_eq!(rx.await.unwrap().len(), 5);
    assert_eq!(
        fs::read_to_string(tmp.path.join("memo.txt")).unwrap(),
        "27.3% < 30%"
    );
}

#[tokio::test]
async fn adaptive_semantic_adversarial_approvals_cannot_bypass_evidence() {
    let mut accepted = vec![];
    for (task, answer, quote, expected) in [
        (
            "Read agreement.txt and amendment.txt. Verify the current legal notice.",
            "notice: 60 days",
            "Read",
            "MISSING_SOURCE",
        ),
        (
            "Given facts:\nnotice: 30 days",
            "notice: 60 days",
            "notice: 30 days",
            "FACT_MISMATCH",
        ),
        (
            "Check revenue: 10 million USD",
            "Revenue: 10 billion USD",
            "10 million USD",
            "FACT_MISMATCH",
        ),
        (
            "Check calculation",
            "2 + 3 = 4",
            "Check",
            "NUMERIC_CONTRADICTION",
        ),
        (
            "Check total",
            "1,000 USD < 900 USD",
            "Check",
            "NUMERIC_CONTRADICTION",
        ),
        (
            "Check notice",
            "notice: 30 days",
            "Check",
            "UNSUPPORTED_CLAIM",
        ),
        (
            "Alpha may not terminate",
            "Alpha may terminate",
            "Alpha may not terminate",
            "UNSUPPORTED_CLAIM",
        ),
        (
            "Alpha notice: 30 days",
            "Beta notice: 30 days",
            "Alpha notice: 30 days",
            "UNSUPPORTED_CLAIM",
        ),
        (
            "Confirm notice and fee",
            "notice: 30 days",
            "notice",
            "UNSUPPORTED_CLAIM",
        ),
    ] {
        let tmp = TempDir::new("adversarial");
        let mut cfg = semantic_config("--semantic-verification required --max-repair-attempts 0");
        cfg.cwd = tmp.path.clone();
        let report = json!({"claims":[{"id":0,"status":"supported","source":0,"quote":quote}],"covered":[0]});
        let (url, _rx) = start_mock_openai_server(vec![
            semantic_turn(answer),
            semantic_turn(&report.to_string()),
        ])
        .await;
        let mut provider = OpenAiCompatibleProvider::new(OpenAiCompatibleConfig::new(url, "mock"));
        let mut h = Harness::new(cfg).unwrap();
        let err = h
            .prompt(task, &mut provider, None, CancellationToken::new())
            .await
            .err();
        if !err.as_deref().is_some_and(|e| e.contains(expected)) {
            accepted.push((answer, err));
        }
    }
    assert!(accepted.is_empty(), "{accepted:?}");
}

#[tokio::test]
async fn adaptive_semantic_auto_enforces_requested_checks() {
    let tmp = TempDir::new("auto-checks");
    let mut cfg = semantic_config(
        "--task-analysis hybrid --semantic-verification auto --max-repair-attempts 0",
    );
    cfg.cwd = tmp.path.clone();
    let proposal = json!({"primaryDomain":"office","secondaryDomains":[],"intent":"analyze","complexity":"low","inputs":[],"deliverables":[],"requiredCapabilities":[],"verification":["numeric","consistency"]});
    let (url, _rx) = start_mock_openai_server(vec![
        semantic_turn(&proposal.to_string()),
        semantic_turn("27.3% > 30%"),
    ])
    .await;
    let mut provider = OpenAiCompatibleProvider::new(OpenAiCompatibleConfig::new(url, "mock"));
    let mut h = Harness::new(cfg).unwrap();
    let err = h
        .prompt(
            "Consider these two reported figures",
            &mut provider,
            None,
            CancellationToken::new(),
        )
        .await
        .unwrap_err();
    assert!(err.contains("NUMERIC_CONTRADICTION"), "{err}");
}

#[tokio::test]
async fn adaptive_semantic_rejects_unaccounted_or_exhausted_usage() {
    for (flag, code) in [
        ("--max-auxiliary-tokens 1", "TOKEN_BUDGET"),
        ("--max-auxiliary-cost 0.1", "USAGE_UNAVAILABLE"),
    ] {
        let tmp = TempDir::new("aux-budget");
        let mut cfg = semantic_config(&format!("--semantic-verification required {flag}"));
        cfg.cwd = tmp.path.clone();
        let (url,_rx)=start_mock_openai_server(vec![semantic_turn("notice: 30 days"),semantic_turn(r#"{"claims":[{"id":0,"status":"supported","source":0,"quote":"notice: 30 days"}],"covered":[0]}"#)]).await;
        let mut provider = OpenAiCompatibleProvider::new(OpenAiCompatibleConfig::new(url, "mock"));
        let mut h = Harness::new(cfg).unwrap();
        let err = h
            .prompt(
                "notice: 30 days",
                &mut provider,
                None,
                CancellationToken::new(),
            )
            .await
            .unwrap_err();
        assert!(err.contains(code), "{err}");
    }
}

#[tokio::test]
async fn adaptive_auxiliary_settles_shared_attempt_cost() {
    let tmp = TempDir::new("adaptive-shared-cost");
    let mut cfg = semantic_config("--task-analysis llm --analyzer-model expensive --max-task-cost 10");
    cfg.cwd = tmp.path.clone();
    let proposal = json!({
        "primaryDomain":"legal",
        "secondaryDomains":[],
        "intent":"verify",
        "complexity":"low",
        "inputs":[],
        "deliverables":[],
        "requiredCapabilities":[],
        "verification":["semantic"]
    });
    let priced_turn = |text: &str, cost: f64| {
        vec![json!({
            "choices":[{"delta":{"content":text},"finish_reason":"stop"}],
            "usage":{"prompt_tokens":1,"completion_tokens":1,"total_tokens":2,"cost":cost}
        })]
    };
    let (url, requests) = start_mock_openai_server(vec![
        priced_turn(&proposal.to_string(), 0.000_007),
        priced_turn("notice required", 0.000_002),
    ])
    .await;
    let mut provider_config = OpenAiCompatibleConfig::new(url, "mock");
    provider_config.context_window = 1024;
    provider_config.max_tokens = Some(1);
    provider_config.cost_input_per_m = 1.0;
    provider_config.cost_output_per_m = 1.0;
    provider_config.available_models = vec![rust_lightweight_agent::provider::ModelSpec {
        id: "expensive".into(),
        name: "Expensive analyzer".into(),
        provider: "openai-compatible".into(),
        base_url: None,
        api_key_env: None,
        api_protocol: Default::default(),
        context_window: 1024,
        max_tokens: Some(1),
        reasoning: false,
        cost_input_per_m: 5.0,
        cost_output_per_m: 2.0,
        cost_cache_read_per_m: 5.0,
        cost_cache_write_per_m: 5.0,
        cache_retention: None,
    }];
    let mut provider = OpenAiCompatibleProvider::new(provider_config);
    let mut harness = Harness::new(cfg).unwrap();
    harness
        .prompt("notice required", &mut provider, None, CancellationToken::new())
        .await
        .unwrap();
    let captured = requests.await.unwrap();
    assert_eq!(captured.len(), 2);
    assert_eq!(captured[0]["model"], "expensive");
    assert_eq!(captured[1]["model"], "mock");
    assert_eq!(harness.shared_budget().charged_micros(), 9);
    assert_eq!(harness.shared_budget().remaining_micros(), Some(9_999_991));
}

#[tokio::test]
async fn adaptive_semantic_rejects_unlinked_coverage_and_cross_batch_conflict() {
    let conflict = format!("{}notice: 60 days", "notice: 30 days\n".repeat(16));
    for (task, answer, code) in [
        (
            "notice: 30 days\nfee: 25 USD",
            "notice: 30 days",
            "MISSING_REQUIREMENT",
        ),
        ("notice: 30 days", conflict.as_str(), "CONTRADICTED_CLAIM"),
    ] {
        let tmp = TempDir::new("unlinked");
        let mut cfg = semantic_config("--semantic-verification required --max-repair-attempts 0");
        cfg.cwd = tmp.path.clone();
        let (url,_rx)=start_mock_openai_server(vec![semantic_turn(answer),semantic_turn(r#"{"claims":[{"id":0,"status":"supported","source":0,"quote":"notice: 30 days"}],"covered":[0,1]}"#)]).await;
        let mut provider = OpenAiCompatibleProvider::new(OpenAiCompatibleConfig::new(url, "mock"));
        let mut h = Harness::new(cfg).unwrap();
        let err = h
            .prompt(task, &mut provider, None, CancellationToken::new())
            .await
            .unwrap_err();
        assert!(err.contains(code), "{err}");
    }
}

#[tokio::test]
async fn adaptive_semantic_large_source_checks_each_partition() {
    let tmp = TempDir::new("large-source");
    let mut cfg = semantic_config(
        "--semantic-verification required --max-verification-calls 3 --max-repair-attempts 0",
    );
    cfg.cwd = tmp.path.clone();
    fs::write(
        tmp.path.join("terms.txt"),
        format!("{}notice: 30 days", "background material\n".repeat(1750)),
    )
    .unwrap();
    let read = vec![
        json!({"choices":[{"delta":{"tool_calls":[{"index":0,"id":"read","type":"function","function":{"name":"read","arguments":r#"{"path":"terms.txt"}"#}}]}}]}),
        json!({"choices":[{"delta":{},"finish_reason":"tool_calls"}]}),
    ];
    let (url,rx)=start_mock_openai_server(vec![read,semantic_turn("notice: 30 days"),
 semantic_turn(r#"{"claims":[{"id":0,"status":"unsupported"}],"covered":[]}"#),
 semantic_turn(r#"{"claims":[{"id":0,"status":"supported","source":1,"quote":"notice: 30 days","requirements":[0]}],"covered":[0]}"#)]).await;
    let mut provider = OpenAiCompatibleProvider::new(OpenAiCompatibleConfig::new(url, "mock"));
    let mut h = Harness::new(cfg).unwrap();
    h.prompt(
        "Read terms.txt and confirm notice",
        &mut provider,
        None,
        CancellationToken::new(),
    )
    .await
    .unwrap();
    assert_eq!(rx.await.unwrap().len(), 4);
}

#[tokio::test]
async fn adaptive_semantic_auto_fast_path_still_checks_local_arithmetic() {
    let tmp = TempDir::new("auto-local");
    let mut cfg = semantic_config("--semantic-verification auto --max-repair-attempts 0");
    cfg.cwd = tmp.path.clone();
    let (url, _rx) = start_mock_openai_server(vec![semantic_turn("2 + 3 = 4")]).await;
    let mut provider = OpenAiCompatibleProvider::new(OpenAiCompatibleConfig::new(url, "mock"));
    let mut h = Harness::new(cfg).unwrap();
    let err = h
        .prompt(
            "Add these values",
            &mut provider,
            None,
            CancellationToken::new(),
        )
        .await
        .err();
    assert!(err.is_some_and(|e| e.contains("NUMERIC_CONTRADICTION")));
}

#[tokio::test]
async fn adaptive_semantic_cost_receipt_and_token_usage_are_enforced() {
    for (flag, code) in [
        ("--max-auxiliary-tokens 5000", "TOKEN_BUDGET"),
        ("--max-auxiliary-cost 0.1", "COST_BUDGET"),
    ] {
        let tmp = TempDir::new("usage-receipt");
        let mut cfg = semantic_config(&format!("--semantic-verification required {flag}"));
        cfg.cwd = tmp.path.clone();
        let mut report = semantic_turn(
            r#"{"claims":[{"id":0,"status":"supported","source":0,"quote":"notice: 30 days"}],"covered":[0]}"#,
        );
        report[0]["usage"] = json!({"prompt_tokens":4900,"completion_tokens":200,"cost":0.2});
        let (url, _rx) =
            start_mock_openai_server(vec![semantic_turn("notice: 30 days"), report]).await;
        let mut provider = OpenAiCompatibleProvider::new(OpenAiCompatibleConfig::new(url, "mock"));
        let mut h = Harness::new(cfg).unwrap();
        let err = h
            .prompt(
                "notice: 30 days",
                &mut provider,
                None,
                CancellationToken::new(),
            )
            .await
            .unwrap_err();
        assert!(err.contains(code), "{err}");
    }
}

fn business_catalog(plan: Value) -> Value {
    json!({"schema":1,"revision":"business-v1","workflows":{"professional":{"signals":["revenue"],"workflow":"Compute net revenue","tools":["read"],"lessons":[],"verificationPlan":plan}}})
}

fn sales_rules() -> Value {
    json!({"version":1,"operations":[
 {"id":"valid","op":"filter_ne","args":["@source.sales.csv","status","cancelled"]},
 {"id":"gross","op":"sum","args":["$valid","amount"]},
 {"id":"refund","op":"sum","args":["$valid","refund"]},
 {"id":"net","op":"subtract","args":["$gross","$refund"]}],
 "assertions":[{"id":"correct","op":"eq","args":["@answer.net","$net"]}]})
}

#[tokio::test]
async fn adaptive_business_contract_rejects_mismatch_and_unknown_without_llm() {
    use rust_lightweight_agent::adaptive::Adaptive;
    for (answer, code) in [
        (r#"{"net":28}"#, ""),
        (r#"{"net":30}"#, "BUSINESS_RULE_FAILED"),
        (r#"{"other":28}"#, "RULE_UNKNOWN"),
    ] {
        let tmp = TempDir::new("sales-contract");
        fs::write(
            tmp.path.join("sales.csv"),
            "status,amount,refund\nok,10,0\ncancelled,42,0\nok,20,2",
        )
        .unwrap();
        let path = tmp.path.join("catalog.json");
        fs::write(&path, business_catalog(sales_rules()).to_string()).unwrap();
        let mut cfg = semantic_config("--max-repair-attempts 0");
        let mut adaptive = Adaptive::from_file("auto", &path).unwrap();
        adaptive.options = cfg.adaptive.take().unwrap().options;
        cfg.adaptive = Some(adaptive);
        cfg.cwd = tmp.path.clone();
        let read = vec![
            json!({"choices":[{"delta":{"tool_calls":[{"index":0,"id":"read","type":"function","function":{"name":"read","arguments":r#"{"path":"sales.csv"}"#}}]}}]}),
            json!({"choices":[{"delta":{},"finish_reason":"tool_calls"}]}),
        ];
        let (url, rx) = start_mock_openai_server(vec![read, semantic_turn(answer)]).await;
        let mut provider = OpenAiCompatibleProvider::new(OpenAiCompatibleConfig::new(url, "mock"));
        let mut h = Harness::new(cfg).unwrap();
        let (tx, mut events) = mpsc::unbounded_channel();
        let result = h
            .prompt(
                "Compute revenue from sales.csv",
                &mut provider,
                Some(tx),
                CancellationToken::new(),
            )
            .await;
        if code.is_empty() {
            result.unwrap();
        } else {
            assert!(result.unwrap_err().contains(code));
        }
        let mut metrics = Value::Null;
        while let Some(e) = events.recv().await {
            if matches!(e, AgentEvent::AdaptiveMetrics { .. }) {
                metrics = serde_json::to_value(e).unwrap();
            }
        }
        assert_eq!(
            metrics["semantic"]["rulesPassed"],
            usize::from(code.is_empty())
        );
        assert_eq!(
            metrics["semantic"]["rulesUnknown"],
            usize::from(code == "RULE_UNKNOWN")
        );
        assert_eq!(
            metrics["semantic"]["qualityScore"],
            if code.is_empty() { 100 } else { 0 }
        );
        assert_eq!(metrics["semantic"]["hardGatesPassed"], code.is_empty());
        assert_eq!(metrics["semantic"]["plannedAssertions"], 1);
        assert_eq!(metrics["semantic"]["factsObserved"], 9);
        assert!(!metrics.to_string().contains("sales.csv"));
        assert_eq!(rx.await.unwrap().len(), 2);
    }
}
#[tokio::test]
async fn adaptive_business_refinement_prefers_correct_repair() {
    for mode in ["parallel", "sequential"] {
        let tmp = TempDir::new("refinement");
        let mut cfg = semantic_config(&format!(
            "--semantic-verification auto --refinement {mode} --max-candidates 2"
        ));
        cfg.cwd = tmp.path.clone();
        let (url, rx) = start_mock_openai_server(vec![
            semantic_turn("2+3=6"),
            semantic_turn("2+3=4"),
            semantic_turn("2+3=5"),
        ])
        .await;
        let mut provider = OpenAiCompatibleProvider::new(OpenAiCompatibleConfig::new(url, "mock"));
        let mut h = Harness::new(cfg).unwrap();
        let result = h
            .prompt(
                "Add two numbers",
                &mut provider,
                None,
                CancellationToken::new(),
            )
            .await
            .unwrap();
        assert!(
            serde_json::to_string(result.last().unwrap())
                .unwrap()
                .contains("2+3=5")
        );
        let requests = rx.await.unwrap();
        assert_eq!(requests.len(), 3);
        assert_eq!(
            requests[2].to_string().contains("2+3=4"),
            mode == "sequential"
        );
    }
}

#[tokio::test]
async fn adaptive_planner_and_verifier_select_repairs_from_source_data() {
    // Identical proposed answers, different ground truth. Neither position can always win.
    for (refund, expected) in [(2, Some(28)), (4, Some(26)), (6, None)] {
        let tmp = TempDir::new("adaptive-contract-repair");
        let mut cfg = semantic_config(
            "--task-analysis hybrid --refinement parallel --max-candidates 2 --max-repair-attempts 1",
        );
        cfg.cwd = tmp.path.clone();
        fs::write(
            tmp.path.join("sales.csv"),
            format!("status,amount,refund\nok,10,0\ncancelled,42,0\nok,20,{refund}"),
        )
        .unwrap();
        let proposal = json!({
            "primaryDomain":"professional", "secondaryDomains":[], "intent":"analyze",
            "complexity":"low", "inputs":["csv"], "deliverables":["json"],
            "requiredCapabilities":["read"], "verification":["numeric"],
            "verificationPlan":sales_rules()
        });
        let read = vec![
            json!({"choices":[{"delta":{"tool_calls":[{"index":0,"id":"read","type":"function","function":{"name":"read","arguments":r#"{"path":"sales.csv"}"#}}]}}]}),
            json!({"choices":[{"delta":{},"finish_reason":"tool_calls"}]}),
        ];
        let (url, rx) = start_mock_openai_server(vec![
            semantic_turn(&proposal.to_string()),
            read,
            semantic_turn(r#"{"net":30}"#),
            semantic_turn(r#"{"net":28}"#),
            semantic_turn(r#"{"net":26}"#),
        ])
        .await;
        let mut provider = OpenAiCompatibleProvider::new(OpenAiCompatibleConfig::new(url, "mock"));
        let mut harness = Harness::new(cfg).unwrap();
        let (tx, mut events) = mpsc::unbounded_channel();
        let result = harness
            .prompt(
                "Compute net amount less refund except cancelled status from sales.csv. Return JSON net.",
                &mut provider,
                Some(tx),
                CancellationToken::new(),
            )
            .await;
        let mut metrics = Value::Null;
        while let Some(event) = events.recv().await {
            if matches!(event, AgentEvent::AdaptiveMetrics { .. }) {
                metrics = serde_json::to_value(event).unwrap();
            }
        }
        let semantic = &metrics["semantic"];
        assert_eq!(semantic["analysisAccepted"], true, "{metrics}");
        assert_eq!(semantic["plannedAssertions"], 1);
        assert_eq!(semantic["candidates"], 2, "{metrics}");
        assert_eq!(metrics["repairs"], 1);
        assert_eq!(rx.await.unwrap().len(), 5);
        if let Some(net) = expected {
            let messages = result.unwrap();
            let Message::Assistant { content, .. } = messages.last().unwrap() else {
                panic!("missing verified answer");
            };
            assert!(matches!(&content[..], [Block::Text { text, .. }] if *text == json!({"net":net}).to_string()));
            assert_eq!(semantic["rulesPassed"], 1);
            assert_eq!(semantic["hardGatesPassed"], true);
        } else {
            let error = result.unwrap_err();
            assert_eq!(error, "incomplete: NO_REPAIR_CANDIDATE");
            assert_ne!(semantic["hardGatesPassed"], true);
        }
    }
}

#[tokio::test]
async fn adaptive_business_hybrid_plan_from_task_is_enforced_and_private() {
    let tmp = TempDir::new("dynamic-rules");
    let mut cfg = semantic_config("--task-analysis hybrid --max-repair-attempts 0");
    cfg.cwd = tmp.path.clone();
    fs::write(
        tmp.path.join("sales.csv"),
        "status,amount,refund\nok,10,0\ncancelled,42,0\nok,20,2",
    )
    .unwrap();
    let proposal = json!({"primaryDomain":"professional","secondaryDomains":[],"intent":"analyze","complexity":"low","inputs":["csv"],"deliverables":["json"],"requiredCapabilities":["read"],"verification":["numeric"],"verificationPlan":sales_rules()});
    let read = vec![
        json!({"choices":[{"delta":{"tool_calls":[{"index":0,"id":"read","type":"function","function":{"name":"read","arguments":r#"{"path":"sales.csv"}"#}}]}}]}),
        json!({"choices":[{"delta":{},"finish_reason":"tool_calls"}]}),
    ];
    let (url, rx) = start_mock_openai_server(vec![
        semantic_turn(&proposal.to_string()),
        read,
        semantic_turn(r#"{"net":30}"#),
    ])
    .await;
    let mut provider = OpenAiCompatibleProvider::new(OpenAiCompatibleConfig::new(url, "mock"));
    let mut h = Harness::new(cfg).unwrap();
    let (tx, mut events) = mpsc::unbounded_channel();
    let err=h.prompt("Compute net amount less refund except cancelled status from sales.csv. Return JSON net.",&mut provider,Some(tx),CancellationToken::new()).await.unwrap_err();
    assert!(err.contains("BUSINESS_RULE_FAILED"), "{err}");
    assert_eq!(rx.await.unwrap().len(), 3);
    while let Some(event) = events.recv().await {
        if matches!(
            event,
            AgentEvent::AdaptiveSelection { .. } | AgentEvent::AdaptiveMetrics { .. }
        ) {
            let data = serde_json::to_string(&event).unwrap();
            assert!(!data.contains("sales.csv") && !data.contains("cancelled"));
        }
    }
}

#[tokio::test]
async fn phase_llm_required_for_short_task_and_adversary_can_veto() {
    let mut cfg = semantic_config(
        "--task-analysis llm --analyzer-model router --semantic-verification required --adversarial-model skeptic --max-repair-attempts 0",
    );
    let tmp = TempDir::new("llm-veto");
    cfg.cwd = tmp.path.clone();
    let proposal = json!({"primaryDomain":"legal","secondaryDomains":[],"intent":"verify","complexity":"low","inputs":[],"deliverables":[],"requiredCapabilities":[],"verification":["semantic"]});
    let ok = json!({"claims":[{"id":0,"status":"supported","source":0,"quote":"notice required"}],"covered":[0]});
    let no = json!({"claims":[{"id":0,"status":"conflict"}],"covered":[]});
    let (url, rx) = start_mock_openai_server(vec![
        semantic_turn(&proposal.to_string()),
        semantic_turn("notice required"),
        semantic_turn(&ok.to_string()),
        semantic_turn(&no.to_string()),
    ])
    .await;
    let mut provider = OpenAiCompatibleProvider::new(OpenAiCompatibleConfig::new(url, "mock"));
    let err = Harness::new(cfg)
        .unwrap()
        .prompt(
            "notice required",
            &mut provider,
            None,
            CancellationToken::new(),
        )
        .await
        .unwrap_err();
    assert!(err.contains("SOURCE_CONFLICT"), "{err}");
    let r = rx.await.unwrap();
    assert_eq!(r[0]["model"], "router");
    assert_eq!(r[3]["model"], "skeptic");
}
#[tokio::test]
async fn phase_classify_authorized_document_before_answer() {
    let tmp = TempDir::new("doc-role");
    fs::write(tmp.path.join("notice.txt"), "notice required").unwrap();
    let mut cfg = semantic_config("--document-analysis required");
    cfg.cwd = tmp.path.clone();
    let (url, rx) = start_mock_openai_server(vec![
        read_call_turn("read", "notice.txt"),
        semantic_turn(r#"{"documents":[{"id":1,"role":"amendment","quote":"notice required"}]}"#),
        semantic_turn("notice required"),
    ])
    .await;
    let mut provider = OpenAiCompatibleProvider::new(OpenAiCompatibleConfig::new(url, "mock"));
    Harness::new(cfg)
        .unwrap()
        .prompt(
            "Read notice.txt",
            &mut provider,
            None,
            CancellationToken::new(),
        )
        .await
        .unwrap();
    let r = rx.await.unwrap();
    assert!(r[1].to_string().contains("notice required"));
    assert!(r[2].to_string().contains("amendment"));
}
fn phase_call(name: &str, args: Value) -> Vec<Value> {
    vec![
        json!({"choices":[{"delta":{"tool_calls":[{"index":0,"id":"private","type":"function","function":{"name":name,"arguments":args.to_string()}}]}}]}),
        json!({"choices":[{"delta":{},"finish_reason":"tool_calls"}]}),
    ]
}
#[tokio::test]
async fn phase_readonly_candidate_can_compute_but_never_write() {
    let tmp = TempDir::new("candidate-tool");
    let mut cfg = semantic_config(
        "--semantic-verification auto --refinement parallel --max-candidates 2 --refinement-scope readonly",
    );
    cfg.cwd = tmp.path.clone();
    let (url, rx) = start_mock_openai_server(vec![
        semantic_turn("2+3=6"),
        phase_call("calculator", json!({"op":"add","a":"2","b":"3"})),
        phase_call("write", json!({"path":"leak","content":"bad"})),
        semantic_turn("2+3=5"),
    ])
    .await;
    let mut provider = OpenAiCompatibleProvider::new(OpenAiCompatibleConfig::new(url, "mock"));
    let out = Harness::new(cfg)
        .unwrap()
        .prompt(
            "Add two numbers",
            &mut provider,
            None,
            CancellationToken::new(),
        )
        .await
        .unwrap();
    assert!(
        serde_json::to_string(out.last().unwrap())
            .unwrap()
            .contains("2+3=5")
    );
    assert!(!tmp.path.join("leak").exists());
    let r = rx.await.unwrap();
    assert!(r[3]["messages"].to_string().contains("result"));
}

#[cfg(feature = "documents")]
#[tokio::test]
async fn phase_vision_uses_image_model_and_returns_text() {
    use base64::Engine;
    let tmp = TempDir::new("vision-model");
    let mut cfg = semantic_config("--vision-model eyes");
    cfg.selected_tools = vec!["chart_extract".into()];
    cfg.cwd = tmp.path.clone();
    fs::write(tmp.path.join("graph.png"),base64::engine::general_purpose::STANDARD.decode("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+aD5kAAAAASUVORK5CYII=").unwrap()).unwrap();
    let (url,rx)=start_mock_openai_server(vec![phase_call("chart_extract",json!({"path":"graph.png"})),semantic_turn(r#"{"text":"sales chart","points":[{"label":"May","value":"12","unit":"USD","uncertainty":"estimated"}]}"#),semantic_turn("sales chart")]).await;
    let mut p = OpenAiCompatibleProvider::new(OpenAiCompatibleConfig::new(url, "mock"));
    Harness::new(cfg)
        .unwrap()
        .prompt("Inspect graph.png", &mut p, None, CancellationToken::new())
        .await
        .unwrap();
    let r = rx.await.unwrap();
    assert_eq!(r[1]["model"], "eyes");
    assert!(r[1].to_string().contains("data:image/png"));
    assert!(r[2].to_string().contains("estimated"));
    assert!(!r[2].to_string().contains("data:image/png"));
}

#[tokio::test]
async fn phase_isolated_selects_checked_write_without_touching_loser() {
    use rust_lightweight_agent::adaptive::Adaptive;
    let tmp = TempDir::new("promotion");
    let path = tmp.path.join("contract.json");
    fs::write(&path,json!({"schema":1,"revision":"r1","workflows":{"professional":{"signals":["report"],"workflow":"write report","required":["write"],"tools":["write"],"lessons":[],"milestones":["write"],"artifacts":["report.json"],"repair":true,"checks":[{"kind":"json_fields","file":"report.json","required":["total"]}]}}}).to_string()).unwrap();
    let mut cfg =
        semantic_config("--refinement parallel --max-candidates 2 --refinement-scope isolated");
    let mut a = Adaptive::from_file("auto", &path).unwrap();
    a.options = cfg.adaptive.take().unwrap().options;
    cfg.adaptive = Some(a);
    cfg.cwd = tmp.path.clone();
    cfg.selected_tools = vec!["write".into()];
    let (url, rx) = start_mock_openai_server(vec![
        adaptive_write("first", "report.json", "{}"),
        done_turn(),
        adaptive_write("bad", "leak.json", "{}"),
        adaptive_write("good", "report.json", r#"{"total":42}"#),
        done_turn(),
    ])
    .await;
    let mut p = OpenAiCompatibleProvider::new(OpenAiCompatibleConfig::new(url, "mock"));
    Harness::new(cfg)
        .unwrap()
        .prompt("report", &mut p, None, CancellationToken::new())
        .await
        .unwrap();
    assert_eq!(rx.await.unwrap().len(), 5);
    assert!(!tmp.path.join("leak.json").exists());
    assert_eq!(
        fs::read_to_string(tmp.path.join("report.json")).unwrap(),
        r#"{"total":42}"#
    );
}
#[tokio::test]
async fn phase_zero_candidate_budget_blocks_fork() {
    let tmp = TempDir::new("fork-budget");
    let mut cfg = semantic_config(
        "--semantic-verification auto --refinement parallel --max-candidates 2 --max-candidate-tokens 0",
    );
    cfg.cwd = tmp.path.clone();
    let (url, rx) = start_mock_openai_server(vec![semantic_turn("2+3=6")]).await;
    let mut p = OpenAiCompatibleProvider::new(OpenAiCompatibleConfig::new(url, "mock"));
    let err = Harness::new(cfg)
        .unwrap()
        .prompt("Add two numbers", &mut p, None, CancellationToken::new())
        .await
        .unwrap_err();
    assert!(err.contains("TOKEN_BUDGET"), "{err}");
    assert_eq!(rx.await.unwrap().len(), 1);
}

#[tokio::test]
async fn phase_document_rule_rejects_wrong_sum_and_invented_quotes() {
    for (quote, expected) in [
        ("amount", "BUSINESS_RULE_FAILED"),
        ("fiction", "INVALID_DOCUMENT_ROLE"),
    ] {
        let tmp = TempDir::new("dynamic-doc");
        fs::write(tmp.path.join("sales.csv"), "amount\n5\n7").unwrap();
        let mut cfg = semantic_config("--document-analysis required --max-repair-attempts 0");
        cfg.cwd = tmp.path.clone();
        let proposal = json!({"documents":[{"id":1,"role":"dataset","quote":quote}],"verificationPlan":{"version":1,"operations":[{"id":"total","op":"sum","args":["@source.sales.csv","amount"]}],"assertions":[{"id":"check","op":"eq","args":["@answer.total","$total"]}]}});
        let mut turns = vec![
            read_call_turn("document", "sales.csv"),
            semantic_turn(&proposal.to_string()),
        ];
        if quote == "amount" {
            turns.push(semantic_turn(r#"{"total":99}"#))
        }
        let (url, _rx) = start_mock_openai_server(turns).await;
        let mut p = OpenAiCompatibleProvider::new(OpenAiCompatibleConfig::new(url, "mock"));
        let e = Harness::new(cfg)
            .unwrap()
            .prompt(
                "Read sales.csv and return JSON total",
                &mut p,
                None,
                CancellationToken::new(),
            )
            .await
            .unwrap_err();
        assert!(e.contains(expected), "{e}");
    }
}
#[tokio::test]
async fn phase_isolated_python_has_private_scratch_and_no_host_mounts() {
    let Ok(image) = std::env::var("RLA_DOCUMENT_IMAGE") else {
        return;
    };
    let tmp = TempDir::new("scratch");
    let mut cfg = semantic_config(&format!(
        "--semantic-verification auto --refinement sequential --max-candidates 2 --refinement-scope isolated --candidate-image {}",
        image.trim_start_matches("sha256:")
    ));
    cfg.cwd = tmp.path.clone();
    let (url, rx) = start_mock_openai_server(vec![
        semantic_turn("2+3=6"),
        phase_call(
            "sandbox_python",
            json!({"code":"open('private.txt','w').write('5')"}),
        ),
        phase_call(
            "sandbox_python",
            json!({"code":"print('scratch='+open('private.txt').read())"}),
        ),
        semantic_turn("2+3=4"),
        phase_call(
            "sandbox_python",
            json!({"code":"import os; print('exists='+str(os.path.exists('private.txt')))"}),
        ),
        semantic_turn("2+3=5"),
    ])
    .await;
    let mut p = OpenAiCompatibleProvider::new(OpenAiCompatibleConfig::new(url, "mock"));
    Harness::new(cfg)
        .unwrap()
        .prompt("Add two numbers", &mut p, None, CancellationToken::new())
        .await
        .unwrap();
    let r = rx.await.unwrap();
    assert!(r[3].to_string().contains("scratch=5"));
    assert!(r[5].to_string().contains("exists=False"));
    assert!(!tmp.path.join("private.txt").exists());
}
#[tokio::test]
async fn phase_review_budget_covers_two_independent_passes_after_repair() {
    let tmp = TempDir::new("review-budget");
    let mut cfg = semantic_config(
        "--semantic-verification required --adversarial-model challenger --max-verification-calls 6",
    );
    cfg.cwd = tmp.path.clone();
    let good = semantic_turn(
        r#"{"claims":[{"id":0,"status":"supported","source":0,"quote":"notice required"}],"covered":[0]}"#,
    );
    let bad = semantic_turn(r#"{"claims":[{"id":0,"status":"unsupported"}],"covered":[]}"#);
    let (url, rx) = start_mock_openai_server(vec![
        semantic_turn("notice required"),
        good.clone(),
        bad,
        semantic_turn("notice required"),
        good.clone(),
        good,
    ])
    .await;
    let mut p = OpenAiCompatibleProvider::new(OpenAiCompatibleConfig::new(url, "mock"));
    Harness::new(cfg)
        .unwrap()
        .prompt("notice required", &mut p, None, CancellationToken::new())
        .await
        .unwrap();
    let r = rx.await.unwrap();
    assert_eq!(r.len(), 6);
    assert_eq!(r[5]["model"], "challenger");
}

#[tokio::test]
async fn phase_total_cost_requires_receipts_for_solver() {
    let tmp = TempDir::new("task-limit");
    let mut cfg = semantic_config("--max-task-cost 1");
    cfg.cwd = tmp.path.clone();
    let (url, _rx) = start_mock_openai_server(vec![semantic_turn("ok")]).await;
    let mut p = OpenAiCompatibleProvider::new(OpenAiCompatibleConfig::new(url, "mock"));
    let e = Harness::new(cfg)
        .unwrap()
        .prompt("say ok", &mut p, None, CancellationToken::new())
        .await
        .unwrap_err();
    assert!(e.contains("USAGE_UNAVAILABLE"), "{e}");
}

#[tokio::test]
async fn phase_rank_prefers_observed_claim_to_short_unsupported_answer() {
    let tmp = TempDir::new("evidence-ranking");
    let mut cfg = semantic_config(
        "--semantic-verification required --refinement parallel --max-candidates 2",
    );
    cfg.cwd = tmp.path.clone();
    let good = semantic_turn(
        r#"{"claims":[{"id":0,"status":"supported","source":0,"quote":"notice required"}],"covered":[0]}"#,
    );
    let bad = semantic_turn(r#"{"claims":[{"id":0,"status":"unsupported"}],"covered":[]}"#);
    let (url, _rx) = start_mock_openai_server(vec![
        semantic_turn("unsure"),
        bad,
        semantic_turn("no"),
        semantic_turn("notice required"),
        good,
    ])
    .await;
    let mut p = OpenAiCompatibleProvider::new(OpenAiCompatibleConfig::new(url, "mock"));
    let result = Harness::new(cfg)
        .unwrap()
        .prompt("notice required", &mut p, None, CancellationToken::new())
        .await
        .unwrap();
    assert!(
        serde_json::to_string(result.last().unwrap())
            .unwrap()
            .contains("notice required")
    );
}
#[tokio::test]
async fn phase_cli_rejects_invalid_llm_proposal_instead_of_silent_fallback() {
    let tmp = TempDir::new("strict-analyzer");
    let mut cfg = semantic_config("--task-analysis llm");
    cfg.cwd = tmp.path.clone();
    let (url, rx) = start_mock_openai_server(vec![semantic_turn("{}")]).await;
    let mut p = OpenAiCompatibleProvider::new(OpenAiCompatibleConfig::new(url, "mock"));
    let e = Harness::new(cfg)
        .unwrap()
        .prompt("short", &mut p, None, CancellationToken::new())
        .await
        .unwrap_err();
    assert!(e.contains("INVALID_RESPONSE"), "{e}");
    assert_eq!(rx.await.unwrap().len(), 1);
}

#[cfg(feature = "documents")]
#[tokio::test]
async fn office_skill_vision_checks_rendered_page_before_report() {
    if std::env::var_os("RLA_SKILL_IMAGE").is_none() {
        return;
    }
    let tmp = TempDir::new("office-vision");
    let mut cfg = semantic_config("--vision-model eyes");
    cfg.cwd = tmp.path.clone();
    cfg.selected_tools = vec!["skill_validate_output".into()];
    let mut book = rust_xlsxwriter::Workbook::new();
    book.add_worksheet()
        .write_string(0, 0, "Quarterly revenue")
        .unwrap();
    book.save(tmp.path.join("sales.xlsx")).unwrap();
    let (url, rx) = start_mock_openai_server(vec![
        phase_call(
            "skill_validate_output",
            json!({"path":"sales.xlsx","visionPage":1}),
        ),
        semantic_turn(r#"{"issues":["clipped heading"]}"#),
        semantic_turn("Fix clipped heading"),
    ])
    .await;
    let mut p = OpenAiCompatibleProvider::new(OpenAiCompatibleConfig::new(url, "mock"));
    Harness::new(cfg)
        .unwrap()
        .prompt("Review layout", &mut p, None, CancellationToken::new())
        .await
        .unwrap();
    let r = tokio::time::timeout(std::time::Duration::from_secs(8), rx)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(r[1]["model"], "eyes");
    assert!(r[1].to_string().contains("image/png"));
    assert!(r[2].to_string().contains("clipped heading"));
    assert!(r[2].to_string().contains("visualPassed"));
    assert!(!r[2].to_string().contains("image/png"));
}

#[tokio::test]
async fn child_resume_and_cancel() {
    use rust_lightweight_agent::agent::jobs::{JobRecord, JobState, completion_inbox_id, transition};
    use rust_lightweight_agent::session::{SessionHeader, SessionRecord, load_session};
    use std::collections::BTreeSet;
    use std::sync::atomic::{AtomicBool, AtomicUsize};
    use std::sync::{Arc, Mutex};
    use tokio::sync::Notify;

    // Pure state-machine sanity checks.
    assert_eq!(transition(JobState::Queued, JobState::Running), Ok(JobState::Running));
    assert_eq!(transition(JobState::Queued, JobState::Cancelled), Ok(JobState::Cancelled));
    assert_eq!(transition(JobState::Queued, JobState::Interrupted), Ok(JobState::Interrupted));
    assert_eq!(transition(JobState::Running, JobState::Completed), Ok(JobState::Completed));
    assert_eq!(transition(JobState::Running, JobState::Cancelled), Ok(JobState::Cancelled));
    assert_eq!(transition(JobState::Running, JobState::Interrupted), Ok(JobState::Interrupted));
    assert_eq!(transition(JobState::Interrupted, JobState::Queued), Ok(JobState::Queued));
    assert_eq!(transition(JobState::Interrupted, JobState::Running), Ok(JobState::Running));
    assert_eq!(transition(JobState::Interrupted, JobState::Cancelled), Ok(JobState::Cancelled));
    assert!(transition(JobState::Completed, JobState::Running).is_err());
    assert!(transition(JobState::Completed, JobState::Cancelled).is_err());
    assert!(transition(JobState::Cancelled, JobState::Running).is_err());
    assert!(transition(JobState::Cancelled, JobState::Completed).is_err());

    // A worker can sample its token before the root cancels and commit after it.
    let jobs = rust_lightweight_agent::agent::jobs::JobManager::new("race".into());
    let root = CancellationToken::new();
    let child = root.child_token();
    let job = jobs.create_queued("reader".into(), BTreeSet::new(), child.clone()).unwrap();
    assert!(jobs.mark_running(&job.id));
    let sampled = child.is_cancelled();
    root.cancel();
    jobs.finish_run(&job.id, Vec::new(), Some("late".into()), None, sampled);
    let terminal = jobs.get(&job.id).unwrap();
    assert_eq!(terminal.state, JobState::Cancelled);
    assert!(terminal.result_summary.is_none());

    let tmp = TempDir::new("child-resume-cancel");
    let agent_dir = tmp.path.join("agent-home");
    let agents_dir = tmp.path.join("agents");
    fs::create_dir_all(&agent_dir).unwrap();
    fs::create_dir_all(&agents_dir).unwrap();
    let value_path = tmp.path.join("value.txt");
    fs::write(&value_path, "42").unwrap();
    fs::write(tmp.path.join("other.txt"), "other-content").unwrap();
    let worker_path = agents_dir.join("worker.md");
    fs::write(
        &worker_path,
        "---\nname: worker\ndescription: Background file reader\ntools: Read, Write\n---\nRemember numbers you read.",
    )
    .unwrap();

    // 1. Default inline mode (background_agents = false) must reject background: true.
    {
        let (url, _rx) = start_mock_openai_server(vec![
            vec![json!({"choices":[{"delta":{"tool_calls":[{"index":0,"id":"bg0","type":"function","function":{"name":"delegate_agent","arguments":"{\"agent\":\"worker\",\"task\":\"bg denied\",\"background\":true}"}}]},"finish_reason":"tool_calls"}],"usage":{"prompt_tokens":10,"completion_tokens":5,"total_tokens":15}})],
            vec![json!({"choices":[{"delta":{"content":"rejected"},"finish_reason":"stop"}],"usage":{"prompt_tokens":10,"completion_tokens":5,"total_tokens":15}})],
        ])
        .await;
        let mut h = Harness::new(HarnessConfig {
            cwd: tmp.path.clone(),
            agent_dir: Some(agent_dir.clone()),
            selected_tools: vec!["read".into()],
            include_default_skills: false,
            custom_agent_paths: vec![worker_path.clone()],
            ..Default::default()
        })
        .unwrap();
        let mut cfg = OpenAiCompatibleConfig::new(url, "mock-bg-off");
        cfg.max_retries = 0;
        let mut p = OpenAiCompatibleProvider::new(cfg);
        let (tx, mut rx) = mpsc::unbounded_channel();
        h.prompt("try bg", &mut p, Some(tx), CancellationToken::new())
            .await
            .unwrap();
        let mut saw_bg_err = false;
        while let Ok(ev) = rx.try_recv() {
            if let AgentEvent::ToolExecutionEnd {
                tool_name,
                is_error,
                result,
                ..
            } = ev
                && tool_name == "delegate_agent"
            {
                assert!(is_error, "background:true must error when disabled: {result:?}");
                saw_bg_err = true;
            }
        }
        assert!(saw_bg_err, "expected delegate_agent error event");
    }

    // Dynamic scripted HTTP server supporting concurrent parent + child requests with latches.
    let child_blocked = Arc::new(AtomicBool::new(false));
    let parent_reads_while_blocked_counter = Arc::new(AtomicUsize::new(0));
    let release_child = Arc::new(Notify::new());
    let wait_entered = Arc::new(AtomicUsize::new(0));
    let both_waiters_entered = Arc::new(Notify::new());
    let wait_gate = Arc::new(Notify::new());
    let saw_canary_in_child = Arc::new(AtomicBool::new(false));
    let saw_value_in_followup = Arc::new(AtomicBool::new(false));
    let spawned_job_id = Arc::new(Mutex::new(None::<String>));
    let parent_turn_count = Arc::new(AtomicUsize::new(0));
    let child_turn_count = Arc::new(AtomicUsize::new(0));
    let followup_called = Arc::new(AtomicBool::new(false));
    let third_spawn_attempted = Arc::new(AtomicBool::new(false));
    let third_spawn_rejected = Arc::new(AtomicBool::new(false));
    let third_spawn_done = Arc::new(Notify::new());

    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let addr = listener.local_addr().unwrap();
    let base_url = format!("http://{addr}");

    let cb = child_blocked.clone();
    let pr = parent_reads_while_blocked_counter.clone();
    let rc = release_child.clone();
    let we = wait_entered.clone();
    let bw = both_waiters_entered.clone();
    let wg = wait_gate.clone();
    let sc = saw_canary_in_child.clone();
    let sv = saw_value_in_followup.clone();
    let sj = spawned_job_id.clone();
    let pt = parent_turn_count.clone();
    let ct = child_turn_count.clone();
    let fc = followup_called.clone();
    let ts = third_spawn_attempted.clone();
    let tr = third_spawn_rejected.clone();
    let td = third_spawn_done.clone();

    let server_task = tokio::spawn(async move {
        let send_sse = |mut socket: tokio::net::TcpStream, chunk: Value| async move {
            let body = format!("data: {chunk}\n\ndata: [DONE]\n\n");
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            let _ = socket.write_all(resp.as_bytes()).await;
            let _ = socket.shutdown().await;
        };

        loop {
            let Ok((mut socket, _)) = listener.accept().await else {
                break;
            };
            let cb = cb.clone();
            let pr = pr.clone();
            let rc = rc.clone();
            let we = we.clone();
            let bw = bw.clone();
            let wg = wg.clone();
            let sc = sc.clone();
            let sv = sv.clone();
            let sj = sj.clone();
            let pt = pt.clone();
            let ct = ct.clone();
            let fc = fc.clone();
            let ts = ts.clone();
            let tr = tr.clone();
            let td = td.clone();

            tokio::spawn(async move {
                let mut reader = BufReader::new(&mut socket);
                let mut content_length = 0usize;
                loop {
                    let mut line = String::new();
                    let n = reader.read_line(&mut line).await.unwrap_or(0);
                    if n == 0 || line == "\r\n" {
                        break;
                    }
                    if let Some((k, v)) = line.split_once(':')
                        && k.trim().eq_ignore_ascii_case("content-length")
                    {
                        content_length = v.trim().parse().unwrap_or(0);
                    }
                }
                let mut body_buf = vec![0u8; content_length];
                if reader.read_exact(&mut body_buf).await.is_err() {
                    return;
                }
                let parsed: Value = serde_json::from_slice(&body_buf).unwrap();
                let msgs = parsed["messages"].as_array().cloned().unwrap_or_default();
                let full_text = serde_json::to_string(&msgs).unwrap_or_default();
                let is_subagent = msgs.first().is_some_and(|m| {
                    m["role"] == "system"
                        && m["content"]
                            .as_str()
                            .is_some_and(|s| s.contains("You are subagent 'worker'"))
                });

                if is_subagent {
                    if full_text.contains("PARENT_CANARY_XYZ") {
                        sc.store(true, Ordering::SeqCst);
                    }
                    if full_text.contains("WAIT_FOR_CANCEL") {
                        let count = we.fetch_add(1, Ordering::SeqCst) + 1;
                        if count >= 2 {
                            bw.notify_one();
                        }
                        // Wait until cancelled (connection dropped) or gate opened.
                        wg.notified().await;
                        let chunk = json!({"choices":[{"delta":{"content":"late"},"finish_reason":"stop"}],"usage":{"prompt_tokens":10,"completion_tokens":5,"total_tokens":15}});
                        send_sse(socket, chunk).await;
                        return;
                    }
                    if full_text.contains("What number did you remember?") {
                        if full_text.contains("42") {
                            sv.store(true, Ordering::SeqCst);
                        }
                        let chunk = json!({"choices":[{"delta":{"content":"42"},"finish_reason":"stop"}],"usage":{"prompt_tokens":10,"completion_tokens":5,"total_tokens":15}});
                        send_sse(socket, chunk).await;
                        return;
                    }
                    if full_text.contains("RESUME_CHECK") {
                        let chunk = json!({"choices":[{"delta":{"content":"resumed-ok"},"finish_reason":"stop"}],"usage":{"prompt_tokens":10,"completion_tokens":5,"total_tokens":15}});
                        send_sse(socket, chunk).await;
                        return;
                    }
                    let turn = ct.fetch_add(1, Ordering::SeqCst);
                    if turn == 0 {
                        cb.store(true, Ordering::SeqCst);
                        rc.notified().await;
                        cb.store(false, Ordering::SeqCst);
                        let chunk = json!({"choices":[{"delta":{"tool_calls":[{"index":0,"id":"r1","type":"function","function":{"name":"read","arguments":"{\"path\":\"value.txt\"}"}}]},"finish_reason":"tool_calls"}],"usage":{"prompt_tokens":10,"completion_tokens":10,"total_tokens":20}});
                        send_sse(socket, chunk).await;
                    } else {
                        let chunk = json!({"choices":[{"delta":{"content":"I read 42."},"finish_reason":"stop"}],"usage":{"prompt_tokens":10,"completion_tokens":5,"total_tokens":15}});
                        send_sse(socket, chunk).await;
                    }
                    return;
                }

                // Parent requests
                if full_text.contains("CANCEL_TWO_CHILDREN") {
                    if !full_text.contains("wait-child-1") {
                        let chunk = json!({"choices":[{"delta":{"tool_calls":[
                            {"index":0,"id":"w1","type":"function","function":{"name":"delegate_agent","arguments":"{\"agent\":\"worker\",\"task\":\"WAIT_FOR_CANCEL wait-child-1\",\"background\":true}"}}
                        ]},"finish_reason":"tool_calls"}],"usage":{"prompt_tokens":10,"completion_tokens":10,"total_tokens":20}});
                        send_sse(socket, chunk).await;
                    } else if !full_text.contains("wait-child-2") {
                        let chunk = json!({"choices":[{"delta":{"tool_calls":[
                            {"index":0,"id":"w2","type":"function","function":{"name":"delegate_agent","arguments":"{\"agent\":\"worker\",\"task\":\"WAIT_FOR_CANCEL wait-child-2\",\"background\":true}"}}
                        ]},"finish_reason":"tool_calls"}],"usage":{"prompt_tokens":10,"completion_tokens":10,"total_tokens":20}});
                        send_sse(socket, chunk).await;
                    } else if !ts.swap(true, Ordering::SeqCst) {
                        // Attempt a 3rd active background spawn — must be rejected cleanly.
                        let chunk = json!({"choices":[{"delta":{"tool_calls":[
                            {"index":0,"id":"w3","type":"function","function":{"name":"delegate_agent","arguments":"{\"agent\":\"worker\",\"task\":\"WAIT_FOR_CANCEL wait-child-3\",\"background\":true}"}}
                        ]},"finish_reason":"tool_calls"}],"usage":{"prompt_tokens":10,"completion_tokens":10,"total_tokens":20}});
                        send_sse(socket, chunk).await;
                    } else {
                        if full_text.contains("limit") || full_text.contains("max 2") {
                            tr.store(true, Ordering::SeqCst);
                        }
                        td.notify_one();
                        // Keep the parent active until the in-flight root request is cancelled.
                        wg.notified().await;
                    }
                    return;
                }

                if full_text.contains("FOLLOW_UP_JOB") {
                    if !fc.swap(true, Ordering::SeqCst) {
                        let jid = sj.lock().unwrap().clone().expect("jobId must exist");
                        let args = json!({
                            "agent": "worker",
                            "task": "What number did you remember?",
                            "job_id": jid,
                        })
                        .to_string();
                        let chunk = json!({"choices":[{"delta":{"tool_calls":[{"index":0,"id":"fu1","type":"function","function":{"name":"delegate_agent","arguments":args}}]},"finish_reason":"tool_calls"}],"usage":{"prompt_tokens":10,"completion_tokens":10,"total_tokens":20}});
                        send_sse(socket, chunk).await;
                    } else {
                        let chunk = json!({"choices":[{"delta":{"content":"followup done"},"finish_reason":"stop"}],"usage":{"prompt_tokens":10,"completion_tokens":5,"total_tokens":15}});
                        send_sse(socket, chunk).await;
                    }
                    return;
                }

                let turn = pt.fetch_add(1, Ordering::SeqCst);
                match turn {
                    0 => {
                        let chunk = json!({"choices":[{"delta":{"tool_calls":[{"index":0,"id":"bg1","type":"function","function":{"name":"delegate_agent","arguments":"{\"agent\":\"worker\",\"task\":\"Read value.txt and remember the number.\",\"background\":true}"}}]},"finish_reason":"tool_calls"}],"usage":{"prompt_tokens":10,"completion_tokens":10,"total_tokens":20}});
                        send_sse(socket, chunk).await;
                    }
                    1 => {
                        // Extract jobId from the tool result message.
                        let jid = msgs.iter().rev().find_map(|m| {
                            if m["role"] == "tool" {
                                let content = m["content"].as_str()?;
                                let v: Value = serde_json::from_str(content).ok()?;
                                v.get("jobId").and_then(Value::as_str).map(ToOwned::to_owned)
                            } else {
                                None
                            }
                        });
                        if let Some(id) = jid {
                            *sj.lock().unwrap() = Some(id);
                        }
                        let chunk = json!({"choices":[{"delta":{"tool_calls":[{"index":0,"id":"pr1","type":"function","function":{"name":"read","arguments":"{\"path\":\"other.txt\"}"}}]},"finish_reason":"tool_calls"}],"usage":{"prompt_tokens":10,"completion_tokens":10,"total_tokens":20}});
                        send_sse(socket, chunk).await;
                    }
                    _ => {
                        if full_text.contains("other-content") && cb.load(Ordering::SeqCst) {
                            pr.fetch_add(1, Ordering::SeqCst);
                        }
                        rc.notify_waiters();
                        let chunk = json!({"choices":[{"delta":{"content":"parent finished turn"},"finish_reason":"stop"}],"usage":{"prompt_tokens":10,"completion_tokens":5,"total_tokens":15}});
                        send_sse(socket, chunk).await;
                    }
                }
            });
        }
    });

    // 2. Spawn blocked child, complete parent read while blocked, await completion delivery once.
    let session_path = tmp.path.join("owned.jsonl");
    let mut harness = Harness::new(HarnessConfig {
        cwd: tmp.path.clone(),
        agent_dir: Some(agent_dir.clone()),
        selected_tools: vec!["read".into()],
        include_default_skills: false,
        custom_agent_paths: vec![worker_path.clone()],
        session_path: Some(session_path.clone()),
        background_agents: true,
        ..Default::default()
    })
    .unwrap();
    let mut cfg = OpenAiCompatibleConfig::new(base_url.clone(), "mock-bg");
    cfg.max_retries = 0;
    let mut provider = OpenAiCompatibleProvider::new(cfg.clone());

    harness
        .prompt(
            "PARENT_CANARY_XYZ spawn worker and read other.txt",
            &mut provider,
            None,
            CancellationToken::new(),
        )
        .await
        .unwrap();
    let parent_reads_while_blocked = parent_reads_while_blocked_counter.load(Ordering::SeqCst);
    let _ = harness.await_background_jobs().await;
    let job_id = spawned_job_id.lock().unwrap().clone().expect("jobId returned");

    // 3. Remove value.txt so follow-up CANNOT re-read it; follow up by job_id.
    fs::remove_file(&value_path).unwrap();
    let (tx, mut rx) = mpsc::unbounded_channel();
    harness
        .prompt(
            "FOLLOW_UP_JOB",
            &mut provider,
            Some(tx),
            CancellationToken::new(),
        )
        .await
        .unwrap();
    let mut remembered = String::new();
    while let Ok(ev) = rx.try_recv() {
        if let AgentEvent::ToolExecutionEnd {
            tool_name,
            result,
            is_error,
            ..
        } = ev
            && tool_name == "delegate_agent"
        {
            assert!(!is_error, "follow-up failed: {result:?}");
            remembered = result
                .content
                .iter()
                .filter_map(|b| match b {
                    Block::Text { text, .. } => Some(text.as_str()),
                    _ => None,
                })
                .collect::<Vec<_>>()
                .join("\n")
                .trim()
                .to_owned();
        }
    }
    assert!(saw_value_in_followup.load(Ordering::SeqCst), "private retained history must contain 42");
    assert!(!saw_canary_in_child.load(Ordering::SeqCst), "parent canary leaked to child");

    let inbox_prefix = completion_inbox_id(&job_id);
    let completion_deliveries = harness
        .session_inbox()
        .entries
        .iter()
        .filter(|e| e.id == inbox_prefix)
        .count();

    // 4. Two concurrent waiting children cancelled by root CancellationToken (3rd rejected).
    let root_cancel = CancellationToken::new();
    let cancel_trigger = root_cancel.clone();
    let bw_wait = both_waiters_entered.clone();
    let td_wait = third_spawn_done.clone();
    let canceller = tokio::spawn(async move {
        bw_wait.notified().await;
        td_wait.notified().await;
        cancel_trigger.cancel();
    });
    let _ = harness
        .prompt("CANCEL_TWO_CHILDREN", &mut provider, None, root_cancel)
        .await;
    let _ = canceller.await;
    // The turn itself must drain the workers and persist the result before returning.
    let cancelled = harness.background_job_records().into_iter()
        .filter(|job| job.state == JobState::Cancelled)
        .collect::<Vec<_>>();
    assert_eq!(cancelled.len(), 2);
    assert_ne!(cancelled[0].id, cancelled[1].id);
    assert!(cancelled.iter().all(|job| !job.completion_delivered && job.result_summary.is_none()));
    assert_eq!(load_session(&session_path).unwrap().jobs, harness.background_job_records());
    assert!(third_spawn_rejected.load(Ordering::SeqCst), "3rd active background child must be rejected");
    let active_after_cancel = harness.active_background_job_count();
    let total_completions_after_cancel = harness
        .session_inbox()
        .entries
        .iter()
        .filter(|e| e.id.starts_with("job-complete:"))
        .count();
    assert_eq!(total_completions_after_cancel, 1, "cancelled jobs must never deliver completion");

    // 5. Foreign session job_id must be rejected.
    let foreign_session = tmp.path.join("foreign.jsonl");
    let hdr = SessionHeader {
        version: 1,
        cwd: tmp.path.clone(),
        model_id: "mock-bg".into(),
        provider: "openai-compatible".into(),
        thinking_level: "off".into(),
        revision: 0,
        turn_sequence: 0,
    };
    let foreign_job = JobRecord {
        id: "job-foreign-1".into(),
        owner_session_id: "owned.jsonl".into(),
        agent_name: "worker".into(),
        state: JobState::Interrupted,
        granted_tools: BTreeSet::from(["read".into()]),
        messages: Vec::new(),
        completion_delivered: false,
        result_summary: None,
        error: None,
    };
    fs::write(
        &foreign_session,
        format!(
            "{}\n{}\n",
            serde_json::to_string(&SessionRecord::Header(hdr.clone())).unwrap(),
            serde_json::to_string(&SessionRecord::Job { job: foreign_job }).unwrap(),
        ),
    )
    .unwrap();
    let (foreign_url, _frx) = start_mock_openai_server(vec![
        vec![json!({"choices":[{"delta":{"tool_calls":[{"index":0,"id":"fg1","type":"function","function":{"name":"delegate_agent","arguments":"{\"agent\":\"worker\",\"task\":\"RESUME_CHECK\",\"job_id\":\"job-foreign-1\"}"}}]},"finish_reason":"tool_calls"}],"usage":{"prompt_tokens":10,"completion_tokens":5,"total_tokens":15}})],
        vec![json!({"choices":[{"delta":{"content":"done"},"finish_reason":"stop"}],"usage":{"prompt_tokens":10,"completion_tokens":5,"total_tokens":15}})],
    ])
    .await;
    let mut foreign_harness = Harness::new(HarnessConfig {
        cwd: tmp.path.clone(),
        agent_dir: Some(agent_dir.clone()),
        selected_tools: vec!["read".into()],
        include_default_skills: false,
        custom_agent_paths: vec![worker_path.clone()],
        session_path: Some(foreign_session),
        background_agents: true,
        ..Default::default()
    })
    .unwrap();
    let mut fcfg = OpenAiCompatibleConfig::new(foreign_url, "mock-bg");
    fcfg.max_retries = 0;
    let mut fprov = OpenAiCompatibleProvider::new(fcfg);
    let (ftx, mut frx) = mpsc::unbounded_channel();
    foreign_harness
        .prompt("try foreign job", &mut fprov, Some(ftx), CancellationToken::new())
        .await
        .unwrap();
    let mut foreign_err = false;
    while let Ok(ev) = frx.try_recv() {
        if let AgentEvent::ToolExecutionEnd {
            tool_name,
            is_error,
            result,
            ..
        } = ev
            && tool_name == "delegate_agent"
        {
            assert!(is_error, "foreign job_id must be rejected: {result:?}");
            foreign_err = true;
        }
    }
    assert!(foreign_err, "expected foreign job_id rejection error");

    // 6. Restart marks Running job as Interrupted and rechecks T3 child_grants on resume.
    let restart_session = tmp.path.join("restart.jsonl");
    let running_job = JobRecord {
        id: "job-restart-1".into(),
        owner_session_id: "restart.jsonl".into(),
        agent_name: "worker".into(),
        state: JobState::Running,
        granted_tools: BTreeSet::from(["read".into(), "write".into()]),
        messages: Vec::new(),
        completion_delivered: false,
        result_summary: None,
        error: None,
    };
    fs::write(
        &restart_session,
        format!(
            "{}\n{}\n",
            serde_json::to_string(&SessionRecord::Header(hdr)).unwrap(),
            serde_json::to_string(&SessionRecord::Job { job: running_job }).unwrap(),
        ),
    )
    .unwrap();
    let loaded = load_session(&restart_session).unwrap();
    assert_eq!(loaded.jobs.len(), 1);
    assert_eq!(loaded.jobs[0].state, JobState::Interrupted);

    let mut restarted = Harness::new(HarnessConfig {
        cwd: tmp.path.clone(),
        agent_dir: Some(agent_dir),
        selected_tools: vec!["read".into()], // write revoked!
        include_default_skills: false,
        custom_agent_paths: vec![worker_path],
        session_path: Some(restart_session),
        background_agents: true,
        ..Default::default()
    })
    .unwrap();
    assert_eq!(
        restarted.background_job_records()[0].state,
        JobState::Interrupted
    );
    let (rurl, _rrx) = start_mock_openai_server(vec![
        vec![json!({"choices":[{"delta":{"tool_calls":[{"index":0,"id":"rs1","type":"function","function":{"name":"delegate_agent","arguments":"{\"agent\":\"worker\",\"task\":\"RESUME_CHECK\",\"job_id\":\"job-restart-1\"}"}}]},"finish_reason":"tool_calls"}],"usage":{"prompt_tokens":10,"completion_tokens":5,"total_tokens":15}})],
        vec![json!({"choices":[{"delta":{"content":"resumed"},"finish_reason":"stop"}],"usage":{"prompt_tokens":10,"completion_tokens":5,"total_tokens":15}})],
        vec![json!({"choices":[{"delta":{"content":"done"},"finish_reason":"stop"}],"usage":{"prompt_tokens":10,"completion_tokens":5,"total_tokens":15}})],
    ])
    .await;
    let mut rcfg = OpenAiCompatibleConfig::new(rurl, "mock-bg");
    rcfg.max_retries = 0;
    let mut rprov = OpenAiCompatibleProvider::new(rcfg);
    restarted
        .prompt("resume job", &mut rprov, None, CancellationToken::new())
        .await
        .unwrap();
    let resumed_job = restarted
        .background_job_records()
        .into_iter()
        .find(|j| j.id == "job-restart-1")
        .unwrap();
    assert_eq!(resumed_job.state, JobState::Completed);
    assert!(resumed_job.granted_tools.contains("read"));
    assert!(!resumed_job.granted_tools.contains("write"), "revoked write must not survive resume");

    wait_gate.notify_waiters();
    server_task.abort();

    assert_eq!(parent_reads_while_blocked, 1);
    assert_eq!(remembered, "42");
    assert_eq!((completion_deliveries, active_after_cancel), (1, 0));
}

#[tokio::test]
async fn child_scope_after_resume() {
    use rust_lightweight_agent::agent::jobs::{JobRecord, JobState};
    use rust_lightweight_agent::session::{SessionHeader, SessionRecord};
    use std::collections::BTreeSet;

    let tmp = TempDir::new("child-empty-grants-resume");
    let agents_dir = tmp.path.join(".agents/agents");
    fs::create_dir_all(&agents_dir).unwrap();
    let agent_path = agents_dir.join("worker.md");
    fs::write(
        &agent_path,
        "---\nname: worker\ndescription: Resume worker\ntools: read\nread-only: true\n---\nRead the workspace.",
    )
    .unwrap();

    let session_path = tmp.path.join("empty-grants.jsonl");
    let header = SessionHeader {
        version: 1,
        cwd: tmp.path.clone(),
        model_id: "mock".into(),
        provider: "openai-compatible".into(),
        thinking_level: "off".into(),
        revision: 0,
        turn_sequence: 0,
    };
    let job = JobRecord {
        id: "job-empty-grants".into(),
        owner_session_id: "empty-grants.jsonl".into(),
        agent_name: "worker".into(),
        state: JobState::Interrupted,
        granted_tools: BTreeSet::new(),
        messages: Vec::new(),
        completion_delivered: false,
        result_summary: None,
        error: None,
    };
    fs::write(
        &session_path,
        format!(
            "{}\n{}\n",
            serde_json::to_string(&SessionRecord::Header(header)).unwrap(),
            serde_json::to_string(&SessionRecord::Job { job }).unwrap(),
        ),
    )
    .unwrap();

    let (url, requests) = start_mock_openai_server(vec![
        vec![json!({"choices":[{"delta":{"tool_calls":[{"index":0,"id":"resume-empty","type":"function","function":{"name":"delegate_agent","arguments":"{\"agent\":\"worker\",\"task\":\"resume\",\"job_id\":\"job-empty-grants\"}"}}]},"finish_reason":"tool_calls"}],"usage":{"prompt_tokens":10,"completion_tokens":5,"total_tokens":15}})],
        vec![json!({"choices":[{"delta":{"content":"resume denied safely"},"finish_reason":"stop"}],"usage":{"prompt_tokens":10,"completion_tokens":5,"total_tokens":15}})],
    ])
    .await;
    let mut harness = Harness::new(HarnessConfig {
        cwd: tmp.path.clone(),
        selected_tools: vec!["read".into()],
        include_default_skills: false,
        custom_agent_paths: vec![agent_path],
        session_path: Some(session_path),
        ..Default::default()
    })
    .unwrap();
    let mut provider = OpenAiCompatibleProvider::new(OpenAiCompatibleConfig::new(url, "mock"));
    harness
        .prompt("resume with current policy", &mut provider, None, CancellationToken::new())
        .await
        .unwrap();

    let recorded = requests.await.unwrap();
    assert_eq!(recorded.len(), 2, "only the parent's two requests may reach the provider");
}

#[tokio::test]
async fn parent_child_mutation_and_cancel() {
    use std::sync::atomic::{AtomicBool, AtomicUsize};
    use tokio::sync::Notify;

    let jobs = JobManager::new("shared-workspace".into());
    let active = std::sync::Arc::new(AtomicUsize::new(0));
    let peak = std::sync::Arc::new(AtomicUsize::new(0));
    let mutations = std::sync::Arc::new(AtomicUsize::new(0));
    let reads = std::sync::Arc::new(AtomicUsize::new(0));
    let enter = std::sync::Arc::new(Notify::new());
    let release = std::sync::Arc::new(Notify::new());

    let parent_jobs = jobs.clone();
    let parent_active = active.clone();
    let parent_peak = peak.clone();
    let parent_mutations = mutations.clone();
    let parent_enter = enter.clone();
    let parent_release = release.clone();
    let parent = tokio::spawn(async move {
        let lock = parent_jobs.workspace_write_lock();
        let _guard = lock.lock().await;
        let now = parent_active.fetch_add(1, Ordering::SeqCst) + 1;
        parent_peak.fetch_max(now, Ordering::SeqCst);
        parent_mutations.fetch_add(1, Ordering::SeqCst);
        parent_enter.notify_one();
        parent_release.notified().await;
        parent_active.fetch_sub(1, Ordering::SeqCst);
    });
    enter.notified().await;

    // Independent reads do not take the mutation lock and can overlap one another and
    // the currently held parent mutation.
    let read_gate = std::sync::Arc::new(tokio::sync::Barrier::new(3));
    let read_a = {
        let gate = read_gate.clone();
        let reads = reads.clone();
        tokio::spawn(async move {
            gate.wait().await;
            reads.fetch_add(1, Ordering::SeqCst);
        })
    };
    let read_b = {
        let gate = read_gate.clone();
        let reads = reads.clone();
        tokio::spawn(async move {
            gate.wait().await;
            reads.fetch_add(1, Ordering::SeqCst);
        })
    };
    read_gate.wait().await;
    read_a.await.unwrap();
    read_b.await.unwrap();

    // Two child mutations queue behind the parent on the same JobManager lock.
    let child_a = {
        let jobs = jobs.clone();
        let active = active.clone();
        let peak = peak.clone();
        let mutations = mutations.clone();
        tokio::spawn(async move {
            let lock = jobs.workspace_write_lock();
            let _guard = lock.lock().await;
            let now = active.fetch_add(1, Ordering::SeqCst) + 1;
            peak.fetch_max(now, Ordering::SeqCst);
            mutations.fetch_add(1, Ordering::SeqCst);
            active.fetch_sub(1, Ordering::SeqCst);
        })
    };
    let child_b = {
        let jobs = jobs.clone();
        let active = active.clone();
        let peak = peak.clone();
        let mutations = mutations.clone();
        tokio::spawn(async move {
            let lock = jobs.workspace_write_lock();
            let _guard = lock.lock().await;
            let now = active.fetch_add(1, Ordering::SeqCst) + 1;
            peak.fetch_max(now, Ordering::SeqCst);
            mutations.fetch_add(1, Ordering::SeqCst);
            active.fetch_sub(1, Ordering::SeqCst);
        })
    };

    let cancelled_write = std::sync::Arc::new(AtomicBool::new(false));
    let queued = std::sync::Arc::new(Notify::new());
    let cancel = CancellationToken::new();
    let waiting_write = {
        let jobs = jobs.clone();
        let cancel = cancel.clone();
        let cancelled_write = cancelled_write.clone();
        let queued = queued.clone();
        tokio::spawn(async move {
            let lock = jobs.workspace_write_lock();
            queued.notify_one();
            let guard = tokio::select! {
                biased;
                _ = cancel.cancelled() => return,
                guard = lock.lock() => guard,
            };
            let _guard = guard;
            if cancel.is_cancelled() {
                return;
            }
            cancelled_write.store(true, Ordering::SeqCst);
        })
    };
    queued.notified().await;
    cancel.cancel();
    waiting_write.await.unwrap();
    release.notify_one();
    parent.await.unwrap();
    child_a.await.unwrap();
    child_b.await.unwrap();

    assert_eq!(peak.load(Ordering::SeqCst), 1);
    assert_eq!(reads.load(Ordering::SeqCst), 2);
    assert_eq!(mutations.load(Ordering::SeqCst), 3);
    assert!(!cancelled_write.load(Ordering::SeqCst));
}

#[test]
fn kill_after_result_before_ack() {
    use rust_lightweight_agent::session::{ToolJournalKey, ack_tool_result_atomic, load_session};
    use std::process::Stdio;
    use std::thread;
    use std::time::{Duration, Instant};

    if let (Ok(session_path), Ok(marker_path)) = (
        std::env::var("RLA_RESULT_SESSION"),
        std::env::var("RLA_RESULT_MARKER"),
    ) {
        use rust_lightweight_agent::session::{
            Recovery, canonical_args_sha256, record_tool_intent_atomic, record_tool_result_atomic,
        };
        let args = json!({"path": "output.txt", "content": "once"});
        let key = ToolJournalKey {
            session_id: "crash-session".into(),
            turn_id: "turn-1".into(),
            call_id: "write-once".into(),
            args_sha256: canonical_args_sha256(&args),
        };
        assert_eq!(
            record_tool_intent_atomic(std::path::Path::new(&session_path), &key, "write").unwrap(),
            Recovery::Dispatch
        );
        record_tool_result_atomic(
            std::path::Path::new(&session_path),
            &key,
            "write",
            Some(json!({"bytes": "once"})),
            false,
        )
        .unwrap();
        std::fs::write(marker_path, b"persisted").unwrap();
        loop {
            thread::sleep(Duration::from_secs(60));
        }
    }

    let tmp = TempDir::new("result-before-ack-crash");
    let session_path = tmp.path.join("session.jsonl");
    let result_marker = tmp.path.join("result-persisted.marker");
    let mut child = std::process::Command::new(std::env::current_exe().unwrap())
        .arg("--exact")
        .arg("kill_after_result_before_ack")
        .arg("--nocapture")
        .env("RLA_RESULT_SESSION", &session_path)
        .env("RLA_RESULT_MARKER", &result_marker)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();

    let deadline = Instant::now() + Duration::from_secs(5);
    while !result_marker.exists() && Instant::now() < deadline {
        if let Some(status) = child.try_wait().unwrap() {
            panic!("result helper exited before durable marker: {status}");
        }
        thread::sleep(Duration::from_millis(10));
    }
    if !result_marker.exists() {
        let _ = child.kill();
        let _ = child.wait();
        panic!("tool result was not persisted before crash");
    }
    child.kill().unwrap();
    let _ = child.wait();

    let loaded = load_session(&session_path).unwrap();
    let entry = loaded
        .journal
        .entries
        .iter()
        .find(|entry| entry.call_id == "write-once")
        .expect("durable result journal entry");
    assert!(entry.intent_recorded);
    assert!(entry.result_recorded);
    assert!(!entry.acked, "ack must not precede the simulated crash");
    assert_eq!(entry.result, Some(json!({"bytes": "once"})));
    assert_eq!(
        loaded.journal.recovery_for("crash-session", "turn-1", "write-once", &entry.args_sha256).unwrap().0,
        rust_lightweight_agent::session::Recovery::Reuse
    );

    let key = ToolJournalKey {
        session_id: entry.session_id.clone(),
        turn_id: entry.turn_id.clone(),
        call_id: entry.call_id.clone(),
        args_sha256: entry.args_sha256.clone(),
    };
    ack_tool_result_atomic(&session_path, &key).unwrap();
    let recovered = load_session(&session_path).unwrap();
    assert!(recovered.journal.entries.iter().find(|entry| entry.call_id == "write-once").unwrap().acked);
}
