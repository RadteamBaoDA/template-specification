#[allow(dead_code)]
#[path = "support/achl.rs"]
mod achl_support;

use std::fs;
use std::time::Duration;

use serde_json::{Value, json};

const TIMEOUT: Duration = Duration::from_secs(10);

fn tool_names_in_request(req: &Value) -> Vec<String> {
    req["tools"]
        .as_array()
        .map(|arr| {
            arr.iter()
                .filter_map(|t| {
                    t["function"]["name"]
                        .as_str()
                        .or_else(|| t["name"].as_str())
                        .map(str::to_owned)
                })
                .collect()
        })
        .unwrap_or_default()
}

fn tool_schema_bytes(req: &Value) -> usize {
    req.get("tools")
        .map(|v| serde_json::to_vec(v).unwrap_or_default().len())
        .unwrap_or(0)
}

fn extract_assistant_text(events: &[Value]) -> String {
    events
        .iter()
        .rev()
        .find(|e| e["type"] == "event" && e["event"]["type"] == "agent_end")
        .and_then(|e| e["event"]["messages"].as_array())
        .and_then(|msgs| {
            msgs.iter()
                .rev()
                .find(|m| m["role"] == "assistant")
                .and_then(|m| m["content"].as_array())
        })
        .map(|blocks| {
            blocks
                .iter()
                .filter_map(|b| (b["type"] == "text").then(|| b["text"].as_str()).flatten())
                .collect::<Vec<_>>()
                .join("\n")
        })
        .unwrap_or_default()
}

fn count_tool_errors(events: &[Value]) -> usize {
    events
        .iter()
        .filter(|e| {
            e["type"] == "event"
                && e["event"]["type"] == "tool_execution_end"
                && e["event"]["isError"] == Value::Bool(true)
        })
        .count()
}

