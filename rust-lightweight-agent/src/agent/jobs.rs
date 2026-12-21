//! Session-scoped resumable background child job manager.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};
use serde_json::json;
use tokio::sync::Mutex as AsyncMutex;
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;

use crate::agent::types::Message;
use crate::session::InboxJournal;

/// Maximum concurrent active (`Queued` or `Running`) background child jobs per session.
pub const MAX_ACTIVE_BACKGROUND_JOBS: usize = 2;

/// Lifecycle state for a background child job.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JobState {
    Queued,
    Running,
    Completed,
    Cancelled,
    Interrupted,
}

impl JobState {
    pub fn is_active(self) -> bool {
        matches!(self, Self::Queued | Self::Running)
    }

    pub fn is_terminal(self) -> bool {
        matches!(self, Self::Completed | Self::Cancelled)
    }
}

/// Validates and performs a single background job state transition.
///
/// Allowed transitions:
/// - `Queued -> Running | Cancelled | Interrupted`
/// - `Running -> Completed | Cancelled | Interrupted`
/// - `Interrupted -> Queued | Running | Cancelled`
/// - Terminal states (`Completed`, `Cancelled`) reject further transitions.
pub fn transition(from: JobState, to: JobState) -> Result<JobState, String> {
    let valid = matches!(
        (from, to),
        (
            JobState::Queued,
            JobState::Running | JobState::Cancelled | JobState::Interrupted
        ) | (
            JobState::Running,
            JobState::Completed | JobState::Cancelled | JobState::Interrupted
        ) | (
            JobState::Interrupted,
            JobState::Queued | JobState::Running | JobState::Cancelled
        )
    );
    if valid {
        Ok(to)
    } else {
        Err(format!("invalid job state transition: {from:?} -> {to:?}"))
    }
}

/// Deterministic durable inbox ID for a job's exactly-once completion delivery.
pub fn completion_inbox_id(job_id: &str) -> String {
    format!("job-complete:{job_id}")
}

/// Serializable snapshot of a session-owned background child job.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct JobRecord {
    pub id: String,
    pub owner_session_id: String,
    pub agent_name: String,
    pub state: JobState,
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub granted_tools: BTreeSet<String>,
    /// Private retained conversation history for this child (never contains parent messages).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub messages: Vec<Message>,
    #[serde(default)]
    pub completion_delivered: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result_summary: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// Completion notification emitted at most once per completed job into the durable inbox.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct JobCompletion {
    pub job_id: String,
    pub owner_session_id: String,
    pub agent_name: String,
    pub inbox_id: String,
    pub result_summary: String,
}

struct JobEntry {
    record: JobRecord,
    cancel: Option<CancellationToken>,
    handle: Option<JoinHandle<()>>,
}

struct JobTable {
    owner_session_id: String,
    next_seq: u64,
    jobs: BTreeMap<String, JobEntry>,
}

impl JobTable {
    fn active_count(&self) -> usize {
        self.jobs
            .values()
            .filter(|e| e.record.state.is_active())
            .count()
    }

    fn next_job_id(&mut self) -> String {
        let short: String = self
            .owner_session_id
            .chars()
            .filter(|c| c.is_ascii_alphanumeric())
            .take(12)
            .collect();
        let prefix = if short.is_empty() { "sess" } else { &short };
        loop {
            self.next_seq = self.next_seq.saturating_add(1);
            let candidate = format!("job-{prefix}-{}", self.next_seq);
            if !self.jobs.contains_key(&candidate) {
                return candidate;
            }
        }
    }
}

/// Session-scoped background child job registry and lifecycle coordinator.
#[derive(Clone)]
pub struct JobManager {
    table: Arc<Mutex<JobTable>>,
    /// Serializes mutable workspace tool calls across concurrent background children.
    /// Read-only child tools do not acquire this lock so concurrent reads proceed freely.
    workspace_write_lock: Arc<AsyncMutex<()>>,
}

impl JobManager {
    pub fn new(owner_session_id: String) -> Self {
        Self {
            table: Arc::new(Mutex::new(JobTable {
                owner_session_id,
                next_seq: 0,
                jobs: BTreeMap::new(),
            })),
            workspace_write_lock: Arc::new(AsyncMutex::new(())),
        }
    }

