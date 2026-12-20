import { execFile } from "node:child_process";
import { existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import { createServer } from "node:net";
import { promisify } from "node:util";
import { afterEach, describe, expect, it } from "vitest";
import { evaluate, parseCheckerStdout, type CheckerOutput } from "../../app/achl/checker.js";
import { generateVariants } from "../../app/achl/fixtures.js";
import { CHECK_CODES } from "../../app/achl/templates.js";
import { CHECKER_BUDGET, CHECKER_PROBE_SCRIPT, NETNS_PREFIX, createCheckerSandbox, type CheckerRunInput, type CheckerSandbox } from "../../app/achl/checker.js";
import type { SdkFacade, SdkHandle } from "../../app/sandbox.js";

import { spawnSync } from "node:child_process";
import net from "node:net";
import { splitHostPort } from "../../app/sandbox.js";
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
  prefix?: string;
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
    if (e.prefix) h.write(e.prefix, 345, 155, "utf8");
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
  constructor(private readonly opts: { scanPy?: string; python?: string; checkerDir?: string; timeoutMs?: number } = {}) {}
  async run(input: CheckerRunInput, signal: AbortSignal): Promise<CheckerOutput> {
    const root = tempDir();
    writeFileSync(join(root, "snapshot.tar"), input.snapshotTar);
    writeFileSync(join(root, "input.json"), JSON.stringify({ template: input.template, requiredChecks: input.requiredChecks, env: input.env ?? {} }));
    const { stdout } = await execFileAsync(process.execPath, [RUN_CHECKS], {
      signal,
      env: {
        ...process.env,
        CHECK_DIR: root,
        CHECKER_DIR: this.opts.checkerDir ?? CHECKER_DIR,
        ...(this.opts.timeoutMs ? { CHECKER_RUNNER_TIMEOUT_MS: String(this.opts.timeoutMs) } : {}),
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

  it.each(["clean", "pii_warn", "secret_blocked", "scan_failed"])("scan status %s never changes the verdict (§7.2)", (status) => {
    const scan = { status, files: [], versions: { detectSecrets: "", anydoc: "", rules: "" } };
    expect(evaluate(output([passResult("prof.artifacts")], scan), ["prof.artifacts"])).toMatchObject({ verdict: "pass", code: "OK" });
    expect(evaluate(output([failResult("prof.artifacts", "PROF_MISSING_OUTPUT")], scan), ["prof.artifacts"])).toMatchObject({ verdict: "fail", code: "PROF_MISSING_OUTPUT" });
  });

  it("empty requiredChecks is unavailable, never pass", () => {
    expect(evaluate(output([]), [])).toMatchObject({ verdict: "unavailable", code: "CHECK_UNAVAILABLE" });
  });

  it("duplicate requiredChecks are deduped", () => {
    expect(evaluate(output([passResult("prof.artifacts")]), ["prof.artifacts", "prof.artifacts"])).toMatchObject({ verdict: "pass" });
  });

  it("duplicate result entries for a checkId make that check unavailable", () => {
    expect(evaluate(output([passResult("prof.artifacts"), passResult("prof.artifacts")]), ["prof.artifacts"])).toMatchObject({ verdict: "unavailable" });
  });

  it.each([
    ["legal.pinpoint_inputs", "LEGAL_SOURCE"],
    ["web.load", "WEB_ACTION"],
    ["code.tests_workspace", "CODE_REGRESSION"],
  ])("user-side check %s: pass -> OK, fail -> %s, unavailable or missing -> CHECK_UNAVAILABLE", (id, code) => {
    expect(evaluate(output([passResult(id)]), [id])).toMatchObject({ verdict: "pass", code: "OK" });
    expect(evaluate(output([{ checkId: id, verdict: "fail", errorCode: code }]), [id])).toMatchObject({ verdict: "fail", code, failed: [{ checkId: id, errorCode: code }] });
    expect(evaluate(output([{ checkId: id, verdict: "unavailable", errorCode: null }]), [id])).toMatchObject({ verdict: "unavailable", code: "CHECK_UNAVAILABLE" });
    expect(evaluate(output([]), [id])).toMatchObject({ verdict: "unavailable" });
  });

  it("CODE_NO_TESTS from code.tests_workspace is incomplete with its own code, and a real failure still wins", () => {
    const noTests = { checkId: "code.tests_workspace", verdict: "fail" as const, errorCode: "CODE_NO_TESTS" };
    expect(evaluate(output([noTests]), ["code.tests_workspace"])).toMatchObject({ verdict: "unavailable", code: "CODE_NO_TESTS", failed: [] });
    expect(evaluate(output([noTests, { checkId: "web.load", verdict: "unavailable", errorCode: null }]), ["code.tests_workspace", "web.load"])).toMatchObject({ code: "CHECK_UNAVAILABLE" });
    expect(evaluate(output([noTests, { checkId: "web.load", verdict: "fail", errorCode: "WEB_ACTION" }]), ["code.tests_workspace", "web.load"])).toMatchObject({ verdict: "fail", code: "WEB_ACTION" });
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
    ["GNU long name traversal", [{ name: "L", type: "L", body: "../x\0" }, { name: "ok.txt", body: "x" }]],
    ["pax path traversal", [{ name: "P", type: "x", body: "13 path=../x\n" }, { name: "ok.txt", body: "x" }]],
    ["ustar prefix traversal", [{ name: "x", prefix: "../..", body: "x" }]],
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
    const scanPy = scriptFile('console.log(JSON.stringify({status: "clean", files: [], versions: {detectSecrets: "1", anydoc: "2", rules: "3"}}));');
    expect((await new LocalCheckerSandbox({ scanPy }).run(clean(), new AbortController().signal)).scan).toEqual({status: "clean", files: [], versions: {detectSecrets: "1", anydoc: "2", rules: "3"}});
  });

  it("non-JSON scan output → scan_failed", async () => {
    const scanPy = scriptFile('console.log("not json");');
    expect((await new LocalCheckerSandbox({ scanPy }).run(clean(), new AbortController().signal)).scan).toMatchObject({ status: "scan_failed" });
  });

  it("scan spawn error → scan_failed", async () => {
    const scanPy = scriptFile('console.log("{}");');
    const out = await new LocalCheckerSandbox({ scanPy, python: join(dir(), "missing-python") }).run(clean(), new AbortController().signal);
    expect(out.scan).toMatchObject({ status: "scan_failed" });
  });
});

describe("parseCheckerStdout trust boundary", () => {
  const line = (o: unknown) => JSON.stringify(o);
  const good = { schema: 1, checksVersion: "v", results: [{ checkId: "prof.artifacts", verdict: "pass", errorCode: null }], limitations: [], scan: null };

  it("strips detail and any other result fields (AR-1)", () => {
    const out = parseCheckerStdout(line({ ...good, results: [{ ...good.results[0], detail: "leaky", extra: 1 }] }) + "\n");
    expect(out.results).toEqual([{ checkId: "prof.artifacts", verdict: "pass", errorCode: null }]);
    expect(JSON.stringify(out)).not.toContain("leaky");
  });

  it("rejects an invalid verdict value", () => {
    expect(() => parseCheckerStdout(line({ ...good, results: [{ checkId: "a", verdict: "PASS", errorCode: null }] }))).toThrow();
  });

  it("requires exactly one non-empty stdout line", () => {
    expect(() => parseCheckerStdout(`${line(good)}\n${line(good)}\n`)).toThrow();
    expect(() => parseCheckerStdout(`noise\n${line(good)}\n`)).toThrow();
    expect(() => parseCheckerStdout("\n  \n")).toThrow();
    expect(parseCheckerStdout(`\n${line(good)}\n\n`).schema).toBe(1);
  });

  it("an unknown scan status or malformed files becomes scan_failed without throwing", () => {
    expect(parseCheckerStdout(line({ ...good, scan: { status: "weird", files: [], versions: {} } })).scan).toMatchObject({ status: "scan_failed" });
    expect(parseCheckerStdout(line({ ...good, scan: { status: "clean", files: "x", versions: {} } })).scan).toMatchObject({ status: "scan_failed" });
  });

  it("scan data is narrowed to the ScanResult shape", () => {
    const scan = { status: "secret_blocked", files: [{ path: "a.txt", status: "secret_blocked", extra: 1, findings: [{ type: "k", count: 1, ranges: [[0, 3]], lang: "en", raw: "SECRET" }] }], versions: { detectSecrets: "1", anydoc: "2", rules: "3", x: 1 } };
    const out = parseCheckerStdout(line({ ...good, scan }));
    expect(JSON.stringify(out.scan)).not.toContain("SECRET");
    expect(out.scan).toEqual({ status: "secret_blocked", files: [{ path: "a.txt", status: "secret_blocked", findings: [{ type: "k", count: 1, ranges: [[0, 3]], lang: "en" }] }], versions: { detectSecrets: "1", anydoc: "2", rules: "3" } });
  });
});

describe("run-checks privilege-separated runner", () => {
  const REQUIRED = ["prof.artifacts"];
  const FORGED = JSON.stringify({ schema: 1, checksVersion: "x", results: [{ checkId: "prof.artifacts", verdict: "pass", errorCode: null }], limitations: [], scan: null });
  const fakeChecker = (body: string) => {
    const d = tempDir();
    writeFileSync(join(d, "checks.mjs"), body);
    return d;
  };
  const runWith = (checkerDir: string, timeoutMs?: number) =>
    new LocalCheckerSandbox({ checkerDir, timeoutMs }).run({ snapshotTar: snapshotOf({ "a.txt": "a" }), template: {}, requiredChecks: REQUIRED, env: {} }, new AbortController().signal);
  const realResults = `[{ checkId: "prof.artifacts", verdict: "fail", errorCode: "PROF_MISSING_OUTPUT", detail: "d" }]`;

  it("a forging detached grandchild cannot yield a pass", async () => {
    const dir = fakeChecker(`
      import { spawn } from "node:child_process";
      export async function runPublicChecks() {
        spawn(process.execPath, ["-e", "setTimeout(() => process.stdout.write(process.argv[1] + '\\\\n'), 100)", ${JSON.stringify(FORGED)}], { detached: true, stdio: ["ignore", "inherit", "ignore"] }).unref();
        await new Promise((r) => setTimeout(r, 700));
        return { results: ${realResults}, limitations: [] };
      }`);
    const out = await runWith(dir);
    expect(evaluate(out, REQUIRED).verdict).not.toBe("pass");
    expect(evaluate(out, REQUIRED).verdict).toBe("unavailable");
  });

  it("a runner killed by signal makes every required check unavailable", async () => {
    const dir = fakeChecker(`
      export async function runPublicChecks() {
        process.stdout.write(${JSON.stringify(FORGED)} + "\\n");
        process.kill(process.pid, "SIGKILL");
        await new Promise((r) => setTimeout(r, 5000));
      }`);
    expect(evaluate(await runWith(dir), REQUIRED).verdict).toBe("unavailable");
  });

  it("two stdout lines from the runner are rejected", async () => {
    const dir = fakeChecker(`
      export async function runPublicChecks() {
        process.stdout.write("extra line\\n");
        return { results: [{ checkId: "prof.artifacts", verdict: "pass", errorCode: null }], limitations: [] };
      }`);
    expect(evaluate(await runWith(dir), REQUIRED).verdict).toBe("unavailable");
  });

  it("a hanging runner is killed at the budget", async () => {
    const dir = fakeChecker(`export async function runPublicChecks() { await new Promise(() => {}); }`);
    expect(evaluate(await runWith(dir, 1500), REQUIRED).verdict).toBe("unavailable");
  });

  it("a well-behaved runner passes its results through", async () => {
    const dir = fakeChecker(`export async function runPublicChecks() { return { results: ${realResults}, limitations: [] }; }`);
    expect(evaluate(await runWith(dir), REQUIRED)).toMatchObject({ verdict: "fail", code: "PROF_MISSING_OUTPUT" });
  });
});

type RunCall = { command: string[]; opts: unknown };
function fakeSdk(over: { run?: (command: string[], opts: unknown, signal?: AbortSignal) => Promise<{ exitCode: number | null; stdout: string }> } = {}) {
  const calls = { created: [] as Record<string, unknown>[], runs: [] as RunCall[], files: [] as unknown[], dirs: [] as unknown[], killed: [] as string[], connects: [] as number[] };
  const okLine = JSON.stringify({ schema: 1, checksVersion: "v", results: [{ checkId: "prof.artifacts", verdict: "pass", errorCode: null }], limitations: [], scan: null });
  const handle: SdkHandle = {
    id: "chk-1",
    getEndpoint: async () => ({ endpoint: "" }),
    createDirectories: async (d) => {
      calls.dirs.push(d);
    },
    writeFiles: async (f) => {
      calls.files.push(f);
    },
    run: async (command, opts, signal) => {
      calls.runs.push({ command, opts });
      if (over.run) return over.run(command, opts, signal);
      return { exitCode: 0, stdout: command.some((c) => c.endsWith("run-checks.mjs")) ? `${okLine}\n` : "blocked\n" };
    },
    close: async () => {},
  };
  const sdk: SdkFacade = {
    create: async (o) => {
      calls.created.push(o as Record<string, unknown>);
      return handle;
    },
    connect: async (_id, o) => {
      calls.connects.push(o.readyTimeoutSeconds);
      return handle;
    },
    getState: async () => null,
    list: async () => [],
    kill: async (id) => {
      calls.killed.push(id);
    },
    ping: async () => {},
  };
  return { sdk, calls };
}
const cfgOf = (sdk: SdkFacade, probeTargets = ["10.0.0.1:8080", "10.0.0.2:80"]) => ({ domain: "sandbox.test", protocol: "http" as const, image: "agent-sample-checker:local", sdk, probeTargets, isolation: false });
const isProbe = (c: string[]) => c[0] === "node" && c[1] === "-e";
const isRunChecks = (c: string[]) => c.includes("/opt/checker/run-checks.mjs");
const emptyInput: CheckerRunInput = { snapshotTar: Buffer.from("tar"), template: {}, requiredChecks: ["prof.artifacts"], env: {} };

describe("createCheckerSandbox lifecycle", () => {
  it("success path: deny-all network, root-owned inputs, root run-checks without env, probe as node, sandbox killed", async () => {
    const { sdk, calls } = fakeSdk();
    const out = await createCheckerSandbox(cfgOf(sdk)).run(emptyInput, new AbortController().signal);
    expect(out.results).toEqual([{ checkId: "prof.artifacts", verdict: "pass", errorCode: null }]);
    expect(calls.created[0]).toMatchObject({ image: "agent-sample-checker:local", entrypoint: ["sleep", "infinity"], timeoutSeconds: 120, networkPolicy: { defaultAction: "deny" } });
    const written = (calls.files[0] as { path: string; owner: string; mode: number }[]).map((f) => [f.path, f.owner]);
    expect(written).toEqual([["/check/input.json", "root"], ["/check/snapshot.b64", "root"]]);
    const runChecks = calls.runs.find((r) => isRunChecks(r.command))!;
    expect(runChecks.opts).toMatchObject({ uid: 0, gid: 0, workingDirectory: "/check" });
    expect(runChecks.opts).not.toHaveProperty("envs");
    const probe = calls.runs.find((r) => isProbe(r.command))!;
    expect(probe.opts).toMatchObject({ uid: 1000, gid: 1000 });
    expect(probe.command.slice(-3)).toEqual(["127.0.0.1:44772", "10.0.0.1:8080", "10.0.0.2:80"]);
    expect(calls.runs.indexOf(probe)).toBeLessThan(calls.runs.indexOf(runChecks));
    expect(calls.killed).toEqual(["chk-1"]);
  });

  it("a reachable probe target fails closed before any check runs", async () => {
    const { sdk, calls } = fakeSdk({ run: async (c) => (isProbe(c) ? { exitCode: 4, stdout: "reachable:10.0.0.1:8080\n" } : { exitCode: 0, stdout: "" }) });
    await expect(createCheckerSandbox(cfgOf(sdk)).run(emptyInput, new AbortController().signal)).rejects.toThrow(/probe/);
    expect(calls.runs.some((r) => isRunChecks(r.command))).toBe(false);
    expect(calls.killed).toEqual(["chk-1"]);
  });

  it("refuses to start without probe targets", async () => {
    const { sdk, calls } = fakeSdk();
    expect(() => createCheckerSandbox({ ...cfgOf(sdk), probeTargets: [] })).toThrow();
    expect(calls.created).toHaveLength(0);
  });

  it("kills the sandbox when a run step fails", async () => {
    const { sdk, calls } = fakeSdk({ run: async () => { throw new Error("exec failed"); } });
    await expect(createCheckerSandbox(cfgOf(sdk)).run(emptyInput, new AbortController().signal)).rejects.toThrow("exec failed");
    expect(calls.killed).toEqual(["chk-1"]);
  });

  it("an aborted signal stops the run and still kills the sandbox", async () => {
    const ac = new AbortController();
    const { sdk, calls } = fakeSdk({
      run: (_c, _o, signal) => new Promise((_res, rej) => { signal?.addEventListener("abort", () => rej(new Error("aborted"))); setTimeout(() => ac.abort(), 5); }),
    });
    await expect(createCheckerSandbox(cfgOf(sdk)).run(emptyInput, ac.signal)).rejects.toThrow("aborted");
    expect(calls.killed).toEqual(["chk-1"]);
  });
});

describe("round 2 hardening", () => {
  const RUN_CHECKS_URL = new URL("../../deploy/checker/run-checks.mjs", import.meta.url).href;

  // H-1
  it("H-1: the execd loopback port is always probed first, before configured targets", async () => {
    const { sdk, calls } = fakeSdk();
    await createCheckerSandbox(cfgOf(sdk)).run(emptyInput, new AbortController().signal);
    const probe = calls.runs.find((r) => isProbe(r.command))!;
    expect(probe.command.slice(3)).toEqual(["127.0.0.1:44772", "10.0.0.1:8080", "10.0.0.2:80"]);
    expect(probe.opts).toMatchObject({ uid: 1000, gid: 1000 });
  });

  it("H-1: execd reachable from uid 1000 fails closed before any file is written", async () => {
    const { sdk, calls } = fakeSdk({ run: async (c) => (isProbe(c) ? { exitCode: 4, stdout: "reachable:127.0.0.1:44772\n" } : { exitCode: 0, stdout: "" }) });
    await expect(createCheckerSandbox(cfgOf(sdk)).run(emptyInput, new AbortController().signal)).rejects.toThrow(/probe/);
    expect(calls.files).toHaveLength(0);
    expect(calls.runs.some((r) => isRunChecks(r.command))).toBe(false);
  });

  // OW4 point 7: execd mitigation (empty netns, SYS_ADMIN requested at creation)
  it("OW4: isolation requests the unconfined seccomp, probes as root through netns-exec.sh and runs the checks with --netns", async () => {
    const { sdk, calls } = fakeSdk();
    await createCheckerSandbox({ ...cfgOf(sdk), isolation: true, networkPolicy: false }).run(emptyInput, new AbortController().signal);
    expect(calls.created[0]).toMatchObject({ extensions: { "bootstrap.execd.isolation": "enable" } });
    expect(calls.created[0]).not.toHaveProperty("networkPolicy");
    const probe = calls.runs.find((r) => r.command.includes("-e") && r.command.includes("-Urn"))!;
    expect(probe.command.slice(0, 10)).toEqual([...NETNS_PREFIX, "node"]);
    expect(probe.command.slice(-3)).toEqual(["127.0.0.1:44772", "10.0.0.1:8080", "10.0.0.2:80"]);
    expect(probe.opts).toMatchObject({ uid: 0, gid: 0 });
    expect(calls.runs.find((r) => isRunChecks(r.command))!.command).toContain("--netns");
  });

  it("I-4: with isolation the container netns is probed too (unwrapped, uid 1000, egress targets only) and a reachable target fails closed", async () => {
    const { sdk, calls } = fakeSdk();
    await createCheckerSandbox({ ...cfgOf(sdk), isolation: true, networkPolicy: false }).run(emptyInput, new AbortController().signal);
    const outer = calls.runs.find((r) => isProbe(r.command))!;
    expect(outer.command.slice(3)).toEqual(["10.0.0.1:8080", "10.0.0.2:80"]);
    expect(outer.opts).toMatchObject({ uid: 1000, gid: 1000 });
    const f = fakeSdk({ run: async (c) => (isProbe(c) ? { exitCode: 4, stdout: "reachable:10.0.0.1:8080\n" } : { exitCode: 0, stdout: "blocked\n" }) });
    await expect(createCheckerSandbox({ ...cfgOf(f.sdk), isolation: true, networkPolicy: false }).run(emptyInput, new AbortController().signal)).rejects.toThrow(/container egress probe/);
    expect(f.calls.files).toHaveLength(0);
  });

  it("I-1/I-2: isolation is on by default; the wrapper pins nested userns, python -I -S from /, absolute paths; both argv copies agree", async () => {
    const { sdk, calls } = fakeSdk();
    const { isolation: _off, ...unset } = cfgOf(sdk);
    await createCheckerSandbox(unset).run(emptyInput, new AbortController().signal);
    expect(calls.created[0]).toMatchObject({ extensions: { "bootstrap.execd.isolation": "enable" } });
    const sh = readFileSync(fileURLToPath(new URL("../../deploy/checker/netns-exec.sh", import.meta.url)), "utf8");
    const lines = sh.split("\n").filter((l) => !l.startsWith("#"));
    const iCd = lines.findIndex((l) => l === "cd / || exit 1");
    const iPy = lines.findIndex((l) => l.startsWith("PY=$(cat <<'PY'"));
    const iUserns = lines.findIndex((l) => l.includes("libc.prctl(22, 2,")); // PR_SET_SECCOMP, SECCOMP_MODE_FILTER
    const iExec = lines.findIndex((l) => l.startsWith("exec /usr/bin/python3 -I -S -c "));
    expect(iCd).toBeGreaterThanOrEqual(0);
    expect([iCd, iPy, iUserns, iExec].every((x, i, a) => x >= 0 && (i === 0 || x > a[i - 1]))).toBe(true); // cd, python, userns limit, then the cap drop
    expect(sh).not.toMatch(/^python3 /m);
    expect(sh).not.toMatch(/^[^#\n]*max_user_namespaces/m); // N-1: no /proc/sys write (read-only under Docker); only comments mention it
    expect(lines.findIndex((l) => l.includes("libc.prctl(38, 1,"))).toBeLessThan(iUserns); // no_new_privs first
    expect(sh).toContain("0xC000003E"); // x86_64
    expect(sh).toContain("0xC00000B7"); // aarch64
    expect(sh).toContain("0x10000000"); // CLONE_NEWUSER
    expect(sh).toMatch(/"enosys"/); // clone3 -> ENOSYS
    expect(sh).toContain("0x80000000"); // unknown arch is killed, not allowed
    expect(sh).toContain('exec /usr/bin/python3 -I -S -c "$PY" "$@"'); // python itself execs onward: filter inherited, stdin untouched
    expect(sh).not.toMatch(/python3[^\n]* - <</); // program is never fed on stdin
    expect(sh).toContain("libc.unshare(0x10000000) != -1"); // self-check gates the exec
    expect(sh).toContain('os.execv("/usr/bin/setpriv"');
    expect(sh).toContain('"--inh-caps=-all", "--", *sys.argv[1:]'); // `--` before the check argv
    expect(sh).toMatch(/signal\.signal\(sg, signal\.SIG_DFL\)/); // SIGPIPE/SIGXFSZ ignore must not leak
    expect(sh).toContain("(248, 249, 250, 298, 321, 323, 101, 310, 311, 312)"); // x86_64 add_key/request_key/keyctl/perf_event_open/bpf/userfaultfd
    expect(sh).toContain("(217, 218, 219, 241, 280, 282, 117, 270, 271, 272)"); // aarch64
    expect(sh).toContain("425, 426, 427"); // io_uring
    expect(sh).toMatch(/JGE, 0x40000000, "eperm"/); // x32 ABI guard
    expect(sh).toMatch(/not in \("x86_64", "aarch64"\):\s*raise SystemExit\(1\)/); // fail closed on an unsupported arch
    const m = await import(new URL("../../deploy/checker/run-checks.mjs", import.meta.url).href);
    expect(m.netnsPrefix(1000)).toEqual(NETNS_PREFIX);
    expect(NETNS_PREFIX.every((a, i) => i === 0 || a === "--" || !a.startsWith("/") || a.startsWith("/usr/bin/") || a.startsWith("/bin/") || a.startsWith("/opt/checker/"))).toBe(true);
    expect(NETNS_PREFIX[0]).toBe("/usr/bin/setpriv");
  });

  it("I-3: with --netns the scan runs through the same wrapper as uid 1001; without it, directly", async () => {
    const m = await import(new URL("../../deploy/checker/run-checks.mjs", import.meta.url).href);
    const [cmd, args] = m.scanCommand(true, "/check/out");
    expect([cmd, ...args].slice(0, 9)).toEqual([...m.netnsPrefix(1001)]);
    expect(args.slice(-3)).toEqual([expect.any(String), expect.stringMatching(/scan\.py$/), "/check/out"]);
    expect(m.scanCommand(false, "/check/out")[0]).not.toContain("setpriv");
  });

  it("m-3: scanSpawn strips uid/gid only when wrapped (setpriv needs root); unwrapped root keeps the SCAN_UID drop", async () => {
    const m = await import(new URL("../../deploy/checker/run-checks.mjs", import.meta.url).href);
    const [wCmd, , wOpts] = m.scanSpawn(true, true, "/tmp/x", "/check/out");
    expect(wCmd).toBe("/usr/bin/setpriv");
    expect(wOpts).not.toHaveProperty("uid");
    expect(wOpts).not.toHaveProperty("gid");
    expect(wOpts.cwd).toBe("/tmp/x");
    const [pCmd, , pOpts] = m.scanSpawn(false, true, "/tmp/x", "/check/out");
    expect(pCmd).not.toContain("setpriv");
    expect(pOpts).toMatchObject({ uid: m.SCAN_UID, gid: m.SCAN_UID });
    expect(m.scanSpawn(false, false, "/tmp/x", "/check/out")[2]).not.toHaveProperty("uid");
  });

  it("OW4: a reachable execd still fails closed in isolation mode", async () => {
    const { sdk, calls } = fakeSdk({ run: async (c) => (c.includes("-Urn") ? { exitCode: 4, stdout: "reachable:127.0.0.1:44772\n" } : { exitCode: 0, stdout: "" }) });
    await expect(createCheckerSandbox({ ...cfgOf(sdk), isolation: true }).run(emptyInput, new AbortController().signal)).rejects.toThrow(/probe/);
    expect(calls.files).toHaveLength(0);
  });

  // H-5
  it.each([["no port", "10.0.0.1"], ["empty", ""], ["port 0", "h:0"], ["port too big", "h:70000"], ["path", "h:80/x"], ["no host", ":80"]])("H-5: malformed probe target (%s) throws in the constructor", (_l, t) => {
    const { sdk, calls } = fakeSdk();
    expect(() => createCheckerSandbox(cfgOf(sdk, [t]))).toThrow();
    expect(calls.created).toHaveLength(0);
  });

  // The probe has hard 2 s / 3 s socket timeouts; on a starved machine (the whole suite runs in parallel) its own positive control can
  // time out first and it exits 5 ("control_failed"). That is the fail-closed answer, not a result about the target, so the tests retry it.
  const probeRaw = (...targets: string[]) => execFileAsync(process.execPath, ["-e", CHECKER_PROBE_SCRIPT, ...targets]).then(
    (r) => ({ code: 0, out: r.stdout }),
    (e: { code: number; stdout: string }) => ({ code: e.code, out: e.stdout }),
  );
  const probeOnce = async (...targets: string[]) => {
    let r = await probeRaw(...targets);
    for (let i = 0; i < 4 && r.code === 5; i++) r = await probeRaw(...targets);
    return r;
  };
  // close() resolves only once the port is released, so no fixed sleep is needed before probing it.
  const listen = () =>
    new Promise<{ target: string; close: () => Promise<void> }>((resolve) => {
      const srv = createServer((s) => s.destroy()).listen(0, "127.0.0.1", () => resolve({ target: `127.0.0.1:${(srv.address() as { port: number }).port}`, close: () => new Promise<void>((r) => srv.close(() => r())) }));
    });

  // A port that was just freed can be handed to another process (parallel test files bind port 0 too) before the probe looks at it,
  // and a fixed sleep after close() says nothing about when the OS has released it: take a freed port, confirm in this process
  // that connecting to it is refused, and only then hand it to the probe. Retries if the port was taken in between.
  const refusedTarget = async (): Promise<string> => {
    for (let i = 0; i < 20; i++) {
      const c = await listen();
      c.close();
      const [host, port] = c.target.split(":");
      const refused = await new Promise<boolean>((res) => {
        const s = connectNet({ host, port: Number(port) });
        s.setTimeout(10_000, () => { s.destroy(); res(false); });
        s.once("connect", () => { s.destroy(); res(false); });
        s.once("error", (e: NodeJS.ErrnoException) => res(e.code === "ECONNREFUSED"));
      });
      if (refused) return c.target;
    }
    throw new Error("no refused loopback port found");
  };

  it("H-5: the probe script reports a reachable target (exit 4) and a refused one as blocked (exit 0) after its own positive control", async () => {
    const l = await listen();
    try {
      expect(await probeOnce(l.target)).toMatchObject({ code: 4 });
      const closed = await listen();
      await closed.close();
      expect(await probeOnce(closed.target)).toMatchObject({ code: 0, out: expect.stringContaining("blocked") });
    } finally {
      await l.close();
    }
  }, 60_000);

  it("H-5: with no working connect mechanism the probe fails closed (control failed), never 'blocked'", async () => {
    const r = await execFileAsync(process.execPath, ["-e", "require('node:net').Socket.prototype.connect = function () { throw new Error('no net'); };\n" + CHECKER_PROBE_SCRIPT, "127.0.0.1:1"]).then(
      (x) => ({ code: 0, out: x.stdout }),
      (e: { code: number; stdout: string }) => ({ code: e.code, out: e.stdout }),
    );
    expect(r.code).not.toBe(0);
    expect(r.out).not.toContain("blocked");
  }, 30_000);

  // H-2 / H-3 / H-6 via the real run-checks module
  it("H-2: the runner is spawned with --disable-sigusr1", async () => {
    const dir = (() => { const d = tempDir(); writeFileSync(join(d, "checks.mjs"), `export async function runPublicChecks() { return { results: [], limitations: process.execArgv }; }`); return d; })();
    const out = await new LocalCheckerSandbox({ checkerDir: dir }).run({ snapshotTar: snapshotOf({ "a.txt": "a" }), template: {}, requiredChecks: [], env: {} }, new AbortController().signal);
    expect(out.limitations).toContain("--disable-sigusr1");
  });

  it("H-3: scan runs as the unprivileged scan uid (1001) with a private cwd/HOME when root, and not at all privileged otherwise", async () => {
    const m = await import(RUN_CHECKS_URL);
    const root = m.scanSpawnOptions(true, "/tmp/scan-x");
    expect(root).toMatchObject({ uid: 1001, gid: 1001, cwd: "/tmp/scan-x" });
    expect(root.env.HOME).toBe("/tmp/scan-x");
    expect(Object.keys(root.env).sort()).toEqual(["HOME", "PATH", "PYTHONUTF8"].sort());
    expect(m.scanSpawnOptions(false, "/tmp/scan-x")).not.toHaveProperty("uid");
    expect(m.SCAN_UID).toBe(1001);
    expect(m.SCAN_UID).not.toBe(m.UNPRIVILEGED);
  });

  // H-4
  it("H-4: timeout budget fits inside the host total with margin", async () => {
    const m = await import(RUN_CHECKS_URL);
    expect(m.SCAN_TIMEOUT_MS).toBeLessThanOrEqual(20_000);
    expect(m.RUNNER_TIMEOUT_MS_DEFAULT).toBeLessThanOrEqual(30_000);
    expect(m.SCAN_TIMEOUT_MS).toBeLessThanOrEqual(CHECKER_BUDGET.scan);
    expect(m.CODE_PHASE_TIMEOUT_MS).toBeLessThanOrEqual(CHECKER_BUDGET.code);
    expect(m.RUNNER_TIMEOUT_MS_DEFAULT).toBeLessThanOrEqual(CHECKER_BUDGET.run);
    const worst = CHECKER_BUDGET.create + CHECKER_BUDGET.ready + CHECKER_BUDGET.probe + CHECKER_BUDGET.io + CHECKER_BUDGET.scan + CHECKER_BUDGET.run + CHECKER_BUDGET.code;
    expect(worst + 10_000).toBeLessThanOrEqual(CHECKER_BUDGET.total);
    expect(CHECKER_BUDGET.total).toBe(120_000);
  });

  it("E: runCodePhase fills the first occurrence of each code check, keeps a duplicate, and refuses misaligned results", async () => {
    const m = await import(RUN_CHECKS_URL);
    const dir = tempDir();
    writeFileSync(join(dir, "checks.mjs"), 'export const CODE_CHECK_IDS = new Set(["code.tests"]);\nexport const runCodeCheck = async () => ({ verdict: "pass", errorCode: null });\n');
    const checkDir = tempDir();
    writeFileSync(join(checkDir, "snapshot.tar"), snapshotOf({ "a.txt": "x" }));
    const input = { requiredChecks: ["code.boundary", "code.tests", "code.tests"], template: { t: 1 } };
    const base = () => ({ results: [{ checkId: "code.boundary", verdict: "pass", errorCode: null }, { checkId: "code.tests", verdict: "unavailable", errorCode: null }, { checkId: "code.tests", verdict: "fail", errorCode: "DUPLICATE_CHECK_ID" }], limitations: [] });
    const out = await m.runCodePhase(base(), input, false, dir, checkDir);
    expect(out.results.map((r: { verdict: string }) => r.verdict)).toEqual(["pass", "pass", "fail"]);
    expect(out.results[2].errorCode).toBe("DUPLICATE_CHECK_ID");
    expect(existsSync(join(checkDir, "code"))).toBe(false);
    const bad = base();
    bad.results[1]!.checkId = "code.other";
    expect(await m.runCodePhase(bad, input, false, dir, checkDir)).toBeNull();
    const expired = await m.runCodePhase(base(), input, false, dir, checkDir, -1);
    expect(expired.results[1]).toEqual({ checkId: "code.tests", verdict: "unavailable", errorCode: null });
  });

  it("E I2/I3: test host has its own uid, code host its own PID namespace; one failing check does not poison the others; duplicates fail", async () => {
    const m = await import(RUN_CHECKS_URL);
    expect(m.TEST_UID).toBe(1003);
    expect(new Set([m.TEST_UID, m.UNPRIVILEGED, m.CODE_UID, m.SCAN_UID]).size).toBe(4);
    const iso = m.codeIsolation(true);
    expect(iso.testUid).toBe(m.TEST_UID);
    expect(iso.codePrefix(m.CODE_UID).join(" ")).toMatch(/unshare -Urnpf --kill-child --mount-proc -- \/bin\/sh .*netns-exec\.sh$/);
    expect(iso.prefix(1).join(" ")).not.toContain("-Urnpf");
    const dir = tempDir();
    writeFileSync(join(dir, "checks.mjs"), 'export const CODE_CHECK_IDS = new Set(["code.tests", "code.tests_workspace"]);\nexport const runCodeCheck = async (id) => { if (id === "code.tests") throw new Error("boom"); return { verdict: "pass", errorCode: null }; };\n');
    const checkDir = tempDir();
    writeFileSync(join(checkDir, "snapshot.tar"), snapshotOf({ "a.txt": "x" }));
    const input = { requiredChecks: ["code.tests", "code.tests_workspace", "code.tests"], template: {} };
    const r = (id: string, verdict = "unavailable") => ({ checkId: id, verdict, errorCode: null });
    const out = await m.runCodePhase({ results: [r("code.tests"), r("code.tests_workspace"), r("code.tests")], limitations: [] }, input, false, dir, checkDir);
    expect(out.results.map((x: { verdict: string }) => x.verdict)).toEqual(["unavailable", "pass", "fail"]);
    expect(out.results[2].errorCode).toBe("DUPLICATE_CHECK_ID");
  });

  it("sweepUid parses /proc/<pid>/status: a comm with \") Z \" is not a zombie, every uid field counts", async () => {
    const m = await import(RUN_CHECKS_URL);
    const st = m.parseProcStatus("Name:\tx) Z y\nUmask:\t0022\nState:\tS (sleeping)\nTgid:\t9\nUid:\t1002\t1002\t1002\t1002\nGid:\t1002\t1002\t1002\t1002\n");
    expect(st).toEqual({ uids: [1002, 1002, 1002, 1002], state: "S" });
    expect(m.parseProcStatus("Name:\ta\nState:\tZ (zombie)\nUid:\t0\t1002\t0\t0\n")).toEqual({ uids: [0, 1002, 0, 0], state: "Z" });
  });

  it("runCodePhase gives each code check a fixed slice; after agent code ran, a check left without budget fails (never unavailable)", async () => {
    const m = await import(RUN_CHECKS_URL);
    const dir = tempDir();
    writeFileSync(join(dir, "checks.mjs"), 'export const CODE_CHECK_IDS = new Set(["code.tests", "code.tests_workspace"]);\nexport const seen = [];\nexport const runCodeCheck = async (id, t, d, o) => { seen.push(o.timeoutMs); if (id === "code.tests") await new Promise((r) => setTimeout(r, 4700)); return { verdict: "pass", errorCode: null }; };\n');
    const checkDir = tempDir();
    writeFileSync(join(checkDir, "snapshot.tar"), snapshotOf({ "a.txt": "x" }));
    const input = { requiredChecks: ["code.tests", "code.tests_workspace"], template: {} };
    const r = (id: string) => ({ checkId: id, verdict: "unavailable", errorCode: null });
    const out = await m.runCodePhase({ results: [r("code.tests"), r("code.tests_workspace")], limitations: [] }, input, false, dir, checkDir, 8600);
    const checks = await import(pathToFileURL(join(dir, "checks.mjs")).href);
    expect(checks.seen[0]).toBeLessThanOrEqual(300);
    expect(out.results[1]).toEqual({ checkId: "code.tests_workspace", verdict: "fail", errorCode: "CODE_REGRESSION" });
  }, 15_000);

  it("H-4: readiness wait uses the budget", async () => {
    const { sdk, calls } = fakeSdk();
    await createCheckerSandbox(cfgOf(sdk)).run(emptyInput, new AbortController().signal);
    expect(calls.connects).toEqual([CHECKER_BUDGET.ready / 1000]);
  });

  // H-6
  it("H-6: a spawn error resolves unavailable immediately (no exit event needed)", async () => {
    const m = await import(RUN_CHECKS_URL);
    const t = Date.now();
    expect(await m.runUntrusted(tempDir(), join(tempDir(), "no-such-node"))).toBeNull();
    expect(Date.now() - t).toBeLessThan(1500);
  });

  it("H-6: output is read on close; an escaped pipe holder cannot hang the run", async () => {
    const dir = fakeCheckerDir(`
      import { spawn } from "node:child_process";
      export async function runPublicChecks() {
        spawn(process.execPath, ["-e", "setTimeout(() => {}, 3500)"], { detached: true, stdio: ["ignore", "inherit", "ignore"] }).unref();
        return { results: [{ checkId: "prof.artifacts", verdict: "pass", errorCode: null }], limitations: [] };
      }`);
    const t = Date.now();
    const out = await new LocalCheckerSandbox({ checkerDir: dir }).run({ snapshotTar: snapshotOf({ "a.txt": "a" }), template: {}, requiredChecks: ["prof.artifacts"], env: {} }, new AbortController().signal);
    expect(Date.now() - t).toBeLessThan(10_000);
    expect(out.results[0]).toMatchObject({ checkId: "prof.artifacts" });
    await new Promise((r) => setTimeout(r, 2500)); // let the escapee exit so Windows can delete the temp dir
  }, 20_000);

  // H-7
  it("H-7: scan_failed is a fresh object every time", () => {
    const bad = JSON.stringify({ schema: 1, checksVersion: "v", results: [], limitations: [], scan: { status: "weird" } });
    const a = parseCheckerStdout(bad);
    const b = parseCheckerStdout(bad);
    expect(a.scan).not.toBe(b.scan);
    a.scan!.files.push({ path: "x", status: "x", findings: [] });
    a.scan!.versions.rules = "tampered";
    expect(b.scan).toEqual({ status: "scan_failed", files: [], versions: { detectSecrets: "", anydoc: "", rules: "" } });
  });
});

function fakeCheckerDir(body: string) {
  const d = tempDir();
  writeFileSync(join(d, "checks.mjs"), body);
  return d;
}

describe("B1 IPv6 probe targets", () => {
  it("splitHostPort strips brackets", () => {
    expect(splitHostPort("[::1]:8080")).toEqual({ host: "::1", port: 8080 });
    expect(splitHostPort("host:80").host).toBe("host");
  });
  it("probe script finds a listener on [::1]", async () => {
    const srv = net.createServer((c) => c.destroy());
    const ok = await new Promise<boolean>((r) => { srv.once("error", () => r(false)); srv.listen(0, "::1", () => r(true)); });
    if (!ok) return; // no IPv6 loopback on this host
    const port = (srv.address() as net.AddressInfo).port;
    const r = spawnSync(process.execPath, ["-e", CHECKER_PROBE_SCRIPT, `[::1]:${port}`], { encoding: "utf8" });
    srv.close();
    expect(r.status).toBe(4);
    expect(r.stdout).toContain("reachable");
  });
});
