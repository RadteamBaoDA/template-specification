export interface SessionEvidence {
  id: string;
  prompt: string;
  status: string;
  outcome: string | null;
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

export function verifyEvidence(sessions: SessionEvidence[], providerRequests: number, extra: [string, string][] = []): string[] {
  const expected = [...scenarios, ...extra];
  const required = expected.length; // expected is consumed below; the provider-call floor needs the total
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
  if (providerRequests < required + 3) errors.push("Missing scripted provider calls");
  return errors;
}