#[tokio::test]
async fn baseline_visibility() {
    let ws = achl_support::TempDir::new("achl-baseline-ws");
    fs::write(ws.path.join("alpha.txt"), "alpha\n").unwrap();
    fs::write(ws.path.join("beta.txt"), "beta\n").unwrap();

    // Arm 1: default tools
    let default_server = achl_support::spawn_recording_mock_sse_server(vec![
        (
            Duration::ZERO,
            vec![
                json!({"choices":[{"delta":{"tool_calls":[{"index":0,"id":"c1","type":"function","function":{"name":"ls","arguments":"{\"path\":\".\"}"}}]}}]}),
                json!({"choices":[{"delta":{},"finish_reason":"tool_calls"}],"usage":{"prompt_tokens":100,"completion_tokens":12,"total_tokens":112}}),
            ],
        ),
        (
            Duration::ZERO,
            vec![
                json!({"choices":[{"delta":{"content":"listed"}}]}),
                json!({"choices":[{"delta":{},"finish_reason":"stop"}],"usage":{"prompt_tokens":120,"completion_tokens":5,"total_tokens":125}}),
            ],
        ),
    ])
    .await;

    let mut default_fx = achl_support::spawn_agent_fixture_in(
        &ws.path,
        &[],
        &[
            "run",
            "--rpc",
            "--no-mcp",
            "--no-skills",
            "--no-instructions",
            "--api-url",
            &default_server.base_url,
            "--model",
            "mock-baseline",
        ],
    );
    default_fx.send_json(json!({"id":"p1","type":"prompt","message":"List files"}));
    let default_events = default_fx.recv_until_agent_end(TIMEOUT);
    default_fx.send_json(json!({"id":"s1","type":"get_state"}));
    let default_state = default_fx.recv_response("s1", TIMEOUT);
    default_fx.send_json(json!({"id":"b1","type":"get_context_breakdown"}));
    let default_breakdown = default_fx.recv_response("b1", TIMEOUT);
    let _ = default_fx.close_and_wait();

    let default_reqs = default_server.requests();
    assert_eq!(default_reqs.len(), 2);
    let default_first_tools = tool_names_in_request(&default_reqs[0].body);
    assert!(default_first_tools.iter().any(|t| t == "ls"));
    let default_bytes = tool_schema_bytes(&default_reqs[0].body);
    let default_listing = default_events
        .iter()
        .find(|e| {
            e["type"] == "event"
                && e["event"]["type"] == "tool_execution_end"
                && e["event"]["toolName"] == "ls"
        })
        .map(|e| {
            e["event"]["result"]["content"][0]["text"]
                .as_str()
                .unwrap_or("")
                .to_owned()
        })
        .unwrap();
    assert!(default_listing.contains("alpha.txt"));
    assert!(default_listing.contains("beta.txt"));
    assert_eq!(extract_assistant_text(&default_events), "listed");
    assert_eq!(count_tool_errors(&default_events), 0);
    assert!(default_state["data"]["turns"].as_u64().unwrap() >= 2);
    let default_est = default_breakdown["data"]["systemTools"]["tokens"]
        .as_u64()
        .unwrap();

    // Arm 2: --tools read,ls
    let scoped_server = achl_support::spawn_recording_mock_sse_server(vec![
        (
            Duration::ZERO,
            vec![
                json!({"choices":[{"delta":{"tool_calls":[{"index":0,"id":"c1","type":"function","function":{"name":"ls","arguments":"{\"path\":\".\"}"}}]}}]}),
                json!({"choices":[{"delta":{},"finish_reason":"tool_calls"}],"usage":{"prompt_tokens":80,"completion_tokens":12,"total_tokens":92}}),
            ],
        ),
        (
            Duration::ZERO,
            vec![
                json!({"choices":[{"delta":{"content":"listed"}}]}),
                json!({"choices":[{"delta":{},"finish_reason":"stop"}],"usage":{"prompt_tokens":95,"completion_tokens":5,"total_tokens":100}}),
            ],
        ),
    ])
    .await;

    let mut scoped_fx = achl_support::spawn_agent_fixture_in(
        &ws.path,
        &[],
        &[
            "run",
            "--rpc",
            "--no-mcp",
            "--no-skills",
            "--no-instructions",
            "--tools",
            "read,ls",
            "--api-url",
            &scoped_server.base_url,
            "--model",
            "mock-baseline",
        ],
    );
    scoped_fx.send_json(json!({"id":"p2","type":"prompt","message":"List files"}));
    let scoped_events = scoped_fx.recv_until_agent_end(TIMEOUT);
    scoped_fx.send_json(json!({"id":"s2","type":"get_state"}));
    let scoped_state = scoped_fx.recv_response("s2", TIMEOUT);
    scoped_fx.send_json(json!({"id":"b2","type":"get_context_breakdown"}));
    let scoped_breakdown = scoped_fx.recv_response("b2", TIMEOUT);
    let _ = scoped_fx.close_and_wait();

    let scoped_reqs = scoped_server.requests();
    assert_eq!(scoped_reqs.len(), 2);
    let scoped_first_tools = tool_names_in_request(&scoped_reqs[0].body);
    assert!(scoped_first_tools.iter().any(|t| t == "ls"));
    assert!(scoped_first_tools.iter().any(|t| t == "read"));
    let scoped_bytes = tool_schema_bytes(&scoped_reqs[0].body);
    let scoped_listing = scoped_events
        .iter()
        .find(|e| {
            e["type"] == "event"
                && e["event"]["type"] == "tool_execution_end"
                && e["event"]["toolName"] == "ls"
        })
        .map(|e| {
            e["event"]["result"]["content"][0]["text"]
                .as_str()
                .unwrap_or("")
                .to_owned()
        })
        .unwrap();
    assert_eq!(scoped_listing, default_listing);
    assert!(scoped_bytes < default_bytes);
    assert_eq!(count_tool_errors(&scoped_events), 0);
    assert!(scoped_state["data"]["turns"].as_u64().unwrap() >= 2);
    let scoped_est = scoped_breakdown["data"]["systemTools"]["tokens"]
        .as_u64()
        .unwrap();

    // Arm 3: --tools read,ls --defer-tools ls (successful discovery)
    let defer_server = achl_support::spawn_recording_mock_sse_server(vec![
        (
            Duration::ZERO,
            vec![
                json!({"choices":[{"delta":{"tool_calls":[{"index":0,"id":"d1","type":"function","function":{"name":"tool_search","arguments":"{\"query\":\"ls\"}"}}]}}]}),
                json!({"choices":[{"delta":{},"finish_reason":"tool_calls"}],"usage":{"prompt_tokens":70,"completion_tokens":10,"total_tokens":80}}),
            ],
        ),
        (
            Duration::ZERO,
            vec![
                json!({"choices":[{"delta":{"tool_calls":[{"index":0,"id":"d2","type":"function","function":{"name":"ls","arguments":"{\"path\":\".\"}"}}]}}]}),
                json!({"choices":[{"delta":{},"finish_reason":"tool_calls"}],"usage":{"prompt_tokens":90,"completion_tokens":12,"total_tokens":102}}),
            ],
        ),
        (
            Duration::ZERO,
            vec![
                json!({"choices":[{"delta":{"content":"listed"}}]}),
                json!({"choices":[{"delta":{},"finish_reason":"stop"}],"usage":{"prompt_tokens":110,"completion_tokens":5,"total_tokens":115}}),
            ],
        ),
    ])
    .await;

    let mut defer_fx = achl_support::spawn_agent_fixture_in(
        &ws.path,
        &[],
        &[
            "run",
            "--rpc",
            "--no-mcp",
            "--no-skills",
            "--no-instructions",
            "--tools",
            "read,ls",
            "--defer-tools",
            "ls",
            "--api-url",
            &defer_server.base_url,
            "--model",
            "mock-baseline",
        ],
    );
    defer_fx.send_json(json!({"id":"p3","type":"prompt","message":"List files"}));
    let defer_events = defer_fx.recv_until_agent_end(TIMEOUT);
    defer_fx.send_json(json!({"id":"s3","type":"get_state"}));
    let _defer_state = defer_fx.recv_response("s3", TIMEOUT);
    defer_fx.send_json(json!({"id":"b3","type":"get_context_breakdown"}));
    let defer_breakdown = defer_fx.recv_response("b3", TIMEOUT);
    let _ = defer_fx.close_and_wait();

    let defer_reqs = defer_server.requests();
    assert_eq!(defer_reqs.len(), 3);
    let defer_first_tools = tool_names_in_request(&defer_reqs[0].body);
    assert!(!defer_first_tools.iter().any(|t| t == "ls"));
    assert!(defer_first_tools.iter().any(|t| t == "read"));
    assert!(defer_first_tools.iter().any(|t| t == "tool_search"));
    let defer_second_tools = tool_names_in_request(&defer_reqs[1].body);
    assert!(defer_second_tools.iter().any(|t| t == "ls"));
    let defer_bytes = tool_schema_bytes(&defer_reqs[0].body);
    let defer_listing = defer_events
        .iter()
        .find(|e| {
            e["type"] == "event"
                && e["event"]["type"] == "tool_execution_end"
                && e["event"]["toolName"] == "ls"
        })
        .map(|e| {
            e["event"]["result"]["content"][0]["text"]
                .as_str()
                .unwrap_or("")
                .to_owned()
        })
        .unwrap();
    assert_eq!(defer_listing, default_listing);
    assert_eq!(count_tool_errors(&defer_events), 0);
    let defer_est = defer_breakdown["data"]["systemTools"]["tokens"]
        .as_u64()
        .unwrap();

    // Arm 4: unsuccessful discovery
    let miss_server = achl_support::spawn_recording_mock_sse_server(vec![
        (
            Duration::ZERO,
            vec![
                json!({"choices":[{"delta":{"tool_calls":[{"index":0,"id":"m1","type":"function","function":{"name":"tool_search","arguments":"{\"query\":\"nonexistent_xyz\"}"}}]}}]}),
                json!({"choices":[{"delta":{},"finish_reason":"tool_calls"}],"usage":{"prompt_tokens":70,"completion_tokens":10,"total_tokens":80}}),
            ],
        ),
        (
            Duration::ZERO,
            vec![
                json!({"choices":[{"delta":{"content":"not_found"}}]}),
                json!({"choices":[{"delta":{},"finish_reason":"stop"}],"usage":{"prompt_tokens":85,"completion_tokens":5,"total_tokens":90}}),
            ],
        ),
    ])
    .await;

    let mut miss_fx = achl_support::spawn_agent_fixture_in(
        &ws.path,
        &[],
        &[
            "run",
            "--rpc",
            "--no-mcp",
            "--no-skills",
            "--no-instructions",
            "--tools",
            "read,ls",
            "--defer-tools",
            "ls",
            "--api-url",
            &miss_server.base_url,
            "--model",
            "mock-baseline",
        ],
    );
    miss_fx.send_json(json!({"id":"p4","type":"prompt","message":"List files"}));
    let miss_events = miss_fx.recv_until_agent_end(TIMEOUT);
    miss_fx.send_json(json!({"id":"b4","type":"get_context_breakdown"}));
    let miss_breakdown = miss_fx.recv_response("b4", TIMEOUT);
    let _ = miss_fx.close_and_wait();

    let miss_reqs = miss_server.requests();
    assert_eq!(miss_reqs.len(), 2);
    let miss_second_tools = tool_names_in_request(&miss_reqs[1].body);
    assert!(!miss_second_tools.iter().any(|t| t == "ls"));
    let search_text = miss_events
        .iter()
        .find(|e| {
            e["type"] == "event"
                && e["event"]["type"] == "tool_execution_end"
                && e["event"]["toolName"] == "tool_search"
        })
        .map(|e| {
            e["event"]["result"]["content"][0]["text"]
                .as_str()
                .unwrap_or("")
                .to_owned()
        })
        .unwrap();
    assert!(search_text.contains("No deferred tools matched"));
    assert_eq!(extract_assistant_text(&miss_events), "not_found");
    let miss_deferred_count = miss_breakdown["data"]["systemToolsDeferred"]["count"]
        .as_u64()
        .unwrap();
    assert_eq!(miss_deferred_count, 1);

    eprintln!(
        "BASELINE default_bytes={default_bytes} default_tool_tokens={default_est} scoped_bytes={scoped_bytes} scoped_tool_tokens={scoped_est} defer_bytes_req0={defer_bytes} defer_tool_tokens_after={defer_est} miss_deferred={miss_deferred_count}"
    );
}
