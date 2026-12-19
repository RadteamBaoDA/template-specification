import { execFile } from "node:child_process";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { promisify } from "node:util";
import { afterEach, describe, expect, it } from "vitest";
import { evaluate, parseCheckerStdout, type CheckerOutput } from "../../app/achl/checker.js";
import { generateVariants } from "../../app/achl/fixtures.js";
import { CHECK_CODES } from "../../app/achl/templates.js";
import { createCheckerSandbox, type CheckerRunInput, type CheckerSandbox, type SdkFacade, type SdkHandle } from "../../app/sandbox.js";

const execFileAsync = promisify(execFile);
const RUN_CHECKS = fileURLToPath(new URL("../../deploy/checker/run-checks.mjs", import.meta.url));
// Pinned checks source, read-only: the local stand-in for /opt/checker.
const CHECKER_DIR = fileURLToPath(new URL("../../../rust-lightweight-agent/benchmarks/achl", import.meta.url));

const dirs: string[] = [];
function tempDir(): string {
  const dir = mkdtempSync(join(tmpdir(), "achl-checker-"));
  dirs.push(dir);
  return dir;
}
afterEach(() => {
  for (const d of dirs.splice(0)) rmSync(d, { recursive: true, force: true });
});

// Minimal ustar writer. `type` is the tar typeflag: "0" file, "5" dir, "2" symlink, "1" hardlink.
interface TarEntry {
  name: string;
  type?: string;
  body?: string;
  linkname?: string;
}
function packTar(entries: TarEntry[]): Buffer {
  const blocks: Buffer[] = [];
  for (const e of entries) {
    const body = Buffer.from(e.body ?? "", "utf8");
    const h = Buffer.alloc(512, 0);
    h.write(e.name, 0, 100, "utf8");
    h.write("0000644\0", 100, "ascii");
    h.write("0000000\0", 108, "ascii");
    h.write("0000000\0", 116, "ascii");
    h.write(body.length.toString(8).padStart(11, "0") + "\0", 124, "ascii");
    h.write("00000000000\0", 136, "ascii");
    h.fill(" ", 148, 156);
    h.write(e.type ?? "0", 156, 1, "ascii");
    h.write(e.linkname ?? "", 157, 100, "utf8");
    h.write("ustar\0" + "00", 257, "ascii");
    let sum = 0;
    for (const b of h) sum += b;
    h.write(sum.toString(8).padStart(6, "0") + "\0 ", 148, "ascii");
    blocks.push(h, body, Buffer.alloc((512 - (body.length % 512)) % 512, 0));
  }
  blocks.push(Buffer.alloc(1024, 0));
  return Buffer.concat(blocks);
}
const snapshotOf = (files: Record<string, string>) => packTar(Object.entries(files).map(([name, body]) => ({ name, body })));

// Runs deploy/checker/run-checks.mjs locally in a temp /check: the fake CheckerSandbox.
class LocalCheckerSandbox implements CheckerSandbox {
  constructor(private readonly opts: { scanPy?: string; python?: string } = {}) {}
  async run(input: CheckerRunInput, signal: AbortSignal): Promise<CheckerOutput> {
    const root = tempDir();
    writeFileSync(join(root, "snapshot.tar"), input.snapshotTar);
    writeFileSync(join(root, "input.json"), JSON.stringify({ template: input.template, requiredChecks: input.requiredChecks, env: input.env ?? {} }));
    const { stdout } = await execFileAsync(process.execPath, [RUN_CHECKS], {
      signal,
      env: {
        ...process.env,
        CHECK_DIR: root,
        CHECKER_DIR,
        CHECKER_SCAN_PY: this.opts.scanPy ?? join(root, "no-scan.py"),
        CHECKER_PYTHON: this.opts.python ?? process.execPath,
      },
    });
    return parseCheckerStdout(stdout);
  }
}

const officeVariant = generateVariants("workbuddy_office", [1])[0]!;
const officeWrong = (checkId: string) => officeVariant.wrongs.find((w) => w.checkId === checkId)!;
const officeInput = (snapshot: Record<string, string>, env: CheckerRunInput["env"] = { rendererAvailable: true }): CheckerRunInput => ({
  snapshotTar: snapshotOf(snapshot),
  template: officeVariant.task.checkTemplate,
  requiredChecks: officeVariant.task.requiredChecks,
  env,
});

const failResult = (checkId: string, errorCode: string) => ({ checkId, verdict: "fail", errorCode, detail: "secret-looking detail text" });
const passResult = (checkId: string) => ({ checkId, verdict: "pass", errorCode: null, detail: "ok" });
const output = (results: unknown[], scan: unknown = null): CheckerOutput => ({ schema: 1, checksVersion: "x", results, limitations: [], scan } as CheckerOutput);

