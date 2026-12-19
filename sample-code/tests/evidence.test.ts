import { expect, it } from "vitest";
import { verifyEvidence, type SessionEvidence } from "../scripts/evidence.js";

const sessions: SessionEvidence[] = [
  "Create hello.txt", "Create hello.txt", "slow-finish reply", "Echo <b>x</b>", "slow run to stop", "Cancel permission", "Choose colour", "Truncated reply",
].map((prompt, i) => {
  const outcome = i === 7 ? "failed" : i === 4 || i === 5 ? "cancelled" : "completed";
  return { id: String(i), sandboxId: "sandbox-" + i, prompt, status: outcome, outcome, cleanup: "done", remainingSandboxes: [] };
});

it("requires the complete set of scenarios and provider calls", () => {
  expect(verifyEvidence(sessions, 11)).toEqual([]);
  expect(verifyEvidence(sessions.slice(1), 11)).not.toEqual([]);
  expect(verifyEvidence(sessions, 10)).not.toEqual([]);
});

it.each([
  {cleanup: null}, {cleanup: "pending"}, {status: "running"}, {outcome: "failed"},
  {sandboxId: null}, {sandboxId: "sandbox-1"}, {remainingSandboxes: ["leak"]},
])("rejects incomplete or inconsistent evidence %j", (patch) => {
  const rows = sessions.map((s, i) => i ? s : {...s, ...patch});
  expect(verifyEvidence(rows, 11)).not.toEqual([]);
});
