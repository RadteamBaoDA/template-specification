//! Single-owner WSS bridge supervisor: binds allocations, replays outbox frames,
//! enforces reset/expiry barriers, and isolates unit execution from socket I/O.

use std::future::Future;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use time::OffsetDateTime;
use tokio::sync::{mpsc, oneshot};
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;

use crate::{
    allocation::Allocation,
    engine::{Engine, Input, State},
    policy::Grant,
    replay::{Disposition, MAX_FRAME, Outbox, Replay, chunks, sha},
    transport::{self, Inbound},
    wire::{Action, ActionKind, Binding, Fault, Frame, MAX_FRAME_BYTES, Task},
};

pub use crate::transport::Config;

const CHANNEL_CAP: usize = 32;

#[derive(Clone, Debug)]
pub struct UnitStart {
    pub binding: Binding,
    pub task: Task,
    pub scope_key: String,
    pub manifest_id: String,
    pub deadline: OffsetDateTime,
}

#[derive(Clone, Debug)]
pub struct CandidateSubmission {
    pub candidate_id: String,
    pub bytes: Vec<u8>,
}

#[derive(Clone)]
pub struct UnitHandle {
    binding: Binding,
    tx: mpsc::Sender<UnitCommand>,
    cancel: CancellationToken,
}

impl UnitHandle {
    pub fn binding(&self) -> &Binding {
        &self.binding
    }

    pub fn cancel_token(&self) -> &CancellationToken {
        &self.cancel
    }

    pub async fn request_action(&self, action: Action) -> Result<Value, Fault> {
        let (reply_tx, reply_rx) = oneshot::channel();
        self.tx
            .send(UnitCommand::Action {
                binding: self.binding.clone(),
                action,
                reply: reply_tx,
            })
            .await
            .map_err(|_| Fault::Cancelled)?;
        reply_rx.await.map_err(|_| Fault::Cancelled)?
    }

    pub async fn submit_candidate(
        &self,
        candidate_id: impl Into<String>,
        bytes: Vec<u8>,
    ) -> Result<(), Fault> {
        let (reply_tx, reply_rx) = oneshot::channel();
        self.tx
            .send(UnitCommand::Submit {
                binding: self.binding.clone(),
                submission: CandidateSubmission {
                    candidate_id: candidate_id.into(),
                    bytes,
                },
                reply: reply_tx,
            })
            .await
            .map_err(|_| Fault::Cancelled)?;
        reply_rx.await.map_err(|_| Fault::Cancelled)?
    }
}

enum UnitCommand {
    Action {
        binding: Binding,
        action: Action,
        reply: oneshot::Sender<Result<Value, Fault>>,
    },
    Submit {
        binding: Binding,
        submission: CandidateSubmission,
        reply: oneshot::Sender<Result<(), Fault>>,
    },
}

struct PendingAction {
    request_id: String,
    reply: oneshot::Sender<Result<Value, Fault>>,
}

struct PendingSubmit {
    last_request_id: String,
    candidate_id: String,
    sha256: String,
    reply: oneshot::Sender<Result<(), Fault>>,
}

struct UnitSession {
    binding: Binding,
    engine: Engine,
    replay: Replay,
    outbox: Outbox,
    unit_cancel: CancellationToken,
    unit_task: Option<JoinHandle<()>>,
    next_request_num: u64,
    pending_action: Option<PendingAction>,
    pending_submit: Option<PendingSubmit>,
    plan_revision: u64,
    aborted: bool,
}

impl UnitSession {
    fn abort_and_drop(mut self) {
        self.unit_cancel.cancel();
        if let Some(handle) = self.unit_task.take() {
            handle.abort();
        }
        if let Some(pending) = self.pending_action.take() {
            let _ = pending.reply.send(Err(Fault::Cancelled));
        }
        if let Some(pending) = self.pending_submit.take() {
            let _ = pending.reply.send(Err(Fault::Cancelled));
        }
    }

