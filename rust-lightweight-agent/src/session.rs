//! Context compaction and JSONL session persistence for long-running coding tasks.

use std::collections::BTreeSet;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::agent::types::{Block, Fields, Message, UserContent};
use crate::tools::plan::{CodingPlanState, render_plan_markdown};

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ContextItemDetail {
    pub name: String,
    pub tokens: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ContextCategoryBreakdown {
    pub tokens: u64,
    pub percent: f64,
    pub count: usize,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub items: Vec<ContextItemDetail>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ContextBreakdown {
    pub context_window: u64,
    pub used_tokens: u64,
    pub used_percent: f64,
    pub free_tokens: u64,
    pub free_percent: f64,
    pub autocompact_buffer: u64,
    pub autocompact_buffer_percent: f64,
    pub auto_compaction: bool,
    pub auto_compact_at: u64,
    pub auto_compact_mode: String,
    pub calibrated: bool,
    pub added_since_update: u64,
    pub system_prompt: ContextCategoryBreakdown,
    pub system_tools: ContextCategoryBreakdown,
    pub mcp_tools: ContextCategoryBreakdown,
    pub memory_files: ContextCategoryBreakdown,
    pub skills: ContextCategoryBreakdown,
    pub mcp_instructions: ContextCategoryBreakdown,
    pub custom_agents: ContextCategoryBreakdown,
    pub messages: ContextCategoryBreakdown,
    pub mcp_tools_deferred: ContextCategoryBreakdown,
    pub system_tools_deferred: ContextCategoryBreakdown,
    pub skills_deferred: ContextCategoryBreakdown,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SessionHeader {
    pub version: u32,
    pub cwd: PathBuf,
    pub model_id: String,
    pub provider: String,
    pub thinking_level: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "recordType", rename_all = "snake_case")]
pub enum SessionRecord {
    Header(SessionHeader),
    Message {
        message: Message,
    },
    Plan {
        plan: CodingPlanState,
    },
    Compaction {
        removed_messages: usize,
        summary: String,
    },
}

#[derive(Clone, Debug)]
pub struct LoadedSession {
    pub header: Option<SessionHeader>,
    pub messages: Vec<Message>,
    pub plan: CodingPlanState,
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct CompactionResult {
    pub compacted: bool,
    pub mode: String,
    pub removed_messages: usize,
    pub before_tokens: u64,
    pub after_tokens: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub summary: Option<String>,
}

/// Atomic save (see `write_file_atomic`); never falls back to an in-place write.
pub fn save_session(
    path: &Path,
    header: &SessionHeader,
    messages: &[Message],
    plan: &CodingPlanState,
) -> Result<(), String> {
    let content = prepare_save(path, header, messages, plan)?;
    write_file_atomic(path, content.as_bytes(), None).map_err(|err| save_err(path, err))
}

/// Atomic write to a unique temp file next to `path`. A temp name that already exists
/// (stale file, planted link) is never reused: take the next counter value, up to 16 tries.
/// `perms` (when Some) is applied to the temp file before the rename (unix only; on Windows the
/// read-only bit is deliberately not copied). On any failure the temp file is removed and
/// `path` is untouched.
pub(crate) fn write_file_atomic(
    path: &Path,
    bytes: &[u8],
    perms: Option<fs::Permissions>,
) -> std::io::Result<()> {
    let mut last_err = None;
    for _ in 0..16 {
        match publish(path, &temp_path_for(path), bytes, perms.as_ref()) {
            Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => last_err = Some(err),
            other => return other,
        }
    }
    Err(std::io::Error::new(
        std::io::ErrorKind::AlreadyExists,
        format!(
            "no free temp name after 16 attempts ({})",
            last_err.map(|e| e.to_string()).unwrap_or_default()
        ),
    ))
}

static TEMP_SEQ: AtomicU64 = AtomicU64::new(0);

/// Unique per save within the process: `<file>.tmp-<pid>-<n>` in the same directory.
fn temp_path_for(path: &Path) -> PathBuf {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "session".into());
    let n = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
    path.with_file_name(format!("{name}.tmp-{}-{n}", std::process::id()))
}

fn save_err(path: &Path, err: std::io::Error) -> String {
    format!("Failed to write session {}: {err}", path.display())
}

/// Test seam: like `save_session` but with an explicit temp path, which must not exist.
#[doc(hidden)]
pub fn save_session_with_temp(
    path: &Path,
    tmp_path: &Path,
    header: &SessionHeader,
    messages: &[Message],
    plan: &CodingPlanState,
) -> Result<(), String> {
    let content = prepare_save(path, header, messages, plan)?;
    publish(path, tmp_path, content.as_bytes(), None).map_err(|err| save_err(path, err))
}

fn prepare_save(
    path: &Path,
    header: &SessionHeader,
    messages: &[Message],
    plan: &CodingPlanState,
) -> Result<String, String> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)
            .map_err(|err| format!("Failed to create session dir {}: {err}", parent.display()))?;
    }
    let mut lines = Vec::with_capacity(messages.len() + 2);
    lines.push(
        serde_json::to_string(&SessionRecord::Header(header.clone()))
            .map_err(|e| format!("Failed to serialize session header: {e}"))?,
    );
    for msg in messages {
        lines.push(
            serde_json::to_string(&SessionRecord::Message {
                message: msg.clone(),
            })
            .map_err(|e| format!("Failed to serialize session message: {e}"))?,
        );
    }
    if !plan.items.is_empty() || plan.revision > 0 {
        lines.push(
            serde_json::to_string(&SessionRecord::Plan { plan: plan.clone() })
                .map_err(|e| format!("Failed to serialize session plan: {e}"))?,
        );
    }
    Ok(format!("{}\n", lines.join("\n")))
}

