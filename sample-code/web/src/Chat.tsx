import { useEffect, useLayoutEffect, useReducer, useRef, useState } from "react";
import {
  ApiError,
  listSessions,
  openEvents,
  respondInteraction,
  startSession,
  stopSession,
  type InteractionReply,
  type Provider,
  type SessionSummary,
} from "./api";
import { applyEvent, initialState, type InteractionView, type UiEvent, type UiState } from "./events";

interface Props {
  providers: Provider[];
  selectedProviderId: string | null;
  onSelectProvider: (id: string) => void;
  onOpenProviders: () => void;
}

type RunAction = { type: "reset" } | { type: "event"; event: UiEvent };
const runReducer = (state: UiState, action: RunAction): UiState =>
  action.type === "reset" ? initialState : applyEvent(state, action.event);

const ACTIVE = new Set(["starting", "running", "waiting", "cleaning"]);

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
  const [detailsOpen, setDetailsOpen] = useState(false);

  const transcriptRef = useRef<HTMLDivElement>(null);
  const atBottomRef = useRef(true);
  const pendingRef = useRef<HTMLDivElement>(null);

  const refreshSessions = () =>
    listSessions()
      .then((list) => {
        setSessions(list);
        setSessionsError(null);
      })
      .catch((err: unknown) => setSessionsError(err instanceof Error ? err.message : "Could not load runs."));

  useEffect(() => {
    void refreshSessions();
  }, []);

  // Stream one run. Replays from seq 0 (or the last contiguous seq) and tails until run.finished.
  useEffect(() => {
    if (activeId === null) return;
    dispatch({ type: "reset" });
    setConnectionError(null);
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
    (i) => i.status === "pending" && !locked.includes(i.requestId),
  );
  const pendingKey = pending.map((i) => i.requestId).join(",");
  // Move focus to a newly pending response so the operator can act on it.
  useEffect(() => {
    if (pendingKey) pendingRef.current?.focus();
  }, [pendingKey]);

  const activeSession = sessions.find((s) => s.id === activeId);
  // Locked while sending, or while the selected run has not reached run.finished and the list still shows it active.
  const running = sending || (activeId !== null && !run.finished && (activeSession === undefined || ACTIVE.has(activeSession.status)));
  const hasProvider = providers.length > 0 && selectedProviderId !== null;

  async function send() {
    const text = prompt.trim();
    if (!text || !selectedProviderId || running) return;
    setSending(true);
    setActionError(null);
    try {
      const { id } = await startSession(selectedProviderId, text);
      setPrompt("");
      setActiveId(id);
      void refreshSessions();
    } catch (err) {
      setActionError(
        err instanceof ApiError && err.status === 409
          ? "A run is already active. Wait for it to finish."
          : "Could not start the run.",
      );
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
    setLocked((l) => [...l, i.requestId]); // disable now so a double click cannot send twice
    try {
      await respondInteraction(activeId, { requestId: i.requestId, decision, ...extra });
    } catch (err) {
      if (!(err instanceof ApiError && err.status === 409)) {
        setActionError("Reply failed. The request may still be pending.");
        setLocked((l) => l.filter((id) => id !== i.requestId));
      }
    }
  }

  const statusText = actionError ?? connectionError ?? (run.finished ? `Run finished: ${run.outcome ?? "unknown"}` : running ? "Run in progress." : "");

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
                  <span className="muted">{s.modelLabel ?? "model"} · {s.status}</span>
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
            {Object.values(run.tools).map((t) => (
              <details key={t.toolCallId} className="tool">
                <summary>
                  {t.name} · {t.status}
                  {t.isError ? " · error" : ""}
                </summary>
                <p>{t.summary}</p>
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

          <form
            className="composer"
            onSubmit={(e) => {
              e.preventDefault();
              void send();
            }}
          >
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
              {running ? (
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
          <p>Cleanup: {run.cleanup ?? (run.finished ? "unknown" : "pending")}</p>
          {run.errorCode && <p>Error: {run.errorCode}</p>}
          {run.elapsedMs !== undefined && <p>Elapsed: {(run.elapsedMs / 1000).toFixed(1)} s</p>}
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

function InteractionCard({
  interaction,
  onReply,
}: {
  interaction: InteractionView;
  onReply: (extra: Partial<InteractionReply>, decision: string) => void;
}) {
  const [text, setText] = useState("");
  const decision = interaction.decisions[0] ?? "answer";
  const choices = interaction.choices ?? [];
  return (
    <div className="interaction">
      <p>
        <strong>{interaction.kind === "permission" ? "Permission request" : "Question"}:</strong> {interaction.summary}
      </p>
      {interaction.kind === "permission" ? (
        <div className="actions">
          {interaction.decisions.map((d) => (
            <button key={d} type="button" onClick={() => onReply({}, d)}>
              {d}
            </button>
          ))}
        </div>
      ) : choices.length > 0 ? (
        <div className="actions">
          {choices.map((c) => (
            <button key={c} type="button" onClick={() => onReply({ selected: c }, decision)}>
              {c}
            </button>
          ))}
        </div>
      ) : (
        <form
          className="actions"
          onSubmit={(e) => {
            e.preventDefault();
            onReply({ text }, decision);
          }}
        >
          <label>
            Answer
            <input value={text} onChange={(e) => setText(e.target.value)} />
          </label>
          <button type="submit" disabled={text.trim().length === 0}>
            Send answer
          </button>
        </form>
      )}
    </div>
  );
}
