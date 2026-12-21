use std::collections::BTreeSet;
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use rust_lightweight_agent::agent::types::{Block, Message, StopReason, ToolCall, UserContent};
use rust_lightweight_agent::session::{
    Recovery, SessionHeader, SessionJournal, SessionLock, SessionRecord, ToolJournalKey, ack_inbox_atomic,
    backup_path_for, canonical_args_sha256, compact_messages, drain_unacked_inbox_for_replay,
    estimate_context_tokens, estimate_messages_tokens, format_messages_for_summarizer,
    load_session, record_inbox_atomic, record_tool_intent_atomic, record_tool_result_atomic,
    recovery, save_session, save_session_full, save_session_with_jobs_cas, save_session_with_temp,
    select_compaction_split,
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
        revision: 0,
        turn_sequence: 0,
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

#[test]
fn restart_after_append() {
    let dir = TempDir::new("restart-after-append");
    let session_file = dir.path.join("s.jsonl");
    let side_effect_file = dir.path.join("effect.txt");

    // Seed a legacy v1 session checkpoint on disk.
    save_session(
        &session_file,
        &header(),
        &messages(2),
        &CodingPlanState::default(),
    )
    .unwrap();
    let legacy_bytes = fs::read(&session_file).unwrap();
    let bak_path = backup_path_for(&session_file);
    assert!(!bak_path.exists(), "legacy save must not create .bak");

    // Pure recovery decision table.
    assert_eq!(recovery(false, false), Recovery::Dispatch);
    assert_eq!(recovery(false, true), Recovery::Reuse);
    assert_eq!(recovery(true, true), Recovery::Reuse);
    assert_eq!(recovery(true, false), Recovery::Reconcile);

    // Process-safe exclusive lock: only one concurrent owner succeeds.
    let lock1 = SessionLock::acquire(&session_file).expect("first lock should succeed");
    let lock2 = SessionLock::acquire(&session_file);
    let concurrent_owners = usize::from(true) + usize::from(lock2.is_ok());
    assert_eq!(concurrent_owners, 1);
    drop(lock1);

    // First new-format write to a legacy v1 session creates a one-time .bak backup.
    let args = serde_json::json!({ "path": "effect.txt", "content": "once" });
    let args_reordered = serde_json::json!({ "content": "once", "path": "effect.txt" });
    let sha = canonical_args_sha256(&args);
    assert_eq!(sha, canonical_args_sha256(&args_reordered));

    let key = ToolJournalKey {
        session_id: "sess-1".into(),
        turn_id: "turn-0".into(),
        call_id: "call-1".into(),
        args_sha256: sha.clone(),
    };

    // 1. Persist intent BEFORE dispatch -> execute side effect once -> simulate crash before result.
    assert_eq!(
        record_tool_intent_atomic(&session_file, &key, "write").unwrap(),
        Recovery::Dispatch
    );
    assert!(bak_path.exists(), "legacy .bak backup must be written before upgrade");
    assert_eq!(fs::read(&bak_path).unwrap(), legacy_bytes);
    fs::write(&side_effect_file, b"once").unwrap();

    // Restart: intent=true, result=false -> Recovery::Reconcile, zero automatic redispatches.
    let loaded_mid = load_session(&session_file).unwrap();
    assert_eq!(loaded_mid.messages.len(), 2);
    let (action_mid, _) = loaded_mid
        .journal
        .recovery_for("sess-1", "turn-0", "call-1", &sha)
        .unwrap();
    let mut automatic_redispatches = 0usize;
    if action_mid == Recovery::Dispatch {
        automatic_redispatches += 1;
        fs::write(&side_effect_file, b"twice").unwrap();
    }
    assert_eq!(action_mid, Recovery::Reconcile);
    assert_eq!(loaded_mid.journal.uncertain_intents().len(), 1);
    assert_eq!(automatic_redispatches, 0);
    let file_bytes = fs::read(&side_effect_file).unwrap();
    assert_eq!(file_bytes, b"once");

    // 2. Record result atomically, then restart -> Recovery::Reuse without redispatch.
    let stored_result = serde_json::json!({ "ok": true, "written": 4 });
    record_tool_result_atomic(
        &session_file,
        &key,
        "write",
        Some(stored_result.clone()),
        false,
    )
    .unwrap();
    let loaded_done = load_session(&session_file).unwrap();
    let (action_done, entry_done) = loaded_done
        .journal
        .recovery_for("sess-1", "turn-0", "call-1", &sha)
        .unwrap();
    assert_eq!(action_done, Recovery::Reuse);
    assert_eq!(
        entry_done.unwrap().result.as_ref(),
        Some(&stored_result)
    );
    let file_bytes = fs::read(&side_effect_file).unwrap();
    assert_eq!(file_bytes, b"once");

    // 3. Conflicting call_id with different args_sha256 MUST be rejected.
    let conflict_key = ToolJournalKey {
        session_id: "sess-1".into(),
        turn_id: "turn-0".into(),
        call_id: "call-1".into(),
        args_sha256: canonical_args_sha256(&serde_json::json!({ "path": "effect.txt", "content": "evil" })),
    };
    assert!(
        record_tool_intent_atomic(&session_file, &conflict_key, "write").is_err(),
        "conflicting call_id with different args_sha256 must fail"
    );

    // 4. Durable inbox: unacked ID replayed exactly once, acked ID skipped.
    assert!(record_inbox_atomic(&session_file, "cmd-acked", Some(serde_json::json!({"n": 1}))).unwrap());
    assert!(ack_inbox_atomic(&session_file, "cmd-acked").unwrap());
    assert!(record_inbox_atomic(&session_file, "cmd-unacked", Some(serde_json::json!({"n": 2}))).unwrap());
    // Duplicate inbound record is ignored.
    assert!(!record_inbox_atomic(&session_file, "cmd-unacked", Some(serde_json::json!({"n": 2}))).unwrap());

    let mut reloaded_inbox = load_session(&session_file).unwrap().inbox;
    let mut replayed = BTreeSet::new();
    let first_pass: Vec<String> = drain_unacked_inbox_for_replay(&mut reloaded_inbox, &mut replayed)
        .into_iter()
        .map(|e| e.id)
        .collect();
    assert_eq!(first_pass, vec!["cmd-unacked".to_owned()]);
    let second_pass = drain_unacked_inbox_for_replay(&mut reloaded_inbox, &mut replayed);
    assert!(second_pass.is_empty(), "unacked inbox ID must only replay once");

    // Backup file remains the original legacy v1 snapshot even after additional writes.
    let loaded_latest = load_session(&session_file).unwrap();
    save_session_full(
        &session_file,
        &header(),
        &loaded_latest.messages,
        &loaded_latest.plan,
        &loaded_latest.journal,
        &loaded_latest.inbox,
    )
    .unwrap();
    assert_eq!(fs::read(&bak_path).unwrap(), legacy_bytes);

    // 5. Compaction preserves open tool_call + tool_result pairs even with interleaved messages.
    let batch_call = Message::Assistant {
        content: vec![
            Block::ToolCall(ToolCall {
                id: "tc-1".into(),
                name: "read".into(),
                arguments: serde_json::Map::new(),
                metadata: Default::default(),
            }),
            Block::ToolCall(ToolCall {
                id: "tc-2".into(),
                name: "read".into(),
                arguments: serde_json::Map::new(),
                metadata: Default::default(),
            }),
        ],
        stop_reason: StopReason::ToolUse,
        metadata: Default::default(),
    };
    let tr1 = Message::ToolResult {
        tool_call_id: "tc-1".into(),
        tool_name: "read".into(),
        content: vec![Block::Text {
            text: "r1".into(),
            metadata: Default::default(),
        }],
        is_error: false,
        metadata: Default::default(),
    };
    let interleaved = user_msg("interleaved note inside open tool batch");
    let tr2 = Message::ToolResult {
        tool_call_id: "tc-2".into(),
        tool_name: "read".into(),
        content: vec![Block::Text {
            text: "r2".into(),
            metadata: Default::default(),
        }],
        is_error: false,
        metadata: Default::default(),
    };
    let msgs = vec![
        system_msg(),
        user_msg("task"),
        batch_call,
        tr1,
        interleaved,
        tr2,
    ];
    let split = select_compaction_split(&msgs, 1);
    if let Some((_, cut_idx)) = split {
        assert!(
            cut_idx <= 2,
            "compaction must not split open tool batch at interleaved index {cut_idx}"
        );
    }

    // Re-assert exact required invariants at end of test.
    assert_eq!(file_bytes, b"once");
    assert_eq!(automatic_redispatches, 0);
    assert_eq!(concurrent_owners, 1);
}

#[test]
fn stale_writer_and_turn_identity() {
    let dir = TempDir::new("stale-writer-turn-identity");
    let session_file = dir.path.join("session.jsonl");
    save_session(&session_file, &header(), &messages(1), &CodingPlanState::default()).unwrap();

    let initial = load_session(&session_file).unwrap();
    let initial_header = initial.header.clone().unwrap();
    let mut journal = SessionJournal::default();
    assert_eq!(journal.allocate_turn_id().unwrap(), "turn-1");
    let lock = SessionLock::acquire(&session_file).unwrap();
    let revision = save_session_with_jobs_cas(
        &lock,
        &session_file,
        initial_header.revision,
        &initial_header,
        &messages(2),
        &initial.plan,
        &journal,
        &initial.inbox,
        &initial.jobs,
    )
    .unwrap();
    assert_eq!(revision, 1);
    let latest = load_session(&session_file).unwrap();
    assert_eq!(latest.header.as_ref().unwrap().turn_sequence, 1);
    let mut resumed_journal = latest.journal.clone();
    assert_eq!(resumed_journal.allocate_turn_id().unwrap(), "turn-2");
    let latest_header = latest.header.clone().unwrap();
    let revision = save_session_with_jobs_cas(
        &lock,
        &session_file,
        latest_header.revision,
        &latest_header,
        &messages(3),
        &latest.plan,
        &resumed_journal,
        &latest.inbox,
        &latest.jobs,
    )
    .unwrap();
    assert_eq!(revision, 2);
    assert!(
        save_session_with_jobs_cas(
            &lock,
            &session_file,
            initial_header.revision,
            &initial_header,
            &messages(4),
            &initial.plan,
            &initial.journal,
            &initial.inbox,
            &initial.jobs,
        )
        .is_err(),
        "stale checkpoint revision must be rejected"
    );
    drop(lock);
    assert_eq!(load_session(&session_file).unwrap().messages, messages(3));

    let args = serde_json::json!({"path":"file.txt"});
    let key = ToolJournalKey {
        session_id: "sess".into(),
        turn_id: "turn-2".into(),
        call_id: "call-1".into(),
        args_sha256: canonical_args_sha256(&args),
    };
    let first = record_tool_intent_atomic(&session_file, &key, "write").unwrap();
    assert_eq!(first, Recovery::Dispatch);
    assert!(
        record_tool_intent_atomic(&session_file, &key, "delete").is_err(),
        "a repeated call ID cannot change its operation name"
    );
}

#[test]
fn process_crash_after_append() {
    use std::process::{Command, Stdio};
    use std::thread;
    use std::time::{Duration, Instant};

    if let (Ok(session_path), Ok(effect_path), Ok(marker_path)) = (
        std::env::var("RLA_CRASH_SESSION"),
        std::env::var("RLA_CRASH_EFFECT"),
        std::env::var("RLA_CRASH_MARKER"),
    ) {
        use std::io::Write;
        let args = serde_json::json!({"path": "effect.bin", "content": "once"});
        let key = ToolJournalKey {
            session_id: "crash-session".into(),
            turn_id: "turn-1".into(),
            call_id: "append-once".into(),
            args_sha256: canonical_args_sha256(&args),
        };
        assert_eq!(
            record_tool_intent_atomic(std::path::Path::new(&session_path), &key, "append").unwrap(),
            Recovery::Dispatch
        );
        let mut effect = fs::OpenOptions::new().create(true).append(true).open(effect_path).unwrap();
        effect.write_all(b"once").unwrap();
        effect.sync_all().unwrap();
        fs::write(marker_path, b"durable").unwrap();
        loop {
            thread::sleep(Duration::from_secs(60));
        }
    }

    let dir = TempDir::new("process-crash-after-append");
    let session_file = dir.path.join("session.jsonl");
    let effect_file = dir.path.join("effect.bin");
    let marker_file = dir.path.join("effect-durable.marker");
    save_session(&session_file, &header(), &messages(0), &CodingPlanState::default()).unwrap();

    let mut child = Command::new(std::env::current_exe().unwrap())
        .arg("--exact")
        .arg("process_crash_after_append")
        .arg("--nocapture")
        .env("RLA_CRASH_SESSION", &session_file)
        .env("RLA_CRASH_EFFECT", &effect_file)
        .env("RLA_CRASH_MARKER", &marker_file)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();

    let deadline = Instant::now() + Duration::from_secs(5);
    while !marker_file.exists() && Instant::now() < deadline {
        if let Some(status) = child.try_wait().unwrap() {
            panic!("crash helper exited before durable marker: {status}");
        }
        thread::sleep(Duration::from_millis(10));
    }
    if !marker_file.exists() {
        let _ = child.kill();
        let _ = child.wait();
        panic!("tool never signaled its durable side effect");
    }

    child.kill().unwrap();
    let _ = child.wait();

    let effect_bytes = fs::read(&effect_file).unwrap();
    assert_eq!(effect_bytes, b"once");
    let loaded = load_session(&session_file).unwrap();
    let uncertain = loaded.journal.uncertain_intents();
    assert_eq!(uncertain.len(), 1, "intent must survive process death");
    let key = ToolJournalKey {
        session_id: uncertain[0].session_id.clone(),
        turn_id: uncertain[0].turn_id.clone(),
        call_id: uncertain[0].call_id.clone(),
        args_sha256: uncertain[0].args_sha256.clone(),
    };
    let restart_action = record_tool_intent_atomic(&session_file, &key, "append").unwrap();
    assert_eq!(restart_action, Recovery::Reconcile, "uncertain side effects require explicit reconciliation");
    let automatic_replays = usize::from(restart_action == Recovery::Dispatch);
    let after_restart = load_session(&session_file).unwrap();
    let duplicate_deliveries = after_restart
        .journal.entries
        .iter()
        .filter(|entry| entry.call_id == key.call_id)
        .count()
        .saturating_sub(1);
    assert_eq!((automatic_replays, duplicate_deliveries), (0, 0));
    assert!(after_restart.journal.uncertain_intents().iter().any(|entry| {
        entry.session_id == key.session_id
            && entry.turn_id == key.turn_id
            && entry.call_id == key.call_id
    }));
}

#[test]
fn two_process_writers_preserve_each_acknowledged_record() {
    use std::process::Stdio;
    use std::thread;
    use std::time::{Duration, Instant};

    if let (Ok(session_path), Ok(release_path), Ok(id), Ok(result_path)) = (
        std::env::var("RLA_WRITER_SESSION"),
        std::env::var("RLA_WRITER_RELEASE"),
        std::env::var("RLA_WRITER_ID"),
        std::env::var("RLA_WRITER_RESULT"),
    ) {
        let release_path = std::path::PathBuf::from(release_path);
        let deadline = Instant::now() + Duration::from_secs(5);
        while !release_path.exists() {
            assert!(Instant::now() < deadline, "writer release timed out");
            thread::sleep(Duration::from_millis(5));
        }
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            match record_inbox_atomic(
                std::path::Path::new(&session_path),
                &id,
                Some(serde_json::json!({"writer": id})),
            ) {
                Ok(inserted) => {
                    fs::write(result_path, if inserted { "inserted" } else { "duplicate" }).unwrap();
                    return;
                }
                Err(error) if error.contains("locked by another owner") && Instant::now() < deadline => {
                    thread::sleep(Duration::from_millis(10));
                }
                Err(error) => panic!("writer could not persist record: {error}"),
            }
        }
    }

    let dir = TempDir::new("two-process-writers");
    let session_file = dir.path.join("shared.jsonl");
    let release_file = dir.path.join("release.marker");
    save_session(&session_file, &header(), &messages(0), &CodingPlanState::default()).unwrap();

    let mut children = Vec::new();
    let mut result_files = Vec::new();
    for writer in ["writer-a", "writer-b"] {
        let result_file = dir.path.join(format!("{writer}.result"));
        let child = std::process::Command::new(std::env::current_exe().unwrap())
            .arg("--exact")
            .arg("two_process_writers_preserve_each_acknowledged_record")
            .arg("--nocapture")
            .env("RLA_WRITER_SESSION", &session_file)
            .env("RLA_WRITER_RELEASE", &release_file)
            .env("RLA_WRITER_ID", writer)
            .env("RLA_WRITER_RESULT", &result_file)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        children.push(child);
        result_files.push(result_file);
    }
    fs::write(&release_file, b"go").unwrap();
    for mut child in children {
        let deadline = Instant::now() + Duration::from_secs(5);
        let status = loop {
            if let Some(status) = child.try_wait().unwrap() {
                break status;
            }
            if Instant::now() >= deadline {
                let _ = child.kill();
                let _ = child.wait();
                panic!("writer child did not finish before deadline");
            }
            thread::sleep(Duration::from_millis(10));
        };
        assert!(status.success(), "writer child failed: {status}");
    }
    for result_file in result_files {
        assert_eq!(fs::read_to_string(result_file).unwrap(), "inserted");
    }

    let mut loaded = load_session(&session_file).unwrap();
    assert_eq!(loaded.inbox.entries.len(), 2);
    for id in ["writer-a", "writer-b"] {
        assert_eq!(loaded.inbox.entries.iter().filter(|entry| entry.id == id).count(), 1);
        assert!(ack_inbox_atomic(&session_file, id).unwrap());
    }
    loaded = load_session(&session_file).unwrap();
    assert!(loaded.inbox.entries.iter().all(|entry| entry.acked));
}
