import { spawn } from "node:child_process";
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { describe, expect, it } from "vitest";
import { parseEvidence } from "../../app/achl/internal-api.js";
import { qualification } from "../../scripts/achl-contract/qualification.js";

const RUST = fileURLToPath(new URL("../../../rust-lightweight-agent/", import.meta.url));
const DRIVER = fileURLToPath(new URL("../../scripts/achl-contract-driver.mjs", import.meta.url));
const load = (p: string): any => JSON.parse(readFileSync(RUST + p, "utf8"));

interface Req { schema: 1; caseId: string; operation: string; input: unknown }

// Same scrubbed env and 15 s limit as benchmarks/achl/contract-driver-lib.mjs.
function runDriver(requests: Req[], timeoutMs = 15_000): Promise<string> {
  const env: Record<string, string> = {};
  for (const k of ["PATH", "Path", "SYSTEMROOT", "SystemRoot", "TEMP", "TMP", "HOME"]) if (process.env[k] !== undefined) env[k] = process.env[k]!;
  return new Promise((resolve, reject) => {
    const child = spawn(process.execPath, [DRIVER], { shell: false, env, stdio: ["pipe", "pipe", "pipe"] });
    const out: Buffer[] = [];
    let err = "";
    const timer = setTimeout(() => { child.kill("SIGKILL"); reject(new Error("driver timed out")); }, timeoutMs);
    child.stdout.on("data", (c: Buffer) => out.push(c));
    child.stderr.on("data", (c: Buffer) => { if (err.length < 4096) err += c; });
    child.on("error", reject);
    child.on("close", (code) => {
      clearTimeout(timer);
      code === 0 ? resolve(Buffer.concat(out).toString("utf8")) : reject(new Error(`driver exited ${code}: ${err}`));
    });
    child.stdin.on("error", () => undefined);
    for (const r of requests) child.stdin.write(JSON.stringify(r) + "\n");
    child.stdin.end();
  });
}

const lines = (raw: string): any[] => raw.split(/\r?\n/).filter(Boolean).map((l) => JSON.parse(l));

function requests(): Req[] {
  const cases = (doc: any, op?: string): Req[] => doc.cases.map((c: any) => ({ schema: 1, caseId: c.caseId, operation: op ?? c.operation, input: c.input }));
  return [
    ...cases(load("tests/fixtures/achl/lifecycle.json"), "lifecycle_case"),
    ...cases(load("benchmarks/achl/study-cases.json"), "study_case"),
    ...cases(load("benchmarks/achl/qualification-cases.json"), "qualification_case"),
    ...cases(load("benchmarks/achl/rollout-cases.json"), "rollout_case"),
    ...cases(load("benchmarks/achl/route-cases.json")),
  ];
}

describe("achl contract driver", () => {
  it("answers every case of the five case files with the pinned revision", async () => {
    const reqs = requests();
    expect(reqs).toHaveLength(16 + 16 + 20 + 17 + 32);
    const replies = lines(await runDriver(reqs));
    expect(replies.map((r) => r.caseId)).toEqual(reqs.map((r) => r.caseId));
    for (const r of replies) {
      expect(r.schema).toBe(1);
      expect(r.driverRevision).toBe("achlsvc-0.3.0");
      expect(r.reasonCodes.length).toBeGreaterThan(0);
    }
    expect(replies.filter((r) => r.status === "live-qualified")).toHaveLength(0);
  }, 30_000);

  it("replies MALFORMED_JSONL to a line that is not JSON and keeps going", async () => {
    const child = await new Promise<string>((resolve, reject) => {
      const p = spawn(process.execPath, [DRIVER], { shell: false, env: { PATH: process.env.PATH ?? "", SYSTEMROOT: process.env.SYSTEMROOT ?? "" }, stdio: ["pipe", "pipe", "inherit"] });
      let out = "";
      p.stdout.on("data", (c) => (out += c));
      p.on("close", () => resolve(out));
      p.on("error", reject);
      p.stdin.end("{nope\n");
    });
    const [r] = lines(child);
    expect(r.reasonCodes).toEqual(["MALFORMED_JSONL"]);
    expect(r.driverRevision).toBe("achlsvc-0.3.0");
  }, 30_000);

  it("replies deletionReconciled:false (exit 0) when the sandbox teardown is unconfirmed", async () => {
    const c = load("tests/fixtures/achl/lifecycle.json").cases[0];
    const input = { ...c.input, lease: { ...c.input.lease, runId: "r-undeleted", deletionConfirmed: false } };
    const replies = lines(await runDriver([{ schema: 1, caseId: "lc-undeleted", operation: "lifecycle_case", input }]));
    expect(replies).toHaveLength(1);
    expect(replies[0].deletionReconciled).toBe(false);
  }, 30_000);

  it("fails closed on learner evidence that the BE's parseEvidence rejects", () => {
    const bogus = { decision: "eligible", policyValid: true, evidenceSource: "internal_only", reasonCodes: ["NOT_A_LEARNER_REASON"] };
    expect(() => parseEvidence(bogus)).toThrow();
    const out: any = qualification({ effectiveDiff: [] }).done!(bogus);
    expect(out.decision).toBe("hold");
    expect(out.reasonCodes).toContain("EVIDENCE_UNAVAILABLE");
  });

  // The §12 gate itself: the five Rust-side validators run read-only against this driver (cwd is only read from).
  it("passes the five rust-lightweight-agent/benchmarks/achl node suites against the real driver", async () => {
    const files = ["study", "qualification", "rollout", "routes", "checks"].map((n) => `benchmarks/achl/${n}.test.mjs`);
    const env = { ...process.env, ACHL_CONTRACT_DRIVER: DRIVER, ACHL_REQUIRE_REAL_DRIVER: "1", ACHL_EXPECTED_DRIVER_REVISION: "achlsvc-0.3.0" };
    const { code, out } = await new Promise<{ code: number | null; out: string }>((resolve, reject) => {
      const p = spawn(process.execPath, ["--test", ...files], { cwd: RUST, env, shell: false, stdio: ["ignore", "pipe", "pipe"] });
      let buf = "";
      p.stdout.on("data", (c) => (buf += c));
      p.stderr.on("data", (c) => (buf += c));
      p.on("error", reject);
      p.on("close", (c) => resolve({ code: c, out: buf }));
    });
    expect(code, out.slice(-2000)).toBe(0);
  }, 120_000);
});
