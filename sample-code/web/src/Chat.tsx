import { useEffect, useLayoutEffect, useReducer, useRef, useState } from "react";
import {
  ACTIVE,
  ApiError,
  cleanupHint,
  shouldAdopt,
  slotBusyMessage,
  getSession,
  listSessions,
  openEvents,
  respondInteraction,
  startSession,
  stopSession,
  listTemplates,
  startVerifiedRun,
  suggestTemplate,
  uploadFile,
  type InteractionReply,
  type Provider,
  type ScanStatus,
  type SessionSummary,
  type TemplateSummary,
} from "./api";
import { applyEvent, initialState, type InteractionView, type UiEvent, type UiState } from "./events";
import { StageList, VerifiedResultCard } from "./VerifiedRun";

interface Attachment {
  id: string;
  name: string;
  scanStatus: ScanStatus;
}

interface Props {
  providers: Provider[];
  selectedProviderId: string | null;
  onSelectProvider: (id: string) => void;
  onOpenProviders: () => void;
}

type RunAction = { type: "reset" } | { type: "event"; event: UiEvent };
const runReducer = (state: UiState, action: RunAction): UiState =>
  action.type === "reset" ? initialState : applyEvent(state, action.event);

export function Chat({ providers, selectedProviderId, onSelectProvider, onOpenProviders }: Props) {
  const [sessions, setSessions] = useState<SessionSummary[]>([]);
  const [sessionsError, setSessionsError] = useState<string | null>(null);
  const [activeId, setActiveId] = useState<string | null>(null);
  const [run, dispatch] = useReducer(runReducer, initialState);
  const [connectionError, setConnectionError] = useState<string | null>(null);
  const [prompt, setPrompt] = useState("");
  const [sending, setSending] = useState(false);
  const [actionError, setActionError] = useState<string | null>(null);
  // Interaction IDs we have answered or that the server rejected: controls stay disabled.
  const [locked, setLocked] = useState<string[]>([]);
  const [historyOpen, setHistoryOpen] = useState(false);
  const fileRef = useRef<HTMLInputElement>(null);
  const [detailsOpen, setDetailsOpen] = useState(false);
  // Verified-run mode: one conversation id binds uploads and runs; a selected template makes sends verified runs.
  // ponytail: randomUUID needs a secure context (loopback-only sample); fall back to getRandomValues if remote http is ever allowed.
  const [conversationId] = useState(() => crypto.randomUUID());
  const [templates, setTemplates] = useState<TemplateSummary[]>([]);
  const [templateId, setTemplateId] = useState("");
  const [attachments, setAttachments] = useState<Attachment[]>([]);
  const [suggestion, setSuggestion] = useState<string | null>(null);
  // The message text the user dismissed the suggestion for; a new text brings the suggestion back.
  const [dismissed, setDismissed] = useState<string | null>(null);

  const transcriptRef = useRef<HTMLDivElement>(null);
  const atBottomRef = useRef(true);
  const pendingRef = useRef<HTMLDivElement>(null);

  const refreshSessions = (adoptActive = false) =>
    listSessions()
      .then((list) => {
        setSessions(list);
        setSessionsError(null);
        // Reload during an active run or a pending cleanup: reattach to the newest run (list is newest first).
        if (adoptActive && shouldAdopt(list[0])) setActiveId((cur) => cur ?? list[0].id);
      })
      .catch((err: unknown) => setSessionsError(err instanceof Error ? err.message : "Could not load runs."));

  useEffect(() => {
    void refreshSessions(true);
    listTemplates().then(setTemplates).catch(() => setTemplates([])); // ACHL off answers 503: no picker
  }, []);

  // Free text with attachments: ask the deterministic matcher (no model call) for a template, after a short pause.
  useEffect(() => {
    const text = prompt.trim();
    if (!text || attachments.length === 0 || templateId !== "") {
      setSuggestion(null);
      return;
    }
    let stale = false;
    const timer = setTimeout(() => {
      suggestTemplate(text, attachments.map((a) => a.name.split(".").pop() ?? ""))
        .then((r) => { if (!stale) setSuggestion(r.templateId ?? null); })
        .catch(() => { if (!stale) setSuggestion(null); });
    }, 300);
    return () => {
      stale = true;
      clearTimeout(timer);
    };
  }, [prompt, attachments, templateId]);

  // After run.finished, cleanup may still be pending: poll the session until it is done.
  const [polledCleanup, setPolledCleanup] = useState<string | null>(null);
  const [polledReason, setPolledReason] = useState<string | null>(null);
  useEffect(() => {
    setPolledCleanup(null);
    setPolledReason(null);
    if (activeId === null || !run.finished || run.cleanup === "done") return;
    const id = activeId;
    let stopped = false;
    const timer = setInterval(() => {
      getSession(id)
        .then((s) => {
          if (stopped || !s.cleanup) return;
          setPolledCleanup(s.cleanup);
          setPolledReason(s.cleanupReason ?? null);
          if (s.cleanup === "done") {
            clearInterval(timer);
            void refreshSessions();
          }
        })
        .catch(() => undefined); // transient; try again on the next tick
    }, 3000);
    return () => {
      stopped = true;
      clearInterval(timer);
    };
  }, [activeId, run.finished, run.cleanup]);
  const cleanup = polledCleanup ?? run.cleanup;
  const cleanupPending = run.finished && cleanup !== "done";

  // Stream one run. Replays from seq 0 (or the last contiguous seq) and tails until run.finished.
  useEffect(() => {
    if (activeId === null) return;
    dispatch({ type: "reset" });
    setConnectionError(null);
    setActionError(null);
    setLocked([]);
    let closed = false;
    let source: EventSource | null = null;
    let cursor = 0;

    const connect = (after: number) => {
      cursor = after;
      source = openEvents(
        activeId,
        after,
        (event) => {
          if (closed || event.seq <= cursor) return; // duplicate
          if (event.seq > cursor + 1) {
            // Gap: stop applying and reopen from the last contiguous cursor.
            source?.close();
            connect(cursor);
            return;
          }
          cursor = event.seq;
          dispatch({ type: "event", event });
          if (event.type === "run.finished") {
            closed = true;
            setActionError(null);
            source?.close();
            void refreshSessions();
          }
        },
        (src) => {
          if (!closed && src.readyState === EventSource.CLOSED) {
            setConnectionError("The event stream closed. Reselect the run to reconnect.");
          }
        },
      );
    };
    connect(0);
    return () => {
      closed = true;
      source?.close();
    };
  }, [activeId]);

  // Keep the transcript pinned only while the reader is already at the bottom.
  useLayoutEffect(() => {
    const el = transcriptRef.current;
    if (el && atBottomRef.current) el.scrollTop = el.scrollHeight;
  }, [run.text, run.tools]);

  const pending: InteractionView[] = Object.values(run.interactions).filter(
    (i) => !run.finished && run.status !== "cleaning" && i.status === "pending" && !locked.includes(i.requestId),
  );
  const pendingKey = pending.map((i) => i.requestId).join(",");
  // Move focus to a newly pending response so the operator can act on it.
  useEffect(() => {
    if (pendingKey) pendingRef.current?.focus();
  }, [pendingKey]);

  const activeSession = sessions.find((s) => s.id === activeId);
  const cleanupNote = cleanupPending ? cleanupHint(polledReason ?? activeSession?.cleanupReason) : null;
  // Locked while sending, or while the selected run has not reached run.finished and the list still shows it active.
  const running = sending || cleanupPending || (activeId !== null && !run.finished && (activeSession === undefined || ACTIVE.has(activeSession.status)));
  const hasProvider = providers.length > 0 && selectedProviderId !== null;

  async function attach(files: File[]) {
    setActionError(null);
    for (const file of files) {
      try {
        const { id, scanStatus } = await uploadFile(file, conversationId);
        setAttachments((list) => [...list, { id, name: file.name, scanStatus }]);
      } catch (err) {
        setActionError(`Upload refused: ${err instanceof ApiError ? err.message : "request failed"}.`);
      }
    }
  }

  async function startVerified(tid: string, text: string) {
    if (!text || !selectedProviderId || running) return;
    setSending(true);
    setActionError(null);
    try {
      const { id } = await startVerifiedRun({
        conversationId,
        templateId: tid,
        providerId: selectedProviderId,
        params: { task: text },
        fileIds: attachments.map((a) => a.id),
      });
      setPrompt("");
      setAttachments([]);
      setSuggestion(null);
      setDismissed(null);
      setTemplateId(tid);
      setActiveId(id);
      void refreshSessions();
    } catch (err) {
      if (err instanceof ApiError && err.status === 409) {
        const list = await listSessions().catch(() => [] as SessionSummary[]);
        setActionError(slotBusyMessage(list));
      } else {
        setActionError(`Verified run not started: ${err instanceof ApiError ? err.message : "request failed"}.`);
      }
    } finally {
      setSending(false);
    }
  }

  async function send() {
    const text = prompt.trim();
    if (!text || !selectedProviderId || running) return;
    if (templateId !== "") return startVerified(templateId, text);
    setSending(true);
    setActionError(attachments.length > 0 ? "Attachments are only used by verified runs; they were cleared." : null);
    if (attachments.length > 0) setAttachments([]);
    try {
      const { id } = await startSession(selectedProviderId, text);
      setPrompt("");
      setActiveId(id);
      void refreshSessions();
    } catch (err) {
      if (err instanceof ApiError && err.status === 409) {
        // The newest run's pending-cleanup reason (if any) says why the slot is still taken.
        const list = await listSessions().catch(() => [] as SessionSummary[]);
        setActionError(slotBusyMessage(list));
      } else {
        setActionError("Could not start the run.");
      }
    } finally {
      setSending(false);
    }
  }

  async function stop() {
    if (activeId === null) return;
    setActionError(null);
    try {
      await stopSession(activeId);
    } catch {
      setActionError("Stop request failed. Try again.");
    }
  }

  async function reply(i: InteractionView, extra: Partial<InteractionReply>, decision: string) {
    if (activeId === null) return;
    setActionError(null);
    setLocked((l) => [...l, i.requestId]); // disable now so a double click cannot send twice
    try {
      await respondInteraction(activeId, { requestId: i.requestId, decision, ...extra });
    } catch (err) {
      if (err instanceof ApiError && err.status === 409) {
        if (err.message === "agent_reconnecting") {
          setLocked((l) => l.filter((id) => id !== i.requestId));
          setActionError("Agent reconnecting. Try your reply again once connected.");
        } else {
          setActionError(err.message === "not_live" ? "This run is no longer active." : "Already answered (another tab or expired).");
          void refreshSessions();
        }
      } else if (err instanceof ApiError && err.status === 502) {
        setActionError("Delivery uncertain: the reply was not confirmed, so the run will fail.");
      } else {
        setActionError("Reply failed. The request may still be pending.");
        setLocked((l) => l.filter((id) => id !== i.requestId));
      }
    }
  }

  const statusText = actionError ?? connectionError ?? (run.finished
      ? `Run finished: ${run.outcome ?? "unknown"}${cleanupPending ? `. Waiting for sandbox cleanup before a new run can start${cleanupNote ? `: ${cleanupNote}` : "."}` : ""}`
      : running
        ? "Run in progress."
        : "");

  return (
    <div className="chat">
      <div className="toolbar" role="toolbar" aria-label="Panels">
        <button type="button" aria-expanded={historyOpen} aria-controls="history-panel" onClick={() => setHistoryOpen((o) => !o)} className="narrow-only">
          History
        </button>
        <button type="button" aria-expanded={detailsOpen} aria-controls="details-panel" onClick={() => setDetailsOpen((o) => !o)} className="narrow-only">
          Run details
        </button>
      </div>

      <div className="columns">
        <aside id="history-panel" className={`panel side ${historyOpen ? "open" : ""}`} aria-label="Run history">
          <button type="button" onClick={() => { setActiveId(null); dispatch({ type: "reset" }); }}>
            New run
          </button>
          {sessionsError && <p role="alert">{sessionsError}</p>}
          {sessions.length === 0 && !sessionsError && <p className="muted">No runs yet.</p>}
          <ul className="list">
            {sessions.map((s) => (
              <li key={s.id}>
                <button
                  type="button"
                  className="history-item"
                  aria-current={s.id === activeId ? "true" : undefined}
                  onClick={() => setActiveId(s.id)}
                >
                  <span>{s.prompt}</span>
                  <span className="muted">{s.modelLabel ?? "model"} · {s.status}{s.outcome ? ` · ${s.outcome}` : ""}{s.cleanup ? ` · cleanup ${s.cleanup}` : ""}</span>
                </button>
              </li>
            ))}
          </ul>
        </aside>

        <section className="panel main" aria-label="Conversation">
          <div className="row">
            <label>
              Model
              {providers.length > 0 ? (
                <select
                  value={selectedProviderId ?? ""}
                  disabled={running}
                  onChange={(e) => onSelectProvider(e.target.value)}
                >
                  {providers.map((p) => (
                    <option key={p.id} value={p.id}>
                      {p.name} ({p.model})
                    </option>
                  ))}
                </select>
              ) : (
                <span>No provider configured. </span>
              )}
            </label>
            {providers.length === 0 && (
              <button type="button" onClick={onOpenProviders}>
                Add a provider
              </button>
            )}
          </div>

          <div
            className="transcript"
            ref={transcriptRef}
            tabIndex={0}
            aria-label="Transcript"
            onScroll={(e) => {
              const el = e.currentTarget;
              atBottomRef.current = el.scrollHeight - el.scrollTop - el.clientHeight < 24;
            }}
          >
            {activeSession && <p className="prompt"><strong>You:</strong> {activeSession.prompt}</p>}
            {run.text && <div className="answer">{run.text}</div>}
            {run.achlStages.length > 0 && <StageList stages={run.achlStages} />}
            {run.achlResult && activeId && <VerifiedResultCard runId={activeId} conversationId={conversationId} result={run.achlResult} />}
            {Object.values(run.interactions)
              .filter((i) => i.resolution === "expired")
              .map((i) => (
                <p key={i.requestId} className="muted">{i.summary}: expired — denied</p>
              ))}
            {Object.values(run.tools).map((t) => (
              <details key={t.toolCallId} className="tool">
                <summary>
                  {t.name} · {t.status}
                  {t.isError ? " · error" : ""}
                </summary>
                <p>{t.summary}</p>
                {t.preview && <pre>{t.preview}</pre>}
                {t.outputBytes !== undefined && <p>Output: {t.outputBytes} bytes{t.truncated ? " (truncated)" : ""}</p>}
                {t.exitCode !== undefined && <p>Exit code: {t.exitCode}</p>}
                {t.durationMs !== undefined && <p>Duration: {t.durationMs} ms</p>}
              </details>
            ))}
          </div>

          {pending.length > 0 && (
            <div className="pending" ref={pendingRef} tabIndex={-1} aria-label="Pending response">
              {pending.map((i) => (
                <InteractionCard key={i.requestId} interaction={i} onReply={(extra, decision) => void reply(i, extra, decision)} />
              ))}
            </div>
          )}

          {suggestion && dismissed !== prompt.trim() && !running && (
            <div className="suggestion" role="note">
              <p>ⓘ This matches the <strong>{suggestion}</strong> template.</p>
              <button type="button" onClick={() => void startVerified(suggestion, prompt.trim())}>
                Run verified
              </button>
              <button type="button" onClick={() => setDismissed(prompt.trim())}>
                Normal chat
              </button>
            </div>
          )}

          <form
            className="composer"
            onSubmit={(e) => {
              e.preventDefault();
              void send();
            }}
          >
            <div className="attachments">
              {templates.length > 0 && (
                <>
              <button type="button" disabled={running} onClick={() => fileRef.current?.click()}>
                📎 Attach
              </button>
              <input
                ref={fileRef}
                type="file"
                hidden
                multiple
                aria-label="Attach file"
                onChange={(e) => {
                  const files = Array.from(e.target.files ?? []);
                  e.target.value = ""; // allow the same file to be attached again
                  void attach(files);
                }}
              />
                </>
              )}
              {templates.length > 0 && (
                <label>
                  Template
                  <select value={templateId} onChange={(e) => setTemplateId(e.target.value)}>
                    <option value="">Normal chat (no template)</option>
                    {templates.map((t) => (
                      <option key={t.id} value={t.id}>
                        {t.id}
                      </option>
                    ))}
                  </select>
                </label>
              )}
              {attachments.length > 0 && (
                <ul aria-label="Attachments">
                  {attachments.map((a) => (
                    <li key={a.id}>
                      {a.name} · {a.scanStatus}{" "}
                      <button type="button" onClick={() => setAttachments((list) => list.filter((x) => x.id !== a.id))}>
                        Remove {a.name}
                      </button>
                    </li>
                  ))}
                </ul>
              )}
            </div>
            <label>
              Message
              <textarea
                value={prompt}
                onChange={(e) => setPrompt(e.target.value)}
                rows={3}
                disabled={!hasProvider || running}
                placeholder={hasProvider ? "Ask the agent" : "Add a provider to start a run"}
              />
            </label>
            <div className="actions">
              {cleanupPending ? (
                <button type="submit" disabled>
                  Send
                </button>
              ) : running ? (
                <button type="button" className="danger" onClick={() => void stop()}>
                  Stop
                </button>
              ) : (
                <button type="submit" disabled={!hasProvider || prompt.trim().length === 0}>
                  Send
                </button>
              )}
            </div>
          </form>
          <p role="status" aria-live="polite" className="status">{statusText}</p>
        </section>

        <aside id="details-panel" className={`panel side ${detailsOpen ? "open" : ""}`} aria-label="Run details">
          <h2>Sandbox</h2>
          <p>Outcome: {run.finished ? (run.outcome ?? "unknown") : "pending"}</p>
          <p>Cleanup: {cleanup ?? (run.finished ? "unknown" : "pending")}</p>
          {cleanupNote && <p>{cleanupNote}</p>}
          <p>Status: {run.status ?? "pending"}</p>
          <ol aria-label="Status timeline">
            {run.timeline.map((t) => (
              <li key={t.seq}>{t.status}</li>
            ))}
          </ol>
          {run.errorCode && <p>Error: {run.errorCode}</p>}
          {run.finished
            ? run.elapsedMs !== undefined && <p>Elapsed: {(run.elapsedMs / 1000).toFixed(1)} s</p>
            : activeSession?.createdAt && <Elapsed start={activeSession.createdAt} />}
          {run.harness && <section aria-label="Adaptive workflow">
            <h2>Workflow · {run.harness.family}</h2>
            <p aria-live="polite">{run.harness.stages.map(stage => stage.replaceAll("_", " ")).join(" → ")}</p>
            {run.harness.active != null && <p>Tools available: {run.harness.active} · deferred: {run.harness.deferred ?? "unknown"}</p>}
            {run.harness.requests != null && <>
              <p>Model requests: {run.harness.requests} · tool calls: {run.harness.calls ?? "unknown"}</p>
              {run.harness.semanticVerified != null && <p>Evidence review {run.harness.semanticVerified ? "passed" : "failed"} · reviewer calls: {run.harness.verificationCalls ?? "unknown"}</p>}
              <p>Tool errors: {run.harness.errors ?? "unknown"} · checks: {run.harness.checks ?? "unknown"} · repairs: {run.harness.repairs ?? "unknown"}</p>
            </>}
          </section>}
          <h2>Usage</h2>
          <p>Input tokens: {run.usage?.inputTokens ?? "unknown"}</p>
          <p>Output tokens: {run.usage?.outputTokens ?? "unknown"}</p>
          <h2>Plan</h2>
          <ul>
            {Object.values(run.plan).map((p) => (
              <li key={p.id}>{p.summary} · {p.status}</li>
            ))}
          </ul>
          <h2>Subagents</h2>
          <ul>
            {Object.values(run.subagents).map((s) => (
              <li key={s.id}>{s.summary} · {s.status}</li>
            ))}
          </ul>
        </aside>
      </div>
    </div>
  );
}