describe("checker verdicts", () => {
  it("office counterexample → OFFICE_COVERAGE, reference passes", async () => {
    const sandbox = new LocalCheckerSandbox();
    const ref = await sandbox.run(officeInput(officeVariant.reference), new AbortController().signal);
    expect(evaluate(ref, officeVariant.task.requiredChecks)).toMatchObject({ verdict: "pass", code: "OK", failed: [], findings: [] });

    const wrong = await sandbox.run(officeInput(officeWrong("office.coverage").files), new AbortController().signal);
    expect(evaluate(wrong, officeVariant.task.requiredChecks)).toMatchObject({ verdict: "fail", code: "OFFICE_COVERAGE" });
  });

  it("unavailable renderer → CHECK_UNAVAILABLE, never pass", async () => {
    const sandbox = new LocalCheckerSandbox();
    const out = await sandbox.run(officeInput(officeVariant.reference, { rendererAvailable: false }), new AbortController().signal);
    const verdict = evaluate(out, officeVariant.task.requiredChecks);
    expect(verdict).toMatchObject({ verdict: "unavailable", code: "CHECK_UNAVAILABLE" });
    expect(verdict.verdict).not.toBe("pass");
  });

  it("first failed in catalog order wins (prof.artifacts before prof.totals)", () => {
    const out = output([failResult("prof.totals", "PROF_TOTAL_MISMATCH"), failResult("prof.artifacts", "PROF_MISSING_OUTPUT")]);
    const verdict = evaluate(out, ["prof.totals", "prof.artifacts"]);
    expect(verdict.code).toBe("PROF_MISSING_OUTPUT");
    expect(verdict.failed.map((f) => f.checkId)).toEqual(["prof.artifacts", "prof.totals"]);
  });

  it("findings carry no detail text", () => {
    const out = output([failResult("prof.artifacts", "PROF_MISSING_OUTPUT"), passResult("office.safety")]);
    const verdict = evaluate(out, ["prof.artifacts", "office.safety"]);
    expect(verdict.findings).toEqual(["prof.artifacts: PROF_MISSING_OUTPUT"]);
    expect(JSON.stringify(verdict)).not.toContain("secret-looking");
  });

  it("a required check missing from results is unavailable, never pass", () => {
    expect(evaluate(output([passResult("prof.artifacts")]), ["prof.artifacts", "prof.totals"])).toMatchObject({ verdict: "unavailable", code: "CHECK_UNAVAILABLE" });
  });

  it("a failed scan is unavailable, never pass", () => {
    expect(evaluate(output([passResult("prof.artifacts")], { status: "scan_failed" }), ["prof.artifacts"])).toMatchObject({ verdict: "unavailable", code: "CHECK_UNAVAILABLE" });
  });

  it("every CHECK_CODES entry maps a known check id", () => {
    expect(CHECK_CODES.map((c) => c.checkId)).toContain("office.coverage");
  });
});

describe("snapshot extraction refuses hostile tar entries", () => {
  it.each([
    ["symlink", [{ name: "link", type: "2", linkname: "/etc/passwd" }]],
    ["hardlink", [{ name: "hard", type: "1", linkname: "workbook.json" }]],
    ["parent traversal", [{ name: "../escape.txt", body: "x" }]],
    ["absolute path", [{ name: "/abs.txt", body: "x" }]],
  ])("%s", async (_label, entries) => {
    const sandbox = new LocalCheckerSandbox();
    const input: CheckerRunInput = { snapshotTar: packTar(entries), template: {}, requiredChecks: [], env: {} };
    await expect(sandbox.run(input, new AbortController().signal)).rejects.toThrow();
  });
});

describe("scan handling", () => {
  const dir = () => tempDir();
  const scriptFile = (body: string) => {
    const p = join(dir(), "scan.py");
    writeFileSync(p, body);
    return p;
  };
  const clean = () => ({ snapshotTar: snapshotOf({ "a.txt": "a" }), template: {}, requiredChecks: [], env: {} }) as CheckerRunInput;

  it("absent scan.py → scan null", async () => {
    expect((await new LocalCheckerSandbox().run(clean(), new AbortController().signal)).scan).toBeNull();
  });

  it("scan output JSON is passed through", async () => {
    const scanPy = scriptFile('console.log(JSON.stringify({status: "clean"}));');
    expect((await new LocalCheckerSandbox({ scanPy }).run(clean(), new AbortController().signal)).scan).toEqual({ status: "clean" });
  });

  it("non-JSON scan output → scan_failed", async () => {
    const scanPy = scriptFile('console.log("not json");');
    expect((await new LocalCheckerSandbox({ scanPy }).run(clean(), new AbortController().signal)).scan).toEqual({ status: "scan_failed" });
  });

  it("scan spawn error → scan_failed", async () => {
    const scanPy = scriptFile('console.log("{}");');
    const out = await new LocalCheckerSandbox({ scanPy, python: join(dir(), "missing-python") }).run(clean(), new AbortController().signal);
    expect(out.scan).toEqual({ status: "scan_failed" });
  });
});

describe("createCheckerSandbox lifecycle", () => {
  it("kills the sandbox in finally when a run step fails", async () => {
    const killed: string[] = [];
    const created: unknown[] = [];
    const handle: SdkHandle = {
      id: "chk-1",
      getEndpoint: async () => ({ endpoint: "" }),
      createDirectories: async () => {},
      writeFiles: async () => {},
      run: async () => {
        throw new Error("exec failed");
      },
      close: async () => {},
    };
    const sdk: SdkFacade = {
      create: async (o) => {
        created.push(o);
        return handle;
      },
      connect: async () => handle,
      getState: async () => null,
      list: async () => [],
      kill: async (id) => {
        killed.push(id);
      },
      ping: async () => {},
    };
    const sandbox = createCheckerSandbox({ domain: "sandbox.test", protocol: "http", image: "agent-sample-checker:local", sdk });
    await expect(sandbox.run({ snapshotTar: Buffer.alloc(0), template: {}, requiredChecks: [], env: {} }, new AbortController().signal)).rejects.toThrow("exec failed");
    expect(killed).toEqual(["chk-1"]);
    expect(created[0]).toMatchObject({ image: "agent-sample-checker:local", entrypoint: ["sleep", "infinity"], timeoutSeconds: 120 });
  });
});