/// Exclusively create `tmp_path` (owner-only on unix), write, fsync, rename over `path`.
/// The temp file is removed on failure only if this call created it.
fn publish(
    path: &Path,
    tmp_path: &Path,
    content: &[u8],
    perms: Option<&fs::Permissions>,
) -> std::io::Result<()> {
    let mut opts = fs::OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    // Open failure means we created nothing: leave whatever sits at tmp_path alone.
    let mut file = opts.open(tmp_path)?;
    #[cfg_attr(not(unix), allow(unused_mut))]
    let mut written = file.write_all(content);
    #[cfg(unix)]
    if let (Ok(()), Some(p)) = (&written, perms) {
        written = file.set_permissions(p.clone());
    }
    #[cfg(not(unix))]
    let _ = perms;
    let written = written.and_then(|()| file.sync_all());
    drop(file);
    if let Err(err) = written.and_then(|()| fs::rename(tmp_path, path)) {
        let _ = fs::remove_file(tmp_path);
        return Err(err);
    }
    #[cfg(unix)]
    if let Some(parent) = path.parent() {
        let dir = if parent.as_os_str().is_empty() {
            Path::new(".")
        } else {
            parent
        };
        // Persist the rename itself; a failure here cannot undo the completed save.
        if let Ok(dir_handle) = fs::File::open(dir) {
            let _ = dir_handle.sync_all();
        }
    }
    Ok(())
}

pub fn load_session(path: &Path) -> Result<LoadedSession, String> {
    let raw = fs::read_to_string(path)
        .map_err(|err| format!("Failed to read session {}: {err}", path.display()))?;
    let mut header = None;
    let mut messages = Vec::new();
    let mut plan = CodingPlanState::default();
    // A crash mid-write can leave a partial final line with no trailing newline.
    let lines: Vec<&str> = raw.lines().collect();
    let last_nonempty = lines.iter().rposition(|l| !l.trim().is_empty());

    for (idx, line) in lines.iter().enumerate() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let rec: SessionRecord = match serde_json::from_str(trimmed) {
            Ok(rec) => rec,
            Err(_) if Some(idx) == last_nonempty && !raw.ends_with('\n') => continue,
            Err(err) => {
                return Err(format!("Invalid session JSONL line {}: {err}", idx + 1));
            }
        };
        match rec {
            SessionRecord::Header(h) => header = Some(h),
            SessionRecord::Message { message } => messages.push(message),
            SessionRecord::Plan { plan: p } => plan = p,
            SessionRecord::Compaction { .. } => {}
        }
    }

    Ok(LoadedSession {
        header,
        messages,
        plan,
    })
}

pub fn estimate_text_tokens(text: &str) -> u64 {
    if text.is_empty() {
        0
    } else {
        (text.len() as u64).div_ceil(4)
    }
}

pub fn estimate_json_tokens(val: &Value) -> u64 {
    let bytes = serde_json::to_vec(val).map(|v| v.len()).unwrap_or(0) as u64;
    if bytes == 0 { 0 } else { bytes.div_ceil(4) }
}