function Elapsed({ start }: { start: number }) {
  const [now, setNow] = useState(Date.now);
  useEffect(() => {
    const timer = setInterval(() => setNow(Date.now()), 1000);
    return () => clearInterval(timer);
  }, []);
  return <p>Elapsed: {Math.max(0, Math.floor((now - start) / 1000))} s</p>;
}

const KIND_LABEL: Record<string, string> = {
  permission: "Permission request",
  trust: "Trust request",
  confirm: "Confirmation",
  question: "Question",
};

function InteractionCard({
  interaction,
  onReply,
}: {
  interaction: InteractionView;
  onReply: (extra: Partial<InteractionReply>, decision: string) => void;
}) {
  const [text, setText] = useState("");
  const [picked, setPicked] = useState<string[]>([]);
  const choices = interaction.choices ?? [];
  const isQuestion = interaction.kind === "question";
  const multi = interaction.multiSelect === true;
  const freeText = interaction.allowFreeText === true;
  const label = KIND_LABEL[interaction.kind] ?? "Request";
  // A question may accept a choice, text or both.
  const missingAnswer = picked.length === 0 && (!freeText || !text.trim());
  const toggle = (id: string) => setPicked((p) => (p.includes(id) ? p.filter((x) => x !== id) : [...p, id]));
  return (
    <div className="interaction">
      <p>
        <strong>{label}:</strong> {interaction.summary}
      </p>
      {isQuestion ? (
        <form
          className="actions"
          onSubmit={(e) => {
            e.preventDefault();
            if (missingAnswer) return;
            onReply({ text: freeText && text ? text : undefined, selected: picked.length > 0 ? picked : undefined }, "submit");
          }}
        >
          {choices.length > 0 && (
            <fieldset>
              <legend>Choices</legend>
              {choices.map((c) =>
                multi ? (
                  <label key={c.id}>
                    <input type="checkbox" checked={picked.includes(c.id)} onChange={() => toggle(c.id)} />
                    {c.label}
                  </label>
                ) : (
                  <label key={c.id}>
                    <input type="radio" name={`q-${interaction.requestId}`} checked={picked[0] === c.id} onChange={() => setPicked([c.id])} />
                    {c.label}
                  </label>
                ),
              )}
            </fieldset>
          )}
          {freeText && (
            <label>
              Answer
              <input value={text} onChange={(e) => setText(e.target.value)} />
            </label>
          )}
          <button type="submit" disabled={missingAnswer}>
            Submit
          </button>
          <button type="button" onClick={() => onReply({}, "cancel")}>
            Cancel
          </button>
        </form>
      ) : choices.length > 0 ? (
        <div className="actions">
          {choices.map((c) => (
            <button key={c.id} type="button" onClick={() => onReply({ selected: [c.id] }, c.id)}>
              {c.label}
            </button>
          ))}
        </div>
      ) : (
        <div className="actions">
          {interaction.decisions.map((d) => (
            <button key={d} type="button" onClick={() => onReply({}, d)}>
              {d}
            </button>
          ))}
        </div>
      )}
    </div>
  );
}
