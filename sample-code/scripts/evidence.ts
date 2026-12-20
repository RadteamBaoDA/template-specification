import { adaptiveCases } from "../tests/adaptive-cases.js";
import { modelCases } from "../tests/model-cases.js";

export interface SessionEvidence {
  id: string;
  prompt: string;
  status: string;
  outcome: string | null;
  errorCode?: string | null;
  cleanup: string | null;
  sandboxId: string | null;
  remainingSandboxes: string[];
}

// The browser suite creates one independent sandbox for each send, including
// two different approval scenarios with the same prompt.
const scenarios = [
  ["Create hello.txt", "completed"],
  ["Create hello.txt", "completed"],
  ["slow-finish reply", "completed"],
  ["Echo <b>x</b>", "completed"],
  ["slow run to stop", "cancelled"],
  ["Cancel permission", "cancelled"],
  ["Choose colour", "completed"],
  ["Truncated reply", "failed"],
];

export function verifyEvidence(sessions: SessionEvidence[], providerRequests: number, live = false, model = false, extra: [string, string][] = []): string[] {
  const expected = model ? modelCases.map(task => [task.prompt, "completed"]) : [...scenarios, ...extra];
  if (live && !model) for (const task of adaptiveCases) expected.push([task.prompt, "completed"]);
  const errors: string[] = [];
  const ids = new Set<string>();
  const sandboxes = new Set<string>();
  for (const s of sessions) {
    const match = expected.findIndex(([prompt, outcome]) => s.prompt === prompt && s.outcome === outcome);
    if (match < 0 || s.status !== s.outcome) errors.push(s.id + ": unexpected outcome");
    else expected.splice(match, 1);
    if (s.cleanup !== "done" || s.remainingSandboxes.length) errors.push(s.id + ": cleanup unconfirmed");
    if (!s.sandboxId || sandboxes.has(s.sandboxId) || ids.has(s.id)) errors.push(s.id + ": missing or duplicate identity");
    ids.add(s.id);
    if (s.sandboxId) sandboxes.add(s.sandboxId);
  }
  if (expected.length) errors.push("Missing scenarios: " + expected.length);
  // One call per prompt, plus the second model call after each successful tool call.
  const minimum = model ? modelCases.length : scenarios.length + extra.length + 3 + (live ? 3 * adaptiveCases.length : 0);
  if (providerRequests < minimum) errors.push("Missing provider calls");
  return errors;
}