pub fn estimate_message_tokens(msg: &Message) -> u64 {
    let image_count = match msg {
        Message::User {
            content: UserContent::Blocks(blocks),
            ..
        }
        | Message::System {
            content: UserContent::Blocks(blocks),
            ..
        }
        | Message::Assistant {
            content: blocks, ..
        }
        | Message::ToolResult {
            content: blocks, ..
        } => blocks
            .iter()
            .filter(|b| matches!(b, Block::Image { .. }))
            .count() as u64,
        _ => 0,
    };
    if image_count == 0 {
        let bytes = serde_json::to_vec(msg).map(|v| v.len()).unwrap_or(0) as u64;
        return bytes.div_ceil(4).max(1);
    }
    let stripped = match msg {
        Message::User {
            content: UserContent::Blocks(blocks),
            metadata,
        } => Message::User {
            content: UserContent::Blocks(
                blocks
                    .iter()
                    .filter(|b| !matches!(b, Block::Image { .. }))
                    .cloned()
                    .collect(),
            ),
            metadata: metadata.clone(),
        },
        Message::ToolResult {
            tool_call_id,
            tool_name,
            content,
            is_error,
            metadata,
        } => Message::ToolResult {
            tool_call_id: tool_call_id.clone(),
            tool_name: tool_name.clone(),
            content: content
                .iter()
                .filter(|b| !matches!(b, Block::Image { .. }))
                .cloned()
                .collect(),
            is_error: *is_error,
            metadata: metadata.clone(),
        },
        other => other.clone(),
    };
    let bytes = serde_json::to_vec(&stripped).map(|v| v.len()).unwrap_or(0) as u64;
    bytes.div_ceil(4).max(1) + image_count * 1200
}

pub fn estimate_messages_tokens(messages: &[Message]) -> u64 {
    messages.iter().map(estimate_message_tokens).sum()
}

/// Context-size estimate (D-24): a System message counts its content text only; its metadata
/// (`sections`, `toolsAdded`, `toolsRemoved`) duplicates the prompt and tool declarations, which
/// callers count separately.
pub fn estimate_context_tokens(messages: &[Message]) -> u64 {
    messages
        .iter()
        .map(|m| match m {
            Message::System { content, .. } => {
                estimate_text_tokens(&user_content_text(content)).max(1)
            }
            other => estimate_message_tokens(other),
        })
        .sum()
}

pub fn select_compaction_split(
    messages: &[Message],
    keep_recent_tokens: u64,
) -> Option<(usize, usize)> {
    if messages.len() <= 3 {
        return None;
    }
    let start_idx = usize::from(matches!(messages.first(), Some(Message::System { .. })));
    let mut cut_candidates = Vec::new();
    for (idx, msg) in messages.iter().enumerate().skip(start_idx + 1) {
        if !matches!(msg, Message::ToolResult { .. }) {
            cut_candidates.push(idx);
        }
    }
    if cut_candidates.is_empty() {
        return None;
    }

    let mut chosen_cut = None;
    for &cut in cut_candidates.iter().rev() {
        let suffix_tokens = estimate_context_tokens(&messages[cut..]);
        if suffix_tokens >= keep_recent_tokens && cut > start_idx {
            chosen_cut = Some(cut);
            break;
        }
    }
    let cut_idx = match chosen_cut {
        Some(c) => c,
        None => {
            let last = *cut_candidates.last().unwrap();
            if last > start_idx + 1 {
                last
            } else {
                return None;
            }
        }
    };
    if cut_idx <= start_idx {
        return None;
    }
    Some((start_idx, cut_idx))
}

pub fn format_messages_for_summarizer(
    dropped: &[Message],
    plan: &CodingPlanState,
    custom_instructions: Option<&str>,
) -> String {
    let mut lines = vec![
        "Summarize the earlier conversation concisely so a coding agent can resume seamlessly without re-investigating.".to_owned(),
        "Include: (1) user goals & constraints, (2) files inspected/modified and key symbols, (3) commands run & test results, (4) architectural decisions & unresolved errors, (5) next steps.".to_owned(),
        String::new(),
    ];
    for (i, msg) in dropped.iter().enumerate() {
        let rendered = match msg {
            Message::System { .. } => continue,
            Message::User { content, .. } => {
                format!(
                    "[Turn {i} USER] {}",
                    truncate_chars(&user_content_text(content), 2_000)
                )
            }
            Message::Assistant { content, .. } => {
                let mut parts = Vec::new();
                for blk in content {
                    match blk {
                        Block::Text { text, .. } if !text.trim().is_empty() => {
                            parts.push(truncate_chars(text, 300));
                        }
                        Block::ToolCall(tc) => {
                            parts.push(format!(
                                "call:{}({})",
                                tc.name,
                                Value::Object(tc.arguments.clone())
                            ));
                        }
                        _ => {}
                    }
                }
                format!("[Turn {i} ASSISTANT] {}", parts.join(" | "))
            }
            Message::ToolResult {
                tool_name,
                content,
                is_error,
                ..
            } => {
                let status = if *is_error { "ERR" } else { "OK" };
                format!(
                    "[Turn {i} TOOL:{tool_name} {status}] {}",
                    truncate_chars(&blocks_text(content), 300)
                )
            }
        };
        lines.push(rendered);
    }
    if !plan.items.is_empty() {
        lines.push(String::new());
        lines.push("Active task plan:".into());
        lines.push(render_plan_markdown(plan));
    }
    if let Some(instr) = custom_instructions
        && !instr.trim().is_empty()
    {
        lines.push(format!("\nFocus instructions: {}", instr.trim()));
    }
    lines.join("\n")
}

