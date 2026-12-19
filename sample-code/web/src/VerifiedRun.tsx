import { useState } from "react";
import { ApiError, downloadFile, sendFeedback, type FeedbackReason, type Vote } from "./api";
import type { AchlFile, AchlResult } from "./events";

// Fixed wording (spec §4.4). Checks prove structure only; the card never claims business or legal correctness.
export const DISCLAIMER = "Checks prove structure, not business or legal correctness";
export const NAMES_NOT_CHECKED = "names_not_checked";
const NOT_CHECKED_PREFIX = "NOT_CHECKED:";

export const STATUS_TEXT: Record<string, string> = { verified: "Verified", incomplete: "Incomplete", failed: "Failed", cancelled: "Cancelled" };
const VERDICT_TEXT: Record<string, string> = { pass: "passed", fail: "failed", unavailable: "unavailable" };
export const SCAN_TEXT: Record<string, string> = {
  clean: "Clean",
  pii_warn: "Personal data found: confirm to download",
  pending: "Scanning",
  secret_blocked: "Blocked: secret found",
  scan_failed: "Scan failed",
};
const REASONS: { value: FeedbackReason; label: string }[] = [
  { value: "wrong_result", label: "Wrong result" },
  { value: "missing_part", label: "Missing part" },
  { value: "bad_format", label: "Bad format" },
  { value: "other", label: "Other" },
];

/** Unknown statuses read as incomplete, matching the backend view model. */
export const headline = (status: string): string => STATUS_TEXT[status] ?? "Incomplete";

export function limitationText(limitation: string): string {
  if (limitation === NAMES_NOT_CHECKED) return "Names not checked";
  if (limitation.startsWith(NOT_CHECKED_PREFIX)) return `Not checked: ${limitation.slice(NOT_CHECKED_PREFIX.length)}`;
  return "Other limitation reported by the checker"; // checker prose is never shown verbatim
}

/** clean downloads; pii_warn asks first; pending cannot be downloaded. A blocked or failed scan is still attempted:
 * an admin may have released it, and the backend answers 403 scan_blocked when not (M-8). */
export function downloadState(scanStatus: string): "download" | "confirm" | "disabled" {
  if (scanStatus === "clean" || scanStatus === "secret_blocked" || scanStatus === "scan_failed") return "download";
  if (scanStatus === "pii_warn") return "confirm";
  return "disabled";
}

/** The card's dynamic text (status, checks, limitations). The fixed DISCLAIMER is rendered separately. */
export function resultText(r: AchlResult): string {
  return [
    headline(r.status),
    ...r.checks.map((c) => `${c.checkId} ${VERDICT_TEXT[c.verdict] ?? "unavailable"}`),
    ...r.limitations.map(limitationText),
    ...r.files.map((f) => SCAN_TEXT[f.scanStatus] ?? "Unavailable"),
  ].join("\n");
}

/** Stage names as they arrive (achl.stage), in order. */
export function StageList({ stages }: { stages: string[] }) {
  return (
    <ol aria-label="Verified run stages" className="stages">
      {stages.map((s, i) => (
        <li key={`${s}-${i}`}>{s}</li>
      ))}
    </ol>
  );
}

export function VerifiedResultCard({ runId, conversationId, result }: { runId: string; conversationId: string; result: AchlResult }) {
  // The run's own id (it survives remounts and history); the chat's id only covers a result without one.
  const owner = result.conversationId ?? conversationId;
  return (
    <section className="verified-card" aria-label="Verified result">
      <p>
        <strong>{headline(result.status)}</strong>
        {result.releaseId && <span className="muted"> · release {result.releaseId}</span>}
      </p>
      {result.checks.length > 0 && (
        <ul aria-label="Checks">
          {result.checks.map((c) => (
            <li key={c.checkId}>
              {c.checkId}: {VERDICT_TEXT[c.verdict] ?? "unavailable"}
            </li>
          ))}
        </ul>
      )}
      {result.limitations.length > 0 && (
        <ul aria-label="Limitations">
          {result.limitations.map((l, i) => (
            <li key={`${l}-${i}`}>{limitationText(l)}</li>
          ))}
        </ul>
      )}
      {result.files.length > 0 && (
        <ul aria-label="Outputs">
          {result.files.map((f) => (
            <FileRow key={f.id} file={f} conversationId={owner} />
          ))}
        </ul>
      )}
      <p className="muted">{DISCLAIMER}</p>
      <Feedback runId={runId} />
    </section>
  );
}

function FileRow({ file, conversationId }: { file: AchlFile; conversationId: string }) {
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const state = downloadState(file.scanStatus);

  async function download() {
    if (state === "disabled") return;
    if (state === "confirm" && !window.confirm(`${file.name} may contain personal data. Download anyway?`)) return;
    setBusy(true);
    setError(null);
    try {
      // A fetch with the conversation header, then a blob: a bare link would not carry the header.
      const blob = await downloadFile(file.id, conversationId, state === "confirm");
      const url = URL.createObjectURL(blob);
      const link = document.createElement("a");
      link.href = url;
      link.download = file.name;
      link.click();
      setTimeout(() => URL.revokeObjectURL(url), 10_000);
    } catch (err) {
      setError(err instanceof ApiError ? `Download refused: ${err.message}` : "Download failed.");
    } finally {
      setBusy(false);
    }
  }

  return (
    <li>
      <span>📎 {file.name}</span> <span className="badge">{SCAN_TEXT[file.scanStatus] ?? "Unavailable"}</span>{" "}
      <button type="button" disabled={state === "disabled" || busy} onClick={() => void download()}>
        Download {file.name}
      </button>
      {error && <span role="alert"> {error}</span>}
    </li>
  );
}

function Feedback({ runId }: { runId: string }) {
  const [sent, setSent] = useState<{ vote: Vote; reason?: FeedbackReason } | null>(null);
  const [reasonOpen, setReasonOpen] = useState(false);
  const [error, setError] = useState<string | null>(null);

  async function vote(v: Vote, reason?: FeedbackReason) {
    setError(null);
    try {
      await sendFeedback(runId, v, reason);
      setSent({ vote: v, reason });
    } catch (err) {
      setError(err instanceof ApiError && err.status === 409 ? "Feedback opens once the run is recorded. Try again." : "Feedback failed.");
    }
  }

  return (
    <div className="feedback" role="group" aria-label="Feedback on this run">
      <button type="button" aria-label="Helpful" aria-pressed={sent?.vote === "up"} onClick={() => { setReasonOpen(false); void vote("up"); }}>
        👍
      </button>
      <button type="button" aria-label="Not helpful" aria-pressed={sent?.vote === "down"} onClick={() => setReasonOpen(true)}>
        👎
      </button>
      {reasonOpen && (
        <label>
          Reason
          <select value={sent?.vote === "down" && sent.reason ? sent.reason : ""} onChange={(e) => e.target.value && void vote("down", e.target.value as FeedbackReason)}>
            <option value="">Choose a reason</option>
            {REASONS.map((r) => (
              <option key={r.value} value={r.value}>
                {r.label}
              </option>
            ))}
          </select>
        </label>
      )}
      {sent && <span role="status">Feedback recorded</span>}
      {error && <span role="alert">{error}</span>}
    </div>
  );
}
