import { expect, it } from "vitest";
import { existsSync, mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { main, runSteps, type Step } from "../../scripts/achl-live-loop.js";

const ok = (n: number): Step => ({ n, name: `s${n}`, run: async () => "fine" });

it("stops at the first failing step, runs its fallback, and exits non-zero", async () => {
  const lines: string[] = [];
  const ran: number[] = [];
  const steps: Step[] = [
    { ...ok(1), run: async () => (ran.push(1), "x") },
    { n: 2, name: "s2", run: async () => { throw new Error("boom"); }, onFail: { n: 7, name: "fallback", run: async () => "R2 waits" } },
    { ...ok(3), run: async () => (ran.push(3), "x") },
  ];
  expect(await runSteps(steps, (l) => lines.push(l))).toBe(1);
  expect(lines).toEqual(["PASS 1 s1: x", "FAIL 2 s2: boom", "PASS 7 fallback: R2 waits"]);
  expect(ran).toEqual([1]);
  expect(await runSteps([ok(1), ok(2)], () => undefined)).toBe(0);
});

it("BLOCKED (exit 2) without opening the DB: no file and no ACHL schema is left behind", async () => {
  const dir = mkdtempSync(join(tmpdir(), "achl-live-"));
  const dbPath = join(dir, "none.sqlite");
  try {
    const env = { AGENT_OPERATOR_TOKEN: "o".repeat(40), AGENT_MASTER_KEY_B64: Buffer.alloc(32, 1).toString("base64"), AGENT_DB_PATH: dbPath, ACHL_ENABLED: "1" } as NodeJS.ProcessEnv;
    expect(await main(env)).toBe(2);
    expect(existsSync(dbPath)).toBe(false);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});
