//! Context compaction and JSONL session persistence for long-running coding tasks.

use std::collections::BTreeSet;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};

use crate::agent::jobs::{JobRecord, JobState, transition as transition_job_state};
use crate::agent::types::{Block, Fields, Message, UserContent};
use crate::tools::plan::{CodingPlanState, render_plan_markdown};

/// Recovery action for a side-effecting tool call given whether its intent and
/// result were durably recorded before interruption.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Recovery {
    Dispatch,
    Reuse,
    Reconcile,
}

/// Maps `(intent_recorded, result_recorded)` to the deterministic recovery action.
pub fn recovery(intent: bool, result: bool) -> Recovery {
    match (intent, result) {
        (false, false) => Recovery::Dispatch,
        (_, true) => Recovery::Reuse,
        (true, false) => Recovery::Reconcile,
    }
}

/// Lock file path corresponding to a session file: `<session>.lock`.
pub fn lock_path_for(session_path: &Path) -> PathBuf {
    let mut os = session_path.as_os_str().to_os_string();
    os.push(".lock");
    PathBuf::from(os)
}

/// Backup file path written once before upgrading a legacy v1 session file: `<session>.bak`.
pub fn backup_path_for(session_path: &Path) -> PathBuf {
    let mut os = session_path.as_os_str().to_os_string();
    os.push(".bak");
    PathBuf::from(os)
}

/// Process-safe exclusive lock for a session file.
///
/// Uses OS-native non-blocking exclusive locking (`share_mode(0)` + `FILE_FLAG_DELETE_ON_CLOSE`
/// on Windows, `flock(LOCK_EX | LOCK_NB)` on Unix) so the lock is released automatically on drop
/// or process crash, preventing stale-lock deadlocks and leaving no lock files behind.
pub struct SessionLock {
    #[cfg_attr(windows, allow(dead_code))]
    path: PathBuf,
    _file: fs::File,
}

impl SessionLock {
    pub fn acquire(session_path: &Path) -> Result<Self, String> {
        let lock_path = lock_path_for(session_path);
        if let Some(parent) = lock_path.parent()
            && !parent.as_os_str().is_empty()
        {
            fs::create_dir_all(parent).map_err(|err| {
                format!("Failed to create session lock dir {}: {err}", parent.display())
            })?;
        }
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            const FILE_FLAG_DELETE_ON_CLOSE: u32 = 0x0400_0000;
            let file = fs::OpenOptions::new()
                .read(true)
                .write(true)
                .create(true)
                .truncate(false)
                .share_mode(0)
                .custom_flags(FILE_FLAG_DELETE_ON_CLOSE)
                .open(&lock_path)
                .map_err(|err| {
                    format!(
                        "Session {} is locked by another owner: {err}",
                        session_path.display()
                    )
                })?;
            Ok(Self {
                path: lock_path,
                _file: file,
            })
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
            use std::os::unix::io::AsRawFd;
            for _ in 0..8 {
                let file = fs::OpenOptions::new()
                    .read(true)
                    .write(true)
                    .create(true)
                    .truncate(false)
                    .mode(0o600)
                    .open(&lock_path)
                    .map_err(|err| {
                        format!(
                            "Failed to open session lock {}: {err}",
                            lock_path.display()
                        )
                    })?;
                let rc = unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) };
                if rc != 0 {
                    let err = std::io::Error::last_os_error();
                    return Err(format!(
                        "Session {} is locked by another owner: {err}",
                        session_path.display()
                    ));
                }
                let fd_meta = match file.metadata() {
                    Ok(m) => m,
                    Err(err) => {
                        return Err(format!(
                            "Failed to stat session lock fd {}: {err}",
                            lock_path.display()
                        ));
                    }
                };
                match fs::metadata(&lock_path) {
                    Ok(path_meta)
                        if path_meta.dev() == fd_meta.dev()
                            && path_meta.ino() == fd_meta.ino() =>
                    {
                        return Ok(Self {
                            path: lock_path,
                            _file: file,
                        });
                    }
                    // Another owner unlinked the previous lock file while we were acquiring; retry.
                    _ => continue,
                }
            }
            Err(format!(
                "Session {} lock contention: failed to stabilize lock file",
                session_path.display()
            ))
        }
        #[cfg(not(any(windows, unix)))]
        {
            let file = fs::OpenOptions::new()
                .read(true)
                .write(true)
                .create(true)
                .truncate(false)
                .open(&lock_path)
                .map_err(|err| {
                    format!(
                        "Failed to open session lock {}: {err}",
                        lock_path.display()
                    )
                })?;
            Ok(Self {
                path: lock_path,
                _file: file,
            })
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }
}