    pub fn owner_session_id(&self) -> String {
        self.lock().owner_session_id.clone()
    }

    pub fn set_owner_session_id(&self, owner_session_id: String) {
        self.lock().owner_session_id = owner_session_id;
    }

    pub fn workspace_write_lock(&self) -> Arc<AsyncMutex<()>> {
        self.workspace_write_lock.clone()
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, JobTable> {
        self.table
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Restores persisted jobs from disk, marking any previously `Running` or `Queued` job
    /// as `JobState::Interrupted` so it requires explicit resume with grant recheck.
    pub fn restore_from_session(&self, jobs: Vec<JobRecord>) {
        let mut table = self.lock();
        table.jobs.clear();
        for mut job in jobs {
            if job.state.is_active()
                && let Ok(next) = transition(job.state, JobState::Interrupted)
            {
                job.state = next;
            }
            if let Some(seq) = job
                .id
                .rsplit('-')
                .next()
                .and_then(|s| s.parse::<u64>().ok())
            {
                table.next_seq = table.next_seq.max(seq);
            }
            table.jobs.insert(
                job.id.clone(),
                JobEntry {
                    record: job,
                    cancel: None,
                    handle: None,
                },
            );
        }
    }

    /// Returns a serializable snapshot of all session job records.
    pub fn snapshot(&self) -> Vec<JobRecord> {
        self.lock()
            .jobs
            .values()
            .map(|e| e.record.clone())
            .collect()
    }

    pub fn get(&self, job_id: &str) -> Option<JobRecord> {
        self.lock().jobs.get(job_id).map(|e| e.record.clone())
    }

    pub fn active_count(&self) -> usize {
        self.lock().active_count()
    }

    /// Verifies that `job_id` exists and is owned by this manager's session.
    pub fn verify_owned(&self, job_id: &str) -> Result<JobRecord, String> {
        let table = self.lock();
        let Some(entry) = table.jobs.get(job_id) else {
            return Err(format!("background job {job_id:?} not found"));
        };
        if entry.record.owner_session_id != table.owner_session_id {
            return Err(format!(
                "background job {job_id:?} belongs to a different session (expected owner {:?}, got {:?})",
                table.owner_session_id, entry.record.owner_session_id
            ));
        }
        Ok(entry.record.clone())
    }

    /// Creates and reserves a new `Queued` background job slot if under the concurrency cap.
    pub fn create_queued(
        &self,
        agent_name: String,
        granted_tools: BTreeSet<String>,
        cancel: CancellationToken,
    ) -> Result<JobRecord, String> {
        let mut table = self.lock();
        if table.active_count() >= MAX_ACTIVE_BACKGROUND_JOBS {
            return Err(format!(
                "background agent limit reached (max {MAX_ACTIVE_BACKGROUND_JOBS} active jobs)"
            ));
        }
        let id = table.next_job_id();
        let record = JobRecord {
            id: id.clone(),
            owner_session_id: table.owner_session_id.clone(),
            agent_name,
            state: JobState::Queued,
            granted_tools,
            messages: Vec::new(),
            completion_delivered: false,
            result_summary: None,
            error: None,
        };
        table.jobs.insert(
            id,
            JobEntry {
                record: record.clone(),
                cancel: Some(cancel),
                handle: None,
            },
        );
        Ok(record)
    }

    /// Prepares an existing `Interrupted` job for background resume (`Interrupted -> Queued`).
    pub fn prepare_resume_queued(
        &self,
        job_id: &str,
        granted_tools: BTreeSet<String>,
        cancel: CancellationToken,
    ) -> Result<JobRecord, String> {
        let mut table = self.lock();
        if table.active_count() >= MAX_ACTIVE_BACKGROUND_JOBS {
            return Err(format!(
                "background agent limit reached (max {MAX_ACTIVE_BACKGROUND_JOBS} active jobs)"
            ));
        }
        let owner = table.owner_session_id.clone();
        let Some(entry) = table.jobs.get_mut(job_id) else {
            return Err(format!("background job {job_id:?} not found"));
        };
        if entry.record.owner_session_id != owner {
            return Err(format!(
                "background job {job_id:?} belongs to a different session"
            ));
        }
        entry.record.state = transition(entry.record.state, JobState::Queued)?;
        entry.record.granted_tools = granted_tools;
        entry.record.error = None;
        entry.cancel = Some(cancel);
        entry.handle = None;
        Ok(entry.record.clone())
    }

    /// Transitions an existing `Interrupted` job directly to `Running` for inline resume.
    pub fn begin_inline_resume(
        &self,
        job_id: &str,
        granted_tools: BTreeSet<String>,
    ) -> Result<JobRecord, String> {
        let mut table = self.lock();
        let owner = table.owner_session_id.clone();
        let Some(entry) = table.jobs.get_mut(job_id) else {
            return Err(format!("background job {job_id:?} not found"));
        };
        if entry.record.owner_session_id != owner {
            return Err(format!(
                "background job {job_id:?} belongs to a different session"
            ));
        }
        entry.record.state = transition(entry.record.state, JobState::Running)?;
        entry.record.granted_tools = granted_tools;
        entry.record.error = None;
        entry.cancel = None;
        entry.handle = None;
        Ok(entry.record.clone())
    }

    /// Stores the spawned task handle for an active job.
    pub fn attach_handle(&self, job_id: &str, handle: JoinHandle<()>) {
        if let Some(entry) = self.lock().jobs.get_mut(job_id) {
            entry.handle = Some(handle);
        } else {
            handle.abort();
        }
    }

    /// Marks a `Queued` job as `Running`. Returns `false` if already cancelled/removed.
    pub fn mark_running(&self, job_id: &str) -> bool {
        let mut table = self.lock();
        let Some(entry) = table.jobs.get_mut(job_id) else {
            return false;
        };
        if entry
            .cancel
            .as_ref()
            .is_some_and(CancellationToken::is_cancelled)
        {
            if entry.record.state.is_active() {
                let _ = transition(entry.record.state, JobState::Cancelled)
                    .map(|s| entry.record.state = s);
            }
            return false;
        }
        match transition(entry.record.state, JobState::Running) {
            Ok(s) => {
                entry.record.state = s;
                true
            }
            Err(_) => false,
        }
    }

    /// Finalizes a job run after the child loop finishes.
    /// Never promotes a cancelled job to `Completed`.
    pub fn finish_run(
        &self,
        job_id: &str,
        new_messages: Vec<Message>,
        summary: Option<String>,
        error: Option<String>,
        cancelled: bool,
    ) {
        let mut table = self.lock();
        let Some(entry) = table.jobs.get_mut(job_id) else {
            return;
        };
        // The root may have stopped between the worker's last poll and acquiring this lock.
        let token_cancelled = entry.cancel.take().is_some_and(|token| token.is_cancelled());
        let is_cancelled = cancelled || token_cancelled || entry.record.state == JobState::Cancelled;
        if is_cancelled {
            if entry.record.state.is_active() || entry.record.state == JobState::Interrupted {
                let _ = transition(entry.record.state, JobState::Cancelled)
                    .map(|s| entry.record.state = s);
            }
            entry.record.error = None;
            return;
        }
        if let Some(err) = error {
            entry.record.error = Some(err);
            if entry.record.state.is_active() {
                let _ = transition(entry.record.state, JobState::Interrupted)
                    .map(|s| entry.record.state = s);
            }
            return;
        }
        entry.record.messages.extend(new_messages);
        if let Some(s) = summary {
            entry.record.result_summary = Some(s);
        }
        entry.record.error = None;
        if entry.record.state.is_active() {
            let _ = transition(entry.record.state, JobState::Completed)
                .map(|s| entry.record.state = s);
        }
    }

    /// Updates a `Completed` job's private retained history and narrowed grants after an
    /// inline follow-up turn without altering its terminal `Completed` state or redelivering.
    pub fn record_followup_on_completed(
        &self,
        job_id: &str,
        granted_tools: BTreeSet<String>,
        new_messages: Vec<Message>,
        summary: String,
    ) -> Result<JobRecord, String> {
        let mut table = self.lock();
        let owner = table.owner_session_id.clone();
        let Some(entry) = table.jobs.get_mut(job_id) else {
            return Err(format!("background job {job_id:?} not found"));
        };
        if entry.record.owner_session_id != owner {
            return Err(format!(
                "background job {job_id:?} belongs to a different session"
            ));
        }
        entry.record.granted_tools = granted_tools;
        entry.record.messages.extend(new_messages);
        entry.record.result_summary = Some(summary);
        entry.record.error = None;
        Ok(entry.record.clone())
    }

    /// Cancels all active jobs without awaiting their handles (safe in synchronous/Drop paths).
    pub fn cancel_all_now(&self) {
        let mut table = self.lock();
        for entry in table.jobs.values_mut() {
            if let Some(tok) = entry.cancel.take() {
                tok.cancel();
            }
            if entry.record.state.is_active() {
                let _ = transition(entry.record.state, JobState::Cancelled)
                    .map(|s| entry.record.state = s);
            }
        }
    }

    /// Cancels all active jobs, aborts any stubborn handles after cancellation, and awaits
    /// completion so `active_count() == 0` when this returns.
    pub async fn cancel_and_await_all(&self) {
        let handles: Vec<(String, JoinHandle<()>)> = {
            let mut table = self.lock();
            let mut out = Vec::new();
            for (id, entry) in table.jobs.iter_mut() {
                if let Some(tok) = entry.cancel.take() {
                    tok.cancel();
                }
                if entry.record.state.is_active() {
                    let _ = transition(entry.record.state, JobState::Cancelled)
                        .map(|s| entry.record.state = s);
                }
                if let Some(handle) = entry.handle.take() {
                    out.push((id.clone(), handle));
                }
            }
            out
        };
        for (_id, handle) in handles {
            let _ = handle.await;
        }
    }

    /// Awaits a single job's background handle if still running.
    pub async fn wait_for_job(
        &self,
        job_id: &str,
        cancel: &CancellationToken,
    ) -> Result<JobRecord, String> {
        let handle = {
            let mut table = self.lock();
            let Some(entry) = table.jobs.get_mut(job_id) else {
                return Err(format!("background job {job_id:?} not found"));
            };
            entry.handle.take()
        };
        if let Some(mut handle) = handle {
            tokio::select! {
                biased;
                _ = cancel.cancelled() => {
                    self.cancel_and_await_all().await;
                    let _ = handle.await;
                    return Err(format!("cancelled while waiting for background job {job_id:?}"));
                }
                _ = &mut handle => {}
            }
        }
        self.verify_owned(job_id)
    }

    /// Awaits all currently attached background job handles.
    pub async fn await_all_handles(&self) {
        let handles: Vec<JoinHandle<()>> = {
            let mut table = self.lock();
            table
                .jobs
                .values_mut()
                .filter_map(|e| e.handle.take())
                .collect()
        };
        for handle in handles {
            let _ = handle.await;
        }
    }

    /// Delivers at most ONE completion message per `Completed` job into `inbox` using the
    /// deterministic inbox ID `job-complete:<job_id>`. Cancelled jobs are never delivered.
    pub fn deliver_completed_into(&self, inbox: &mut InboxJournal) -> Vec<JobCompletion> {
        let mut table = self.lock();
        let mut delivered = Vec::new();
        for entry in table.jobs.values_mut() {
            if entry.record.state != JobState::Completed || entry.record.completion_delivered {
                continue;
            }
            let inbox_id = completion_inbox_id(&entry.record.id);
            if inbox.contains(&inbox_id) {
                entry.record.completion_delivered = true;
                continue;
            }
            let summary = entry
                .record
                .result_summary
                .clone()
                .unwrap_or_default();
            let payload = json!({
                "jobId": entry.record.id,
                "sessionId": entry.record.owner_session_id,
                "agent": entry.record.agent_name,
                "state": "completed",
                "result": summary,
            });
            if inbox.record_inbound(&inbox_id, Some(payload)) {
                delivered.push(JobCompletion {
                    job_id: entry.record.id.clone(),
                    owner_session_id: entry.record.owner_session_id.clone(),
                    agent_name: entry.record.agent_name.clone(),
                    inbox_id,
                    result_summary: summary,
                });
            }
            entry.record.completion_delivered = true;
        }
        delivered
    }
}

impl Drop for JobManager {
    fn drop(&mut self) {
        // Only cancel/abort when this is the final reference to the job table.
        if Arc::strong_count(&self.table) == 1 {
            let mut table = self.lock();
            for entry in table.jobs.values_mut() {
                if let Some(tok) = entry.cancel.take() {
                    tok.cancel();
                }
                if let Some(handle) = entry.handle.take() {
                    handle.abort();
                }
            }
        }
    }
}