pub fn apply_compaction_summary(
    messages: &mut Vec<Message>,
    start_idx: usize,
    cut_idx: usize,
    summary_text: String,
    mode: &str,
) -> CompactionResult {
    let before_tokens = estimate_context_tokens(messages);
    let removed_messages = cut_idx.saturating_sub(start_idx);
    if removed_messages == 0 {
        return CompactionResult {
            compacted: false,
            mode: "none".into(),
            removed_messages: 0,
            before_tokens,
            after_tokens: before_tokens,
            summary: None,
        };
    }

    let summary_msg = Message::User {
        content: UserContent::Text(summary_text.clone()),
        metadata: Fields::new(),
    };
    let mut rebuilt = Vec::with_capacity(messages.len() - removed_messages + 1);
    if start_idx == 1 && !messages.is_empty() {
        rebuilt.push(messages[0].clone());
    }
    rebuilt.push(summary_msg);
    // Tool-declaration System messages summarized away would be re-declared by the loop
    // (duplicate history entry): keep the dropped ones after the summary.
    rebuilt.extend(
        messages[start_idx..cut_idx]
            .iter()
            .filter(|m| {
                matches!(m, Message::System { metadata, .. }
                    if metadata.contains_key("toolsAdded") || metadata.contains_key("toolsRemoved"))
            })
            .cloned(),
    );
    rebuilt.extend_from_slice(&messages[cut_idx..]);
    *messages = rebuilt;

    let after_tokens = estimate_context_tokens(messages);
    CompactionResult {
        compacted: true,
        mode: mode.to_owned(),
        removed_messages,
        before_tokens,
        after_tokens,
        summary: Some(summary_text),
    }
}

pub fn compact_messages(
    messages: &mut Vec<Message>,
    plan: &CodingPlanState,
    keep_recent_tokens: u64,
    custom_instructions: Option<&str>,
) -> CompactionResult {
    let before_tokens = estimate_context_tokens(messages);
    let Some((start_idx, cut_idx)) = select_compaction_split(messages, keep_recent_tokens) else {
        return CompactionResult {
            compacted: false,
            mode: "none".into(),
            removed_messages: 0,
            before_tokens,
            after_tokens: before_tokens,
            summary: None,
        };
    };

    let summary_text =
        summarize_dropped_messages(&messages[start_idx..cut_idx], plan, custom_instructions);
    apply_compaction_summary(messages, start_idx, cut_idx, summary_text, "deterministic")
}

const MAX_CARRIED_SUMMARY_CHARS: usize = 8_000;
const MAX_ORIGINAL_REQUEST_CHARS: usize = 2_000;
const MAX_ASSISTANT_NOTES: usize = 3;
const MAX_ASSISTANT_NOTE_CHARS: usize = 500;

fn is_carried_summary(text: &str) -> bool {
    text.trim_start().starts_with("<compaction_summary")
}

/// Inner lines of a previous summary, without its own opening/closing tag lines.
fn carried_summary_body(text: &str) -> String {
    let lines: Vec<&str> = text.trim().lines().collect();
    let mut body = lines.as_slice();
    if body
        .first()
        .is_some_and(|l| l.trim_start().starts_with("<compaction_summary"))
    {
        body = &body[1..];
    }
    if body
        .last()
        .is_some_and(|l| l.trim() == "</compaction_summary>")
    {
        body = &body[..body.len() - 1];
    }
    body.join("\n")
}

