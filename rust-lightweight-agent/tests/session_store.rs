use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use rust_lightweight_agent::agent::types::{Block, Message, StopReason, ToolCall, UserContent};
use rust_lightweight_agent::session::{
    SessionHeader, SessionRecord, compact_messages, estimate_context_tokens,
    estimate_messages_tokens, format_messages_for_summarizer, load_session, save_session,
    save_session_with_temp,
};
use rust_lightweight_agent::tools::plan::CodingPlanState;

struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new(prefix: &str) -> Self {
        static SERIAL: AtomicU64 = AtomicU64::new(0);
        let path = std::env::temp_dir().join(format!(
            "session-store-{prefix}-{}-{}",
            std::process::id(),
            SERIAL.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).unwrap();
        Self { path }
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

fn header() -> SessionHeader {
    SessionHeader {
        version: 1,
        cwd: PathBuf::from("/work"),
        model_id: "m".into(),
        provider: "p".into(),
        thinking_level: "off".into(),
    }
}

fn messages(n: usize) -> Vec<Message> {
    (0..n)
        .map(|i| Message::User {
            content: UserContent::Text(format!("msg {i}")),
            metadata: Default::default(),
        })
        .collect()
}

fn message_line(msg: &Message) -> String {
    serde_json::to_string(&SessionRecord::Message {
        message: msg.clone(),
    })
    .unwrap()
}

#[test]
fn save_session_replaces_atomically_without_temp_leftovers() {
    let dir = TempDir::new("replace");
    let file = dir.path.join("s.jsonl");
    save_session(&file, &header(), &messages(2), &CodingPlanState::default()).unwrap();
    save_session(&file, &header(), &messages(3), &CodingPlanState::default()).unwrap();

    let loaded = load_session(&file).unwrap();
    assert_eq!(loaded.messages.len(), 3);
    let entries: Vec<_> = fs::read_dir(&dir.path).unwrap().collect();
    assert_eq!(entries.len(), 1, "temp file left behind: {entries:?}");
}

#[test]
fn load_session_tolerates_truncated_last_line() {
    let dir = TempDir::new("truncated");
    let file = dir.path.join("s.jsonl");
    save_session(&file, &header(), &messages(1), &CodingPlanState::default()).unwrap();
    let mut raw = fs::read_to_string(&file).unwrap();
    raw.push_str(r#"{"recordType":"message","mess"#);
    fs::write(&file, raw).unwrap();

    let loaded = load_session(&file).expect("truncated final line must be tolerated");
    assert_eq!(loaded.messages.len(), 1);
    assert!(loaded.header.is_some());
}

#[test]
fn load_session_rejects_corrupt_middle_line() {
    let dir = TempDir::new("corrupt");
    let file = dir.path.join("s.jsonl");
    let hdr = serde_json::to_string(&SessionRecord::Header(header())).unwrap();
    let msgs = messages(1);
    let raw = format!("{hdr}\ngarbage\n{}\n", message_line(&msgs[0]));
    fs::write(&file, raw).unwrap();

    let err = load_session(&file).expect_err("corrupt middle line must be rejected");
    assert!(err.contains("line 2"), "unexpected error: {err}");
}

#[test]
fn failed_save_keeps_previous_file() {
    let dir = TempDir::new("failed");
    let file = dir.path.join("s.jsonl");
    save_session(&file, &header(), &messages(2), &CodingPlanState::default()).unwrap();

    // Force the temp write to fail: the temp path is an existing directory.
    let blocked_tmp = dir.path.join("blocked.tmp");
    fs::create_dir(&blocked_tmp).unwrap();
    let result = save_session_with_temp(
        &file,
        &blocked_tmp,
        &header(),
        &messages(5),
        &CodingPlanState::default(),
    );
    assert!(result.is_err(), "save into a blocked temp path must fail");

    let loaded = load_session(&file).unwrap();
    assert_eq!(loaded.messages.len(), 2, "previous session must survive");
}

#[test]
fn load_session_rejects_corrupt_last_line_with_newline() {
    let dir = TempDir::new("corrupt-last");
    let file = dir.path.join("s.jsonl");
    let hdr = serde_json::to_string(&SessionRecord::Header(header())).unwrap();
    fs::write(&file, format!("{hdr}\n{{\"recordType\":\"mess\n")).unwrap();
    assert!(load_session(&file).is_err());
}

#[test]
fn load_session_accepts_crlf() {
    let dir = TempDir::new("crlf");
    let file = dir.path.join("s.jsonl");
    let hdr = serde_json::to_string(&SessionRecord::Header(header())).unwrap();
    let msgs = messages(2);
    let raw = format!(
        "{hdr}\r\n{}\r\n{}\r\n",
        message_line(&msgs[0]),
        message_line(&msgs[1])
    );
    fs::write(&file, raw).unwrap();
    assert_eq!(load_session(&file).unwrap().messages.len(), 2);
}

#[test]
fn load_session_partial_header_only_no_panic() {
    let dir = TempDir::new("partial-header");
    let file = dir.path.join("s.jsonl");
    fs::write(&file, r#"{"recordType":"hea"#).unwrap();
    // The partial final line (no newline) is skipped, so this loads as an empty session.
    let loaded = load_session(&file).expect("partial last line is tolerated");
    assert!(loaded.header.is_none());
    assert!(loaded.messages.is_empty());
}

#[cfg(unix)]
#[test]
fn save_session_refuses_existing_temp_path_link() {
    let dir = TempDir::new("symlink");
    let file = dir.path.join("s.jsonl");
    let outside = dir.path.join("outside.txt");
    fs::write(&outside, "original").unwrap();
    let tmp = dir.path.join("planted.tmp");
    std::os::unix::fs::symlink(&outside, &tmp).unwrap();

    let result = save_session_with_temp(
        &file,
        &tmp,
        &header(),
        &messages(1),
        &CodingPlanState::default(),
    );
    assert!(result.is_err());
    assert_eq!(fs::read_to_string(&outside).unwrap(), "original");
    assert!(fs::symlink_metadata(&tmp).unwrap().file_type().is_symlink());
    assert!(!file.exists());
}

#[cfg(unix)]
#[test]
fn saved_session_file_is_owner_only() {
    use std::os::unix::fs::PermissionsExt;
    let dir = TempDir::new("mode");
    let file = dir.path.join("s.jsonl");
    save_session(&file, &header(), &messages(1), &CodingPlanState::default()).unwrap();
    let mode = fs::metadata(&file).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode, 0o600);
}

fn user_msg(text: &str) -> Message {
    Message::User {
        content: UserContent::Text(text.to_owned()),
        metadata: Default::default(),
    }
}

fn read_call(path: &str, text: Option<&str>) -> Message {
    let mut content = Vec::new();
    if let Some(t) = text {
        content.push(Block::Text {
            text: t.to_owned(),
            metadata: Default::default(),
        });
    }
    let mut arguments = serde_json::Map::new();
    arguments.insert("path".into(), serde_json::Value::String(path.to_owned()));
    content.push(Block::ToolCall(ToolCall {
        id: format!("call-{path}"),
        name: "read".into(),
        arguments,
        metadata: Default::default(),
    }));
    Message::Assistant {
        content,
        stop_reason: StopReason::ToolUse,
        metadata: Default::default(),
    }
}

fn tool_result(path: &str, body: &str) -> Message {
    Message::ToolResult {
        tool_call_id: format!("call-{path}"),
        tool_name: "read".into(),
        content: vec![Block::Text {
            text: body.to_owned(),
            metadata: Default::default(),
        }],
        is_error: false,
        metadata: Default::default(),
    }
}

fn system_msg() -> Message {
    Message::System {
        content: UserContent::Text("system".into()),
        metadata: Default::default(),
    }
}

fn summary_text(messages: &[Message]) -> String {
    messages
        .iter()
        .find_map(|m| match m {
            Message::User {
                content: UserContent::Text(t),
                ..
            } if t.starts_with("<compaction_summary") => Some(t.clone()),
            _ => None,
        })
        .expect("a compaction summary message")
}

#[test]
fn compaction_carries_previous_summary_whole() {
    let task = format!("TASK line1\nTASK line2 {}", "t".repeat(600));
    let big = "r".repeat(2_000);
    let mut messages = vec![system_msg(), user_msg(&task)];
    for i in 0..6 {
        let path = format!("f_{i}.rs");
        messages.push(read_call(&path, None));
        messages.push(tool_result(&path, &big));
    }

    compact_messages(&mut messages, &CodingPlanState::default(), 500, None);
    let first = summary_text(&messages);
    assert!(first.contains("Original request:"), "{first}");
    assert!(first.contains("TASK line2"), "{first}");

    for i in 6..12 {
        let path = format!("f_{i}.rs");
        messages.push(read_call(&path, None));
        messages.push(tool_result(&path, &big));
    }
    compact_messages(&mut messages, &CodingPlanState::default(), 500, None);

    let second = summary_text(&messages);
    assert!(second.contains("Earlier summary:"), "{second}");
    assert!(second.contains("TASK line2"), "{second}");
    assert!(second.contains("Files touched/inspected:"), "{second}");
    assert_eq!(second.matches("Original request:").count(), 1, "{second}");
    assert_eq!(second.matches("<compaction_summary").count(), 1, "{second}");
}

#[test]
fn compaction_keeps_recent_assistant_notes() {
    let mut messages = vec![system_msg(), user_msg("the task")];
    for i in 1..=5 {
        let path = format!("n_{i}.rs");
        let note = if i == 5 {
            format!("note {i} {}", "y".repeat(2_000))
        } else {
            format!("note {i}")
        };
        messages.push(read_call(&path, Some(&note)));
        messages.push(tool_result(&path, "ok"));
    }
    messages.push(user_msg("next question"));

    compact_messages(&mut messages, &CodingPlanState::default(), 0, None);
    let summary = summary_text(&messages);
    assert!(summary.contains("Recent assistant notes:"), "{summary}");
    assert!(summary.contains("note 3"), "{summary}");
    assert!(summary.contains("note 4"), "{summary}");
    assert!(summary.contains("note 5"), "{summary}");
    assert!(!summary.contains("note 1"), "{summary}");
    let note5 = summary
        .lines()
        .find(|l| l.starts_with("- note 5"))
        .expect("note 5 line");
    assert!(note5.ends_with("..."), "{note5}");
    assert!(
        note5.chars().count() <= "- ".len() + 500 + "...".len(),
        "{note5}"
    );
}

#[test]
fn llm_summarizer_input_keeps_long_user_text() {
    let long = "z".repeat(1_500);
    let rendered =
        format_messages_for_summarizer(&[user_msg(&long)], &CodingPlanState::default(), None);
    assert!(rendered.contains(&long));
}

#[test]
fn context_estimate_ignores_system_metadata() {
    let mut metadata = serde_json::Map::new();
    metadata.insert(
        "sections".into(),
        serde_json::json!([{ "text": "x".repeat(4000) }]),
    );
    metadata.insert(
        "toolsAdded".into(),
        serde_json::json!([{ "name": "a", "d": "y".repeat(500) }, { "name": "b" }, { "name": "c" }]),
    );
    let sys = Message::System {
        content: UserContent::Text("x".repeat(4000)),
        metadata,
    };
    assert_eq!(estimate_context_tokens(std::slice::from_ref(&sys)), 1000);
    // Documents the old double count.
    assert!(estimate_messages_tokens(std::slice::from_ref(&sys)) > 2000);
}