    fn next_request_id(&mut self, prefix: &str) -> String {
        self.next_request_num += 1;
        format!(
            "{}-{}-{}",
            self.binding.job_id, prefix, self.next_request_num
        )
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ResetPayload {
    reset_id: String,
    job_id: String,
    epoch: u64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AckPayload {
    through: u64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ProgressPayload<'a> {
    stage: &'a str,
    explore_calls: u32,
    tool_calls: u32,
    plan_revision: u64,
}

pub async fn run(config: Config, cancel: CancellationToken) -> Result<(), Fault> {
    if let (Ok(api_url), Ok(cwd)) = (std::env::var("AGENT_API_URL"), std::env::var("AGENT_CWD"))
        && !api_url.trim().is_empty()
    {
        let model_id = std::env::var("AGENT_MODEL").unwrap_or_else(|_| "default".into());
        let api_key = std::env::var("AGENT_API_KEY").ok();
        let ca_file = std::env::var("AGENT_API_CA_FILE")
            .ok()
            .filter(|s| !s.trim().is_empty())
            .map(std::path::PathBuf::from);
        return run_with_handler(config, cancel, move |handle| {
            let api_url = api_url.clone();
            let cwd = std::path::PathBuf::from(cwd.clone());
            let model_id = model_id.clone();
            let api_key = api_key.clone();
            let ca_file = ca_file.clone();
            async move {
                let unit_cancel = handle.cancel_token().clone();
                let job_id = handle.binding().job_id.clone();
                let msgs = tokio::task::spawn_blocking(move || {
                    let mut h_cfg = crate::harness::HarnessConfig {
                        cwd,
                        ..Default::default()
                    };
                    h_cfg.model = crate::agent::prompt::SystemPromptModel {
                        id: model_id.clone(),
                        name: model_id.clone(),
                        provider: "openai-compatible".into(),
                    };
                    let mut harness =
                        crate::harness::Harness::new(h_cfg).map_err(|_| Fault::Invalid)?;
                    let mut p_cfg = crate::provider::OpenAiCompatibleConfig::new(api_url, model_id);
                    p_cfg.api_key = api_key;
                    p_cfg.ca_file = ca_file;
                    p_cfg.apply_all_timeout_env().map_err(|_| Fault::Invalid)?;
                    let mut provider = crate::provider::OpenAiCompatibleProvider::new(p_cfg);
                    let prompt = format!("Execute unit {job_id}");
                    let rt = tokio::runtime::Builder::new_current_thread()
                        .enable_all()
                        .build()
                        .map_err(|_| Fault::Transport)?;
                    rt.block_on(harness.prompt(&prompt, &mut provider, None, unit_cancel))
                        .map_err(|_| Fault::Protocol)
                })
                .await
                .map_err(|_| Fault::Cancelled)??;
                let summary = serde_json::to_vec(&msgs).map_err(|_| Fault::Invalid)?;
                let cand_id = format!("cand-{}", handle.binding().job_id);
                handle.submit_candidate(cand_id, summary).await
            }
        })
        .await;
    }
    run_with_handler(config, cancel, |handle| async move {
        handle.cancel_token().cancelled().await;
        Ok(())
    })
    .await
}

pub async fn run_with_handler<F, Fut>(
    config: Config,
    cancel: CancellationToken,
    mut handler: F,
) -> Result<(), Fault>
where
    F: FnMut(UnitHandle) -> Fut + Send,
    Fut: Future<Output = Result<(), Fault>> + Send + 'static,
{
    let transport_cancel = cancel.child_token();
    let (incoming_tx, mut incoming_rx) = mpsc::channel::<Inbound>(CHANNEL_CAP);
    let (outgoing_tx, outgoing_rx) = mpsc::channel::<Vec<u8>>(CHANNEL_CAP);

    let transport_task = tokio::spawn(transport::run(
        config.clone(),
        transport_cancel.clone(),
        incoming_tx,
        outgoing_rx,
    ));

    let (unit_cmd_tx, mut unit_cmd_rx) = mpsc::channel::<UnitCommand>(CHANNEL_CAP);

    let mut allocation = Allocation::new();
    let mut unit: Option<UnitSession> = None;
    let mut last_reset: Option<(String, String, u64, Vec<u8>)> = None;
    let mut connected = false;

    let result = loop {
        let expires = allocation.expires();
        let expiry_fut = async move {
            match expires {
                Some(deadline) => tokio::time::sleep_until(deadline).await,
                None => std::future::pending::<()>().await,
            }
        };
        tokio::pin!(expiry_fut);

        tokio::select! {
            biased;
            _ = cancel.cancelled() => {
                break Err(Fault::Cancelled);
            }
            _ = &mut expiry_fut => {
                break Err(Fault::Stale);
            }
            inbound = incoming_rx.recv() => {
                match inbound {
                    None => {
                        break Err(Fault::Transport);
                    }
                    Some(Inbound::Connected) => {
                        connected = true;
                        let hello = build_hello(&config, unit.as_ref())?;
                        if !send_frame(&outgoing_tx, hello, &cancel).await {
                            break Err(Fault::Cancelled);
                        }
                        if let Some(session) = unit.as_ref() {
                            for frame in session.outbox.pending() {
                                if !send_frame(&outgoing_tx, frame.to_vec(), &cancel).await {
                                    break;
                                }
                            }
                        }
                    }
                    Some(Inbound::Disconnected) => {
                        connected = false;
                    }
                    Some(Inbound::Data(raw)) => {
                        let frame = match crate::wire::decode(&raw) {
                            Ok(frame) => frame,
                            Err(fault) => break Err(fault),
                        };
                        if frame.allocation_id != config.allocation_id
                            || frame.generation != config.generation
                        {
                            break Err(Fault::Stale);
                        }
                        match frame.kind.as_str() {
                            "shutdown" => {
                                break Ok(());
                            }
                            "heartbeat" => {
                                let hb = build_heartbeat(&config, unit.as_ref())?;
                                if connected && !send_frame(&outgoing_tx, hb, &cancel).await {
                                    break Err(Fault::Cancelled);
                                }
                            }
                            "reset" => {
                                let reset: ResetPayload = match serde_json::from_value(frame.payload) {
                                    Ok(parsed) => parsed,
                                    Err(_) => break Err(Fault::Invalid),
                                };
                                if let Some((ref r_id, ref j_id, ep, ref cached)) = last_reset
                                    && r_id == &reset.reset_id
                                    && j_id == &reset.job_id
                                    && ep == reset.epoch
                                {
                                    if connected && !send_frame(&outgoing_tx, cached.clone(), &cancel).await {
                                        break Err(Fault::Cancelled);
                                    }
                                    continue;
                                }
                                if let Err(fault) = allocation.dispatch_reset(
                                    &reset.reset_id,
                                    &reset.job_id,
                                    reset.epoch,
                                ) {
                                    break Err(fault);
                                }
                                if let Some(old) = unit.take() {
                                    old.abort_and_drop();
                                }
                                let reply = build_reset_done(
                                    &config,
                                    &reset.reset_id,
                                    &reset.job_id,
                                    reset.epoch,
                                )?;
                                last_reset = Some((
                                    reset.reset_id,
                                    reset.job_id,
                                    reset.epoch,
                                    reply.clone(),
                                ));
                                if connected && !send_frame(&outgoing_tx, reply, &cancel).await {
                                    break Err(Fault::Cancelled);
                                }
                            }
                            "init" => {
                                let init = match frame.init(OffsetDateTime::now_utc()) {
                                    Ok(init) => init,
                                    Err(fault) => break Err(fault),
                                };
                                let binding = match frame.binding() {
                                    Ok(binding) => binding,
                                    Err(fault) => break Err(fault),
                                };
                                if let Err(fault) = allocation.bind(binding.clone(), &init.scope_key) {
                                    break Err(fault);
                                }
                                let grant = match Grant::new(
                                    binding.clone(),
                                    init.task,
                                    init.deadline,
                                    allowed_actions_for(init.task),
                                ) {
                                    Ok(grant) => grant,
                                    Err(fault) => break Err(fault),
                                };
                                let engine = match Engine::new(grant) {
                                    Ok(engine) => engine,
                                    Err(fault) => break Err(fault),
                                };
                                let mut replay = Replay::default();
                                if let Err(fault) = replay.accept(1, sha256_bytes(&raw)) {
                                    break Err(fault);
                                }
                                let mut outbox = Outbox::default();
                                let req_id = frame.request_id.clone().unwrap_or_else(|| "init".into());
                                let ready_frame = build_job_frame(
                                    &binding,
                                    "ready",
                                    outbox.next_seq(),
                                    &req_id,
                                    json!({
                                        "manifestId": init.manifest_id,
                                        "task": init.task,
                                    }),
                                )?;
                                if let Err(fault) = outbox.push(ready_frame.clone()) {
                                    break Err(fault);
                                }
                                let unit_cancel = cancel.child_token();
                                let handle = UnitHandle {
                                    binding: binding.clone(),
                                    tx: unit_cmd_tx.clone(),
                                    cancel: unit_cancel.clone(),
                                };
                                let fut = handler(handle);
                                let unit_task = tokio::spawn(async move {
                                    let _ = fut.await;
                                });
                                let mut session = UnitSession {
                                    binding: binding.clone(),
                                    engine,
                                    replay,
                                    outbox,
                                    unit_cancel,
                                    unit_task: Some(unit_task),
                                    next_request_num: 0,
                                    pending_action: None,
                                    pending_submit: None,
                                    plan_revision: 0,
                                    aborted: false,
                                };
                                if connected && !send_frame(&outgoing_tx, ready_frame, &cancel).await {
                                    session.abort_and_drop();
                                    break Err(Fault::Cancelled);
                                }
                                let ack = build_job_frame(
                                    &binding,
                                    "ack",
                                    session.outbox.next_seq(),
                                    &req_id,
                                    json!({ "through": session.replay.through() }),
                                )?;
                                // Do not enqueue ack in outbox per FR-BRG-05 ("Do not acknowledge an ack alone").
                                if connected && !send_frame(&outgoing_tx, ack, &cancel).await {
                                    session.abort_and_drop();
                                    break Err(Fault::Cancelled);
                                }
                                let progress = build_progress_frame(
                                    &mut session,
                                    "ready",
                                )?;
                                if connected && !send_frame(&outgoing_tx, progress, &cancel).await {
                                    session.abort_and_drop();
                                    break Err(Fault::Cancelled);
                                }
                                unit = Some(session);
                            }
                            "ack" => {
                                let Ok(binding) = frame.binding() else {
                                    break Err(Fault::Invalid);
                                };
                                let Some(session) = unit.as_mut() else {
                                    continue;
                                };
                                if session.binding != binding {
                                    continue;
                                }
                                let Ok(ack) = serde_json::from_value::<AckPayload>(frame.payload) else {
                                    break Err(Fault::Invalid);
                                };
                                if let Err(fault) = session.outbox.ack(ack.through) {
                                    break Err(fault);
                                }
                            }
                            "abort" => {
                                let Ok(binding) = frame.binding() else {
                                    break Err(Fault::Invalid);
                                };
                                let Some(session) = unit.as_mut() else {
                                    continue;
                                };
                                if session.binding != binding {
                                    continue;
                                }
                                session.aborted = true;
                                session.unit_cancel.cancel();
                                let _ = session.engine.step(Input::Cancel);
                                if let Some(pending) = session.pending_action.take() {
                                    let _ = pending.reply.send(Err(Fault::Cancelled));
                                }
                                if let Some(pending) = session.pending_submit.take() {
                                    let _ = pending.reply.send(Err(Fault::Cancelled));
                                }
                            }
                            "result" => {
                                let Ok(binding) = frame.binding() else {
                                    break Err(Fault::Invalid);
                                };
                                let Some(session) = unit.as_mut() else {
                                    // Stale result after reset/no active job: ignore without mutating state.
                                    continue;
                                };
                                if session.binding != binding {
                                    // Stale result from a prior job/epoch: ignore without mutating current unit.
                                    continue;
                                }
                                let seq = match frame.seq {
                                    Some(seq) => seq,
                                    None => break Err(Fault::Invalid),
                                };
                                match session.replay.accept(seq, sha256_bytes(&raw)) {
                                    Ok(Disposition::Duplicate) => {
                                        let ack_req = frame.request_id.as_deref().unwrap_or("dup");
                                        let ack = build_job_frame(
                                            &session.binding,
                                            "ack",
                                            session.outbox.next_seq(),
                                            ack_req,
                                            json!({ "through": session.replay.through() }),
                                        )?;
                                        if connected && !send_frame(&outgoing_tx, ack, &cancel).await {
                                            break Err(Fault::Cancelled);
                                        }
                                        continue;
                                    }
                                    Ok(Disposition::New) => {}
                                    Err(fault) => break Err(fault),
                                }

                                let ack_req = frame.request_id.as_deref().unwrap_or("result");
                                let ack = build_job_frame(
                                    &session.binding,
                                    "ack",
                                    session.outbox.next_seq(),
                                    ack_req,
                                    json!({ "through": session.replay.through() }),
                                )?;
                                if connected && !send_frame(&outgoing_tx, ack, &cancel).await {
                                    break Err(Fault::Cancelled);
                                }

                                let req_id = frame.request_id.as_deref().unwrap_or("");
                                if let Some(pending) = session.pending_submit.take() {
                                    if pending.last_request_id == req_id {
                                        let accepted = frame.payload.get("accepted").and_then(Value::as_bool) == Some(true);
                                        let cid = frame.payload.get("candidateId").and_then(Value::as_str);
                                        let digest = frame.payload.get("sha256").and_then(Value::as_str);
                                        if accepted
                                            && cid == Some(pending.candidate_id.as_str())
                                            && digest == Some(pending.sha256.as_str())
                                        {
                                            let _ = session.engine.step(Input::Context);
                                            let _ = session.engine.step(Input::Generated);
                                            if let Err(fault) = session.engine.step(Input::Receipt) {
                                                let _ = pending.reply.send(Err(fault));
                                                continue;
                                            }
                                            if let Err(fault) = allocation.settle(&session.binding) {
                                                let _ = pending.reply.send(Err(fault));
                                                continue;
                                            }
                                            let progress = build_progress_frame(session, "settled")?;
                                            if connected && !send_frame(&outgoing_tx, progress, &cancel).await {
                                                break Err(Fault::Cancelled);
                                            }
                                            let _ = pending.reply.send(Ok(()));
                                        } else {
                                            let _ = pending.reply.send(Err(Fault::Denied));
                                        }
                                        continue;
                                    }
                                    session.pending_submit = Some(pending);
                                }

                                if let Some(pending) = session.pending_action.take() {
                                    if pending.request_id == req_id {
                                        let evidence: Vec<String> = frame
                                            .payload
                                            .get("evidenceIds")
                                            .and_then(Value::as_array)
                                            .into_iter()
                                            .flatten()
                                            .filter_map(|v| v.as_str().map(ToOwned::to_owned))
                                            .collect();
                                        let step_res = session.engine.step(Input::Result(evidence));
                                        match step_res {
                                            Ok(_) => {
                                                let _ = pending.reply.send(Ok(frame.payload));
                                            }
                                            Err(fault) => {
                                                let _ = pending.reply.send(Err(fault));
                                            }
                                        }
                                        continue;
                                    }
                                    session.pending_action = Some(pending);
                                }
                            }
                            _ => break Err(Fault::Invalid),
                        }
                    }
                }
            }
            cmd = unit_cmd_rx.recv(), if connected && unit.as_ref().is_some_and(|u| !u.aborted) => {
                let Some(cmd) = cmd else {
                    continue;
                };
                let Some(session) = unit.as_mut() else {
                    continue;
                };
                match cmd {
                    UnitCommand::Action { binding, action, reply } => {
                        if session.binding != binding || session.pending_action.is_some() || session.pending_submit.is_some() {
                            let _ = reply.send(Err(Fault::Stale));
                            continue;
                        }
                        if session.engine.state() == State::Ready
                            && let Err(fault) = session.engine.step(Input::Explore)
                        {
                            let _ = reply.send(Err(fault));
                            continue;
                        }
                        if let Err(fault) = session.engine.step(Input::Action(action.clone())) {
                            let _ = reply.send(Err(fault));
                            continue;
                        }
                        let req_id = session.next_request_id("act");
                        let seq = session.outbox.next_seq();
                        let frame_bytes = build_job_frame(
                            &session.binding,
                            "action",
                            seq,
                            &req_id,
                            serde_json::to_value(&action).map_err(|_| Fault::Invalid)?,
                        )?;
                        if let Err(fault) = session.outbox.push(frame_bytes.clone()) {
                            let _ = reply.send(Err(fault));
                            continue;
                        }
                        if !send_frame(&outgoing_tx, frame_bytes, &cancel).await {
                            let _ = reply.send(Err(Fault::Cancelled));
                            break Err(Fault::Cancelled);
                        }
                        session.pending_action = Some(PendingAction {
                            request_id: req_id,
                            reply,
                        });
                    }
                    UnitCommand::Submit { binding, submission, reply } => {
                        if session.binding != binding || session.pending_action.is_some() || session.pending_submit.is_some() {
                            let _ = reply.send(Err(Fault::Stale));
                            continue;
                        }
                        if session.engine.state() == State::Ready
                            && let Err(fault) = session.engine.step(Input::Explore)
                        {
                            let _ = reply.send(Err(fault));
                            continue;
                        }
                        if let Err(fault) = session.engine.step(Input::Action(Action::Submit)) {
                            let _ = reply.send(Err(fault));
                            continue;
                        }
                        let digest = sha(&submission.bytes);
                        let part_iter = match chunks(&submission.candidate_id, &submission.bytes) {
                            Ok(iter) => iter,
                            Err(fault) => {
                                let _ = reply.send(Err(fault));
                                continue;
                            }
                        };
                        let parts: Vec<_> = part_iter.collect();
                        let mut last_req_id = String::new();
                        let mut failed = None;
                        for part in parts {
                            let req_id = session.next_request_id("sub");
                            last_req_id = req_id.clone();
                            let seq = session.outbox.next_seq();
                            let payload = serde_json::to_value(&part).map_err(|_| Fault::Invalid)?;
                            let frame_bytes = build_job_frame(
                                &session.binding,
                                "submit",
                                seq,
                                &req_id,
                                payload,
                            )?;
                            if frame_bytes.len() > MAX_FRAME {
                                failed = Some(Fault::Limit);
                                break;
                            }
                            if let Err(fault) = session.outbox.push(frame_bytes.clone()) {
                                failed = Some(fault);
                                break;
                            }
                            if !send_frame(&outgoing_tx, frame_bytes, &cancel).await {
                                failed = Some(Fault::Cancelled);
                                break;
                            }
                        }
                        if let Some(fault) = failed {
                            let _ = reply.send(Err(fault.clone()));
                            if fault == Fault::Cancelled {
                                break Err(Fault::Cancelled);
                            }
                            continue;
                        }
                        session.pending_submit = Some(PendingSubmit {
                            last_request_id: last_req_id,
                            candidate_id: submission.candidate_id,
                            sha256: digest,
                            reply,
                        });
                    }
                }
            }
        }
    };

    if let Some(old) = unit.take() {
        old.abort_and_drop();
    }
    transport_cancel.cancel();
    drop(outgoing_tx);
    let transport_res = transport_task.await;

    match result {
        Ok(()) => Ok(()),
        Err(Fault::Transport) => {
            if let Ok(Err(fault)) = transport_res {
                Err(fault)
            } else {
                Err(Fault::Transport)
            }
        }
        Err(fault) => Err(fault),
    }
}

async fn send_frame(
    outgoing_tx: &mpsc::Sender<Vec<u8>>,
    frame: Vec<u8>,
    cancel: &CancellationToken,
) -> bool {
    tokio::select! {
        biased;
        _ = cancel.cancelled() => false,
        res = outgoing_tx.send(frame) => res.is_ok(),
    }
}

fn allowed_actions_for(task: Task) -> Vec<ActionKind> {
    let mut allowed = vec![
        ActionKind::SearchCode,
        ActionKind::ReadRange,
        ActionKind::GraphNeighbors,
        ActionKind::UpdatePlan,
        ActionKind::Submit,
    ];
    match task {
        Task::Wiki => {}
        Task::Document => allowed.push(ActionKind::SearchKb),
        Task::Patch => allowed.push(ActionKind::ProposeEdit),
    }
    allowed
}

fn sha256_bytes(bytes: &[u8]) -> [u8; 32] {
    Sha256::digest(bytes).into()
}

fn serialize_frame(frame: &Frame) -> Result<Vec<u8>, Fault> {
    let bytes = serde_json::to_vec(frame).map_err(|_| Fault::Invalid)?;
    if bytes.len() > MAX_FRAME_BYTES {
        return Err(Fault::Limit);
    }
    Ok(bytes)
}

fn build_hello(config: &Config, unit: Option<&UnitSession>) -> Result<Vec<u8>, Fault> {
    let payload = match unit {
        Some(session) => json!({
            "lastAck": session.replay.through(),
            "binding": session.binding,
        }),
        None => json!({}),
    };
    serialize_frame(&Frame {
        v: 1,
        kind: "hello".into(),
        allocation_id: config.allocation_id.clone(),
        generation: config.generation,
        run_id: None,
        job_id: None,
        epoch: None,
        seq: None,
        request_id: None,
        payload,
    })
}

fn build_heartbeat(config: &Config, unit: Option<&UnitSession>) -> Result<Vec<u8>, Fault> {
    let payload = match unit {
        Some(session) => json!({ "lastAck": session.replay.through() }),
        None => json!({}),
    };
    serialize_frame(&Frame {
        v: 1,
        kind: "heartbeat".into(),
        allocation_id: config.allocation_id.clone(),
        generation: config.generation,
        run_id: None,
        job_id: None,
        epoch: None,
        seq: None,
        request_id: None,
        payload,
    })
}

fn build_reset_done(
    config: &Config,
    reset_id: &str,
    job_id: &str,
    epoch: u64,
) -> Result<Vec<u8>, Fault> {
    serialize_frame(&Frame {
        v: 1,
        kind: "reset_done".into(),
        allocation_id: config.allocation_id.clone(),
        generation: config.generation,
        run_id: None,
        job_id: None,
        epoch: None,
        seq: None,
        request_id: None,
        payload: json!({
            "resetId": reset_id,
            "jobId": job_id,
            "epoch": epoch,
        }),
    })
}

fn build_job_frame(
    binding: &Binding,
    kind: &str,
    seq: u64,
    request_id: &str,
    payload: Value,
) -> Result<Vec<u8>, Fault> {
    serialize_frame(&Frame {
        v: 1,
        kind: kind.into(),
        allocation_id: binding.allocation_id.clone(),
        generation: binding.generation,
        run_id: Some(binding.run_id.clone()),
        job_id: Some(binding.job_id.clone()),
        epoch: Some(binding.epoch),
        seq: Some(seq),
        request_id: Some(request_id.into()),
        payload,
    })
}

fn build_progress_frame(session: &mut UnitSession, stage: &str) -> Result<Vec<u8>, Fault> {
    let payload = serde_json::to_value(ProgressPayload {
        stage,
        explore_calls: session.engine.explore_calls(),
        tool_calls: session.engine.tool_calls(),
        plan_revision: session.plan_revision,
    })
    .map_err(|_| Fault::Invalid)?;
    let req_id = session.next_request_id("prog");
    build_job_frame(
        &session.binding,
        "progress",
        session.outbox.next_seq(),
        &req_id,
        payload,
    )
}