fn summarize_dropped_messages(
    dropped: &[Message],
    plan: &CodingPlanState,
    custom_instructions: Option<&str>,
) -> String {
    let mut carried_summaries = Vec::new();
    let mut user_goals = Vec::new();
    let mut touched_files = BTreeSet::new();
    let mut tools_used = BTreeSet::new();
    let mut errors = Vec::new();
    let mut assistant_notes = Vec::new();

    // The original task survives only while no earlier summary carries it forward.
    let has_carried = dropped.iter().any(|m| {
        matches!(m, Message::User { content, .. } if is_carried_summary(&user_content_text(content)))
    });
    let original_request = if has_carried {
        None
    } else {
        dropped.iter().enumerate().find_map(|(idx, m)| match m {
            Message::User { content, .. } => {
                let text = user_content_text(content);
                (!text.trim().is_empty()).then_some((idx, text))
            }
            _ => None,
        })
    };

    for (idx, msg) in dropped.iter().enumerate() {
        match msg {
            Message::User { content, .. } => {
                let text = user_content_text(content);
                if is_carried_summary(&text) {
                    carried_summaries.push(carried_summary_body(&text));
                } else if original_request.as_ref().is_some_and(|(i, _)| *i == idx) {
                    // Emitted under "Original request:" instead.
                } else {
                    let first_line = text.lines().next().unwrap_or("").trim();
                    if !first_line.is_empty() {
                        user_goals.push(truncate_chars(first_line, 180));
                    }
                }
            }
            Message::Assistant { content, .. } => {
                let text = blocks_text(content);
                if !text.trim().is_empty() {
                    assistant_notes.push(truncate_chars(&text, MAX_ASSISTANT_NOTE_CHARS));
                }
                for block in content {
                    if let Block::ToolCall(tc) = block {
                        tools_used.insert(tc.name.clone());
                        if let Some(p) = tc.arguments.get("path").and_then(Value::as_str) {
                            touched_files.insert(p.to_owned());
                        }
                    }
                }
            }
            Message::ToolResult {
                tool_name,
                content,
                is_error,
                ..
            } => {
                if *is_error {
                    let msg_txt = blocks_text(content);
                    let snippet = truncate_chars(msg_txt.lines().next().unwrap_or(""), 160);
                    if !snippet.is_empty() {
                        errors.push(format!("{tool_name}: {snippet}"));
                    }
                }
            }
            Message::System { .. } => {}
        }
    }

    let mut out = vec![format!(
        "<compaction_summary compacted_messages=\"{}\">",
        dropped.len()
    )];
    if !carried_summaries.is_empty() {
        out.push("Earlier summary:".into());
        for body in &carried_summaries {
            out.push(truncate_chars(body, MAX_CARRIED_SUMMARY_CHARS));
        }
    }
    if let Some((_, text)) = &original_request {
        out.push("Original request:".into());
        out.push(truncate_chars(text, MAX_ORIGINAL_REQUEST_CHARS));
    }
    if !user_goals.is_empty() {
        out.push("Earlier user requests:".into());
        for g in user_goals.iter().take(6) {
            out.push(format!("- {g}"));
        }
    }
    if !tools_used.is_empty() {
        let joined: Vec<&str> = tools_used.iter().map(String::as_str).collect();
        out.push(format!("Tools invoked earlier: {}", joined.join(", ")));
    }
    if !touched_files.is_empty() {
        let joined: Vec<&str> = touched_files.iter().take(20).map(String::as_str).collect();
        out.push(format!("Files touched/inspected: {}", joined.join(", ")));
    }
    if !errors.is_empty() {
        out.push("Notable tool errors encountered:".into());
        for e in errors.iter().take(5) {
            out.push(format!("- {e}"));
        }
    }
    if !plan.items.is_empty() {
        out.push("Current task plan:".into());
        out.push(render_plan_markdown(plan));
    }
    if let Some(instr) = custom_instructions
        && !instr.trim().is_empty()
    {
        out.push(format!("Focus instructions: {}", instr.trim()));
    }
    if !assistant_notes.is_empty() {
        out.push("Recent assistant notes:".into());
        let start = assistant_notes.len().saturating_sub(MAX_ASSISTANT_NOTES);
        for note in &assistant_notes[start..] {
            out.push(format!("- {note}"));
        }
    }
    out.push("</compaction_summary>".into());
    out.join("\n")
}

fn user_content_text(content: &UserContent) -> String {
    match content {
        UserContent::Text(t) => t.clone(),
        UserContent::Blocks(bs) => blocks_text(bs),
    }
}

fn blocks_text(blocks: &[Block]) -> String {
    blocks
        .iter()
        .filter_map(|b| match b {
            Block::Text { text, .. } => Some(text.as_str()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn truncate_chars(text: &str, max_chars: usize) -> String {
    let trimmed = text.trim();
    if trimmed.chars().count() <= max_chars {
        return trimmed.to_owned();
    }
    let prefix: String = trimmed.chars().take(max_chars).collect();
    format!("{prefix}...")
}
