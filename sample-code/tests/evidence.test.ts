import { expect, it } from "vitest";
import { verifyEvidence, type SessionEvidence } from "../scripts/evidence.js";
import { modelCases } from "./model-cases.js";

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

it("requires distinct, cleaned runs for every local model task", () => {
  const rows = modelCases.map((task,i) => ({...sessions[i], prompt:task.prompt, outcome:"completed", status:"completed"}));
  expect(verifyEvidence(rows, rows.length, true, true)).toEqual([]);
  expect(verifyEvidence(rows, 0, true, true)).not.toEqual([]);
  expect(verifyEvidence(rows.slice(1), rows.length, true, true)).not.toEqual([]);
  expect(verifyEvidence(rows, rows.length, true)).not.toEqual([]);
});

it.each([
  {cleanup: null}, {cleanup: "pending"}, {status: "running"}, {outcome: "failed"},
  {sandboxId: null}, {sandboxId: "sandbox-1"}, {remainingSandboxes: ["leak"]},
])("rejects incomplete or inconsistent evidence %j", (patch) => {
  const rows = sessions.map((s, i) => i ? s : {...s, ...patch});
  expect(verifyEvidence(rows, 11)).not.toEqual([]);
});