#[cfg(unix)]
impl Drop for SessionLock {
    fn drop(&mut self) {
        // Unlink while still holding the exclusive flock so new contenders verify inode and retry.
        let _ = fs::remove_file(&self.path);
    }
}

/// Canonical SHA-256 hex digest of a JSON value (object keys sorted recursively).
pub fn canonical_args_sha256(value: &Value) -> String {
    let canonical = canonicalize_json(value);
    let bytes = serde_json::to_vec(&canonical).unwrap_or_default();
    let digest = Sha256::digest(&bytes);
    digest.iter().map(|b| format!("{b:02x}")).collect()
}

fn canonicalize_json(value: &Value) -> Value {
    match value {
        Value::Object(map) => {
            let mut keys: Vec<&String> = map.keys().collect();
            keys.sort();
            let mut sorted = Map::with_capacity(map.len());
            for k in keys {
                sorted.insert(k.clone(), canonicalize_json(&map[k]));
            }
            Value::Object(sorted)
        }
        Value::Array(items) => Value::Array(items.iter().map(canonicalize_json).collect()),
        other => other.clone(),
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ToolJournalKey {
    pub session_id: String,
    pub turn_id: String,
    pub call_id: String,
    pub args_sha256: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ToolJournalEntry {
    pub session_id: String,
    pub turn_id: String,
    pub call_id: String,
    pub args_sha256: String,
    #[serde(default)]
    pub tool_name: String,
    #[serde(default)]
    pub intent_recorded: bool,
    #[serde(default)]
    pub result_recorded: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result: Option<Value>,
    #[serde(default)]
    pub is_error: bool,
    #[serde(default)]
    pub acked: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SessionJournal {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub entries: Vec<ToolJournalEntry>,
    #[serde(default, skip_serializing_if = "is_zero")]
    next_turn_sequence: u64,
}

impl SessionJournal {
    pub fn allocate_turn_id(&mut self) -> Result<String, String> {
        self.next_turn_sequence = self
            .next_turn_sequence
            .checked_add(1)
            .ok_or_else(|| "Session turn sequence exhausted".to_owned())?;
        Ok(format!("turn-{}", self.next_turn_sequence))
    }

    pub fn next_turn_sequence(&self) -> u64 {
        self.next_turn_sequence
    }

    fn observe_turn_id(&mut self, turn_id: &str) {
        if let Some(sequence) = turn_id
            .strip_prefix("turn-")
            .and_then(|suffix| suffix.parse::<u64>().ok())
        {
            self.next_turn_sequence = self.next_turn_sequence.max(sequence);
        }
    }

    fn find_index(&self, session_id: &str, turn_id: &str, call_id: &str) -> Option<usize> {
        self.entries.iter().position(|e| {
            e.session_id == session_id && e.turn_id == turn_id && e.call_id == call_id
        })
    }

    pub fn recovery_for(
        &self,
        session_id: &str,
        turn_id: &str,
        call_id: &str,
        args_sha256: &str,
    ) -> Result<(Recovery, Option<&ToolJournalEntry>), String> {
        let Some(idx) = self.find_index(session_id, turn_id, call_id) else {
            return Ok((Recovery::Dispatch, None));
        };
        let entry = &self.entries[idx];
        if entry.args_sha256 != args_sha256 {
            return Err(format!(
                "Conflicting tool journal call_id {call_id:?} in session {session_id:?} turn {turn_id:?}: args_sha256 mismatch (recorded {}, got {args_sha256})",
                entry.args_sha256
            ));
        }
        Ok((
            recovery(entry.intent_recorded, entry.result_recorded),
            Some(entry),
        ))
    }

    /// Records tool intent before dispatch. Returns `Recovery::Dispatch` only when a fresh
    /// intent was recorded; existing uncertain intent returns `Recovery::Reconcile`; recorded
    /// result returns `Recovery::Reuse`; conflicting `args_sha256` returns `Err`.
    pub fn record_intent(&mut self, key: &ToolJournalKey, tool_name: &str) -> Result<Recovery, String> {
        self.observe_turn_id(&key.turn_id);
        if let Some(idx) = self.find_index(&key.session_id, &key.turn_id, &key.call_id) {
            let entry = &mut self.entries[idx];
            if entry.args_sha256 != key.args_sha256 {
                return Err(format!(
                    "Conflicting tool journal call_id {:?} in session {:?} turn {:?}: args_sha256 mismatch (recorded {}, got {})",
                    key.call_id, key.session_id, key.turn_id, entry.args_sha256, key.args_sha256
                ));
            }
            if !entry.tool_name.is_empty()
                && !tool_name.is_empty()
                && !entry.tool_name.eq_ignore_ascii_case(tool_name)
            {
                return Err(format!(
                    "Conflicting tool journal call_id {:?} in session {:?} turn {:?}: tool name mismatch (recorded {:?}, got {:?})",
                    key.call_id, key.session_id, key.turn_id, entry.tool_name, tool_name
                ));
            }
            if entry.tool_name.is_empty() && !tool_name.is_empty() {
                entry.tool_name = tool_name.to_owned();
            }
            let action = recovery(entry.intent_recorded, entry.result_recorded);
            if !entry.intent_recorded {
                entry.intent_recorded = true;
            }
            return Ok(action);
        }
        self.entries.push(ToolJournalEntry {
            session_id: key.session_id.clone(),
            turn_id: key.turn_id.clone(),
            call_id: key.call_id.clone(),
            args_sha256: key.args_sha256.clone(),
            tool_name: tool_name.to_owned(),
            intent_recorded: true,
            result_recorded: false,
            result: None,
            is_error: false,
            acked: false,
        });
        Ok(Recovery::Dispatch)
    }

    /// Records tool result before acknowledgment. Rejects conflicting `args_sha256`.
    pub fn record_result(
        &mut self,
        key: &ToolJournalKey,
        tool_name: &str,
        result: Option<Value>,
        is_error: bool,
    ) -> Result<(), String> {
        self.observe_turn_id(&key.turn_id);
        if let Some(idx) = self.find_index(&key.session_id, &key.turn_id, &key.call_id) {
            let entry = &mut self.entries[idx];
            if entry.args_sha256 != key.args_sha256 {
                return Err(format!(
                    "Conflicting tool journal call_id {:?} in session {:?} turn {:?}: args_sha256 mismatch (recorded {}, got {})",
                    key.call_id, key.session_id, key.turn_id, entry.args_sha256, key.args_sha256
                ));
            }
            if !entry.tool_name.is_empty()
                && !tool_name.is_empty()
                && !entry.tool_name.eq_ignore_ascii_case(tool_name)
            {
                return Err(format!(
                    "Conflicting tool journal call_id {:?} in session {:?} turn {:?}: tool name mismatch (recorded {:?}, got {:?})",
                    key.call_id, key.session_id, key.turn_id, entry.tool_name, tool_name
                ));
            }
            if entry.tool_name.is_empty() && !tool_name.is_empty() {
                entry.tool_name = tool_name.to_owned();
            }
            entry.result_recorded = true;
            entry.result = result;
            entry.is_error = is_error;
            return Ok(());
        }
        self.entries.push(ToolJournalEntry {
            session_id: key.session_id.clone(),
            turn_id: key.turn_id.clone(),
            call_id: key.call_id.clone(),
            args_sha256: key.args_sha256.clone(),
            tool_name: tool_name.to_owned(),
            intent_recorded: false,
            result_recorded: true,
            result,
            is_error,
            acked: false,
        });
        Ok(())
    }

    pub fn ack_result(&mut self, key: &ToolJournalKey) -> Result<(), String> {
        let Some(idx) = self.find_index(&key.session_id, &key.turn_id, &key.call_id) else {
            return Err(format!(
                "Cannot ack unknown tool journal call_id {:?} in session {:?} turn {:?}",
                key.call_id, key.session_id, key.turn_id
            ));
        };
        let entry = &mut self.entries[idx];
        if entry.args_sha256 != key.args_sha256 {
            return Err(format!(
                "Conflicting tool journal call_id {:?} in session {:?} turn {:?}: args_sha256 mismatch (recorded {}, got {})",
                key.call_id, key.session_id, key.turn_id, entry.args_sha256, key.args_sha256
            ));
        }
        entry.acked = true;
        Ok(())
    }

    pub fn uncertain_intents(&self) -> Vec<&ToolJournalEntry> {
        self.entries
            .iter()
            .filter(|e| recovery(e.intent_recorded, e.result_recorded) == Recovery::Reconcile)
            .collect()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct InboxEntry {
    pub id: String,
    #[serde(default)]
    pub acked: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub payload: Option<Value>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct InboxJournal {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub entries: Vec<InboxEntry>,
}

impl InboxJournal {
    /// Records an inbound command ID. Returns `true` if newly inserted, `false` if already seen.
    pub fn record_inbound(&mut self, id: &str, payload: Option<Value>) -> bool {
        if self.entries.iter().any(|e| e.id == id) {
            return false;
        }
        self.entries.push(InboxEntry {
            id: id.to_owned(),
            acked: false,
            payload,
        });
        true
    }

    /// Marks an inbound ID as acknowledged. Returns `true` if state changed to acked.
    pub fn mark_acked(&mut self, id: &str) -> bool {
        if let Some(entry) = self.entries.iter_mut().find(|e| e.id == id) {
            if entry.acked {
                return false;
            }
            entry.acked = true;
            return true;
        }
        self.entries.push(InboxEntry {
            id: id.to_owned(),
            acked: true,
            payload: None,
        });
        true
    }

    pub fn contains(&self, id: &str) -> bool {
        self.entries.iter().any(|e| e.id == id)
    }

    pub fn is_acked(&self, id: &str) -> bool {
        self.entries.iter().any(|e| e.id == id && e.acked)
    }

    pub fn acked_ids(&self) -> Vec<String> {
        self.entries
            .iter()
            .filter(|e| e.acked)
            .map(|e| e.id.clone())
            .collect()
    }

    pub fn unacked_ids(&self) -> Vec<String> {
        self.entries
            .iter()
            .filter(|e| !e.acked)
            .map(|e| e.id.clone())
            .collect()
    }

    pub fn upsert(&mut self, id: String, acked: bool, payload: Option<Value>) {
        if let Some(entry) = self.entries.iter_mut().find(|e| e.id == id) {
            entry.acked |= acked;
            if entry.payload.is_none() && payload.is_some() {
                entry.payload = payload;
            }
        } else {
            self.entries.push(InboxEntry { id, acked, payload });
        }
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

/// Returns unacknowledged inbox entries for replay exactly once per `already_replayed` set.
/// Already-acknowledged IDs and IDs already present in `already_replayed` are skipped.
pub fn drain_unacked_inbox_for_replay(
    inbox: &mut InboxJournal,
    already_replayed: &mut BTreeSet<String>,
) -> Vec<InboxEntry> {
    let mut out = Vec::new();
    for entry in &inbox.entries {
        if entry.acked {
            continue;
        }
        if already_replayed.insert(entry.id.clone()) {
            out.push(entry.clone());
        }
    }
    out
}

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
    #[serde(default)]
    pub revision: u64,
    #[serde(default)]
    pub turn_sequence: u64,
}

fn is_zero(value: &u64) -> bool {
    *value == 0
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
    ToolIntent {
        session_id: String,
        turn_id: String,
        call_id: String,
        args_sha256: String,
        #[serde(default)]
        tool_name: String,
    },
    ToolResult {
        session_id: String,
        turn_id: String,
        call_id: String,
        args_sha256: String,
        #[serde(default)]
        tool_name: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        result: Option<Value>,
        #[serde(default)]
        is_error: bool,
        #[serde(default)]
        acked: bool,
    },
    Inbox {
        id: String,
        #[serde(default)]
        acked: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        payload: Option<Value>,
    },
    Job {
        job: JobRecord,
    },
}

#[derive(Clone, Debug)]
pub struct LoadedSession {
    pub header: Option<SessionHeader>,
    pub messages: Vec<Message>,
    pub plan: CodingPlanState,
    pub journal: SessionJournal,
    pub inbox: InboxJournal,
    pub jobs: Vec<JobRecord>,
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

/// Returns true if raw JSONL text already contains new-format journal or inbox records.
fn raw_has_new_format_records(raw: &str) -> bool {
    raw.lines().any(|line| {
        let Ok(v) = serde_json::from_str::<Value>(line.trim()) else {
            return false;
        };
        matches!(
            v.get("recordType").and_then(Value::as_str),
            Some("tool_intent" | "tool_result" | "inbox" | "job")
        )
    })
}

/// Writes a one-time atomic `<session>.bak` backup copy before the first write that
/// introduces new-format records into an existing legacy v1 session file.
/// Returns `Ok(Some(backup_path))` when a backup was newly created, `Ok(None)` otherwise.
pub fn ensure_legacy_backup(path: &Path) -> Result<Option<PathBuf>, String> {
    if !path.is_file() {
        return Ok(None);
    }
    let bak = backup_path_for(path);
    if bak.exists() {
        return Ok(None);
    }
    let existing = fs::read(path)
        .map_err(|err| format!("Failed to read legacy session {}: {err}", path.display()))?;
    let text = String::from_utf8_lossy(&existing);
    if raw_has_new_format_records(&text) {
        return Ok(None);
    }
    write_file_atomic(&bak, &existing, None)
        .map_err(|err| format!("Failed to write legacy backup {}: {err}", bak.display()))?;
    Ok(Some(bak))
}

/// Atomic save including durable tool intent/result journal and inbox records.
/// When both `journal` and `inbox` are empty, output is byte-identical to `save_session`
/// and no `.bak` backup is created.
pub fn save_session_full(
    path: &Path,
    header: &SessionHeader,
    messages: &[Message],
    plan: &CodingPlanState,
    journal: &SessionJournal,
    inbox: &InboxJournal,
) -> Result<(), String> {
    save_session_with_jobs(path, header, messages, plan, journal, inbox, &[])
}

/// Atomic save including durable tool intent/result journal, inbox records, and background jobs.
/// When `journal`, `inbox`, and `jobs` are all empty, output is byte-identical to `save_session`
/// and no `.bak` backup is created.
pub fn save_session_with_jobs(
    path: &Path,
    header: &SessionHeader,
    messages: &[Message],
    plan: &CodingPlanState,
    journal: &SessionJournal,
    inbox: &InboxJournal,
    jobs: &[JobRecord],
) -> Result<(), String> {
    let has_new = !journal.is_empty() || !inbox.is_empty() || !jobs.is_empty();
    if has_new {
        ensure_legacy_backup(path)?;
    }
    let content = prepare_save_with_jobs(path, Some(header), messages, plan, journal, inbox, jobs)?;
    write_file_atomic(path, content.as_bytes(), None).map_err(|err| save_err(path, err))
}

/// Saves while the caller holds the matching session lock and rejects a stale snapshot.
/// Returns the revision written to the new checkpoint.
pub fn save_session_with_jobs_cas(
    lock: &SessionLock,
    path: &Path,
    expected_revision: u64,
    header: &SessionHeader,
    messages: &[Message],
    plan: &CodingPlanState,
    journal: &SessionJournal,
    inbox: &InboxJournal,
    jobs: &[JobRecord],
) -> Result<u64, String> {
    if lock.path() != lock_path_for(path) {
        return Err(format!(
            "Session lock does not own checkpoint {}",
            path.display()
        ));
    }
    if header.revision != expected_revision {
        return Err(format!(
            "Stale session header revision: expected {expected_revision}, got {}",
            header.revision
        ));
    }
    let current_revision = if path.is_file() {
        load_session(path)?
            .header
            .map(|current| current.revision)
            .unwrap_or(0)
    } else {
        0
    };
    if current_revision != expected_revision {
        return Err(format!(
            "Stale session checkpoint {}: expected revision {expected_revision}, current revision {current_revision}",
            path.display()
        ));
    }
    let next_revision = current_revision
        .checked_add(1)
        .ok_or_else(|| "Session revision exhausted".to_owned())?;
    let mut next_header = header.clone();
    next_header.revision = next_revision;
    next_header.turn_sequence = next_header.turn_sequence.max(journal.next_turn_sequence());
    if !journal.is_empty() || !inbox.is_empty() || !jobs.is_empty() || next_header.turn_sequence > 0 {
        ensure_legacy_backup(path)?;
    }
    let content = prepare_save_with_jobs(
        path,
        Some(&next_header),
        messages,
        plan,
        journal,
        inbox,
        jobs,
    )?;
    write_file_atomic(path, content.as_bytes(), None).map_err(|err| save_err(path, err))?;
    Ok(next_revision)
}

fn load_or_empty(path: &Path) -> Result<LoadedSession, String> {
    if path.is_file() {
        load_session(path)
    } else {
        Ok(LoadedSession {
            header: None,
            messages: Vec::new(),
            plan: CodingPlanState::default(),
            journal: SessionJournal::default(),
            inbox: InboxJournal::default(),
            jobs: Vec::new(),
        })
    }
}

/// Atomically persists a tool intent record before side-effect dispatch.
/// Acquires `SessionLock` for the duration of the update, creates a one-time `.bak`
/// backup if upgrading a legacy v1 file, and rejects conflicting `call_id` digests.
pub fn record_tool_intent_atomic(
    path: &Path,
    key: &ToolJournalKey,
    tool_name: &str,
) -> Result<Recovery, String> {
    let _lock = SessionLock::acquire(path)?;
    let mut loaded = load_or_empty(path)?;
    let action = loaded.journal.record_intent(key, tool_name)?;
    ensure_legacy_backup(path)?;
    let content = prepare_save_with_jobs(
        path,
        loaded.header.as_ref(),
        &loaded.messages,
        &loaded.plan,
        &loaded.journal,
        &loaded.inbox,
        &loaded.jobs,
    )?;
    write_file_atomic(path, content.as_bytes(), None).map_err(|err| save_err(path, err))?;
    Ok(action)
}

/// Atomically persists a tool result record before acknowledgment.
pub fn record_tool_result_atomic(
    path: &Path,
    key: &ToolJournalKey,
    tool_name: &str,
    result: Option<Value>,
    is_error: bool,
) -> Result<(), String> {
    let _lock = SessionLock::acquire(path)?;
    let mut loaded = load_or_empty(path)?;
    loaded
        .journal
        .record_result(key, tool_name, result, is_error)?;
    ensure_legacy_backup(path)?;
    let content = prepare_save_with_jobs(
        path,
        loaded.header.as_ref(),
        &loaded.messages,
        &loaded.plan,
        &loaded.journal,
        &loaded.inbox,
        &loaded.jobs,
    )?;
    write_file_atomic(path, content.as_bytes(), None).map_err(|err| save_err(path, err))
}

/// Atomically marks a recorded tool result as acknowledged.
pub fn ack_tool_result_atomic(path: &Path, key: &ToolJournalKey) -> Result<(), String> {
    let _lock = SessionLock::acquire(path)?;
    let mut loaded = load_or_empty(path)?;
    loaded.journal.ack_result(key)?;
    ensure_legacy_backup(path)?;
    let content = prepare_save_with_jobs(
        path,
        loaded.header.as_ref(),
        &loaded.messages,
        &loaded.plan,
        &loaded.journal,
        &loaded.inbox,
        &loaded.jobs,
    )?;
    write_file_atomic(path, content.as_bytes(), None).map_err(|err| save_err(path, err))
}

/// Atomically records an inbound command ID in the durable inbox.
/// Returns `true` if newly inserted, `false` if already present.
pub fn record_inbox_atomic(
    path: &Path,
    id: &str,
    payload: Option<Value>,
) -> Result<bool, String> {
    let _lock = SessionLock::acquire(path)?;
    let mut loaded = load_or_empty(path)?;
    let inserted = loaded.inbox.record_inbound(id, payload);
    if inserted {
        ensure_legacy_backup(path)?;
        let content = prepare_save_with_jobs(
            path,
            loaded.header.as_ref(),
            &loaded.messages,
            &loaded.plan,
            &loaded.journal,
            &loaded.inbox,
            &loaded.jobs,
        )?;
        write_file_atomic(path, content.as_bytes(), None).map_err(|err| save_err(path, err))?;
    }
    Ok(inserted)
}

/// Atomically acknowledges an inbound command ID in the durable inbox.
/// Returns `true` if state transitioned to acked.
pub fn ack_inbox_atomic(path: &Path, id: &str) -> Result<bool, String> {
    let _lock = SessionLock::acquire(path)?;
    let mut loaded = load_or_empty(path)?;
    let changed = loaded.inbox.mark_acked(id);
    if changed {
        ensure_legacy_backup(path)?;
        let content = prepare_save_with_jobs(
            path,
            loaded.header.as_ref(),
            &loaded.messages,
            &loaded.plan,
            &loaded.journal,
            &loaded.inbox,
            &loaded.jobs,
        )?;
        write_file_atomic(path, content.as_bytes(), None).map_err(|err| save_err(path, err))?;
    }
    Ok(changed)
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
    prepare_save_with_jobs(
        path,
        Some(header),
        messages,
        plan,
        &SessionJournal::default(),
        &InboxJournal::default(),
        &[],
    )
}

fn prepare_save_with_jobs(
    path: &Path,
    header: Option<&SessionHeader>,
    messages: &[Message],
    plan: &CodingPlanState,
    journal: &SessionJournal,
    inbox: &InboxJournal,
    jobs: &[JobRecord],
) -> Result<String, String> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)
            .map_err(|err| format!("Failed to create session dir {}: {err}", parent.display()))?;
    }
    let mut lines = Vec::with_capacity(
        messages.len() + 2 + journal.entries.len() * 2 + inbox.entries.len() + jobs.len(),
    );
    if let Some(hdr) = header {
        lines.push(
            serde_json::to_string(&SessionRecord::Header(hdr.clone()))
                .map_err(|e| format!("Failed to serialize session header: {e}"))?,
        );
    }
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
    for entry in &journal.entries {
        if entry.intent_recorded {
            lines.push(
                serde_json::to_string(&SessionRecord::ToolIntent {
                    session_id: entry.session_id.clone(),
                    turn_id: entry.turn_id.clone(),
                    call_id: entry.call_id.clone(),
                    args_sha256: entry.args_sha256.clone(),
                    tool_name: entry.tool_name.clone(),
                })
                .map_err(|e| format!("Failed to serialize tool intent: {e}"))?,
            );
        }
        if entry.result_recorded {
            lines.push(
                serde_json::to_string(&SessionRecord::ToolResult {
                    session_id: entry.session_id.clone(),
                    turn_id: entry.turn_id.clone(),
                    call_id: entry.call_id.clone(),
                    args_sha256: entry.args_sha256.clone(),
                    tool_name: entry.tool_name.clone(),
                    result: entry.result.clone(),
                    is_error: entry.is_error,
                    acked: entry.acked,
                })
                .map_err(|e| format!("Failed to serialize tool result: {e}"))?,
            );
        }
    }
    for entry in &inbox.entries {
        lines.push(
            serde_json::to_string(&SessionRecord::Inbox {
                id: entry.id.clone(),
                acked: entry.acked,
                payload: entry.payload.clone(),
            })
            .map_err(|e| format!("Failed to serialize inbox record: {e}"))?,
        );
    }
    for job in jobs {
        lines.push(
            serde_json::to_string(&SessionRecord::Job { job: job.clone() })
                .map_err(|e| format!("Failed to serialize job record: {e}"))?,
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
    let mut journal = SessionJournal::default();
    let mut inbox = InboxJournal::default();
    let mut jobs: Vec<JobRecord> = Vec::new();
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
            SessionRecord::ToolIntent {
                session_id,
                turn_id,
                call_id,
                args_sha256,
                tool_name,
            } => {
                let key = ToolJournalKey {
                    session_id,
                    turn_id,
                    call_id,
                    args_sha256,
                };
                journal
                    .record_intent(&key, &tool_name)
                    .map_err(|err| format!("Invalid session JSONL line {}: {err}", idx + 1))?;
            }
            SessionRecord::ToolResult {
                session_id,
                turn_id,
                call_id,
                args_sha256,
                tool_name,
                result,
                is_error,
                acked,
            } => {
                let key = ToolJournalKey {
                    session_id,
                    turn_id,
                    call_id,
                    args_sha256,
                };
                journal
                    .record_result(&key, &tool_name, result, is_error)
                    .map_err(|err| format!("Invalid session JSONL line {}: {err}", idx + 1))?;
                if acked {
                    journal
                        .ack_result(&key)
                        .map_err(|err| format!("Invalid session JSONL line {}: {err}", idx + 1))?;
                }
            }
            SessionRecord::Inbox { id, acked, payload } => {
                inbox.upsert(id, acked, payload);
            }
            SessionRecord::Job { mut job } => {
                if job.state.is_active() {
                    job.state = transition_job_state(job.state, JobState::Interrupted)
                        .unwrap_or(JobState::Interrupted);
                }
                if let Some(existing) = jobs.iter_mut().find(|j| j.id == job.id) {
                    *existing = job;
                } else {
                    jobs.push(job);
                }
            }
        }
    }

    if let Some(hdr) = &header {
        journal.next_turn_sequence = journal.next_turn_sequence.max(hdr.turn_sequence);
    }

    Ok(LoadedSession {
        header,
        messages,
        plan,
        journal,
        inbox,
        jobs,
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
    let mut open_tool_calls: BTreeSet<&str> = BTreeSet::new();
    let mut cut_candidates = Vec::new();
    for (idx, msg) in messages.iter().enumerate() {
        if idx >= start_idx + 1
            && open_tool_calls.is_empty()
            && !matches!(msg, Message::ToolResult { .. })
        {
            cut_candidates.push(idx);
        }
        match msg {
            Message::Assistant { content, .. } => {
                for block in content {
                    if let Block::ToolCall(tc) = block {
                        open_tool_calls.insert(tc.id.as_str());
                    }
                }
            }
            Message::ToolResult { tool_call_id, .. } => {
                open_tool_calls.remove(tool_call_id.as_str());
            }
            _ => {}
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
