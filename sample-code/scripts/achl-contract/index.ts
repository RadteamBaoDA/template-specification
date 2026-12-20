import { openAchlDb } from "../../app/achl/db.js";
import { lifecycle } from "./lifecycle.js";
import { qualification } from "./qualification.js";
import { rollout } from "./rollout.js";
import { routeCase } from "./routes.js";
import type { Json, Registry, Staged } from "./stage.js";
import { study } from "./study.js";

export const DRIVER_REVISION = "achlsvc-0.3.0";
export type { Registry } from "./stage.js";
export interface PyJob { id: string; op: string; input: unknown }
/** Sends every job to the learner process in one batch; answers by job id. */
export type PyRunner = (jobs: PyJob[]) => Promise<Record<string, Json>>;

const reply = (caseId: unknown, body: Json): Json => ({ schema: 1, caseId, driverRevision: DRIVER_REVISION, ...body });

// Each case gets a fresh in-memory database. The adapters translate field names and stage scenarios on the real modules;
// they never see the expected values (the request carries none).
function stage(op: string, caseId: string, input: Json, reg: Registry): Staged {
  const db = openAchlDb(":memory:");
  switch (op) {
    case "lifecycle_case": return lifecycle(db, caseId, input);
    case "study_case": return study(db, caseId, input);
    case "qualification_case": return qualification(input);
    case "rollout_case": return rollout(db, input);
    case "qualify_cell":
    case "negative_route": return routeCase(op, input, reg);
    default: throw new Error("unknown_operation");
  }
}

/** One reply per request line, in request order. A line that is not a valid request gets MALFORMED_JSONL or UNKNOWN_OPERATION. */
export async function runCases(rawLines: string[], reg: Registry, py: PyRunner): Promise<Json[]> {
  const slots: ({ staged: Staged; caseId: string } | Json)[] = [];
  const jobs: PyJob[] = [];
  for (const line of rawLines) {
    let req: Json;
    try {
      req = JSON.parse(line);
      if (!req || typeof req !== "object" || typeof req.caseId !== "string") throw new Error("bad");
    } catch {
      slots.push(reply(null, { reasonCodes: ["MALFORMED_JSONL"] }));
      continue;
    }
    try {
      const staged = stage(String(req.operation), req.caseId, req.input ?? {}, reg);
      if (staged.py) jobs.push({ id: req.caseId, ...staged.py });
      slots.push({ staged, caseId: req.caseId });
    } catch {
      slots.push(reply(req.caseId, { reasonCodes: ["UNKNOWN_OPERATION"] }));
    }
  }
  const answers = jobs.length > 0 ? await py(jobs).catch(() => ({}) as Record<string, Json>) : {};
  const out: Json[] = [];
  for (const s of slots) {
    if (!("staged" in s)) { out.push(s); continue; }
    try {
      const body = await s.staged.done(answers[s.caseId]);
      out.push(reply(s.caseId, { ...body, reasonCodes: Array.isArray(body.reasonCodes) && body.reasonCodes.length > 0 ? body.reasonCodes : ["CONTRACT_CASE_PROCESSED"] }));
    } catch {
      out.push(reply(s.caseId, { reasonCodes: ["CASE_FAILED"] })); // no error text leaves the driver (AR-1)
    }
  }
  return out;
}
