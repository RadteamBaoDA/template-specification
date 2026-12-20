import { createRealSdk, splitHostPort, type SdkFacade } from "../sandbox.js";
import { CHECK_CODES } from "./templates.js";

type CheckVerdict = "pass" | "fail" | "unavailable";
const VERDICTS: readonly string[] = ["pass", "fail", "unavailable"];
export const SCAN_STATUSES = ["clean", "pii_warn", "secret_blocked", "scan_failed"] as const;

// Task 9 scan output. USER-FACING ONLY (download gating, UI): never put it in the outbox, logs, buckets or
// anything the learner sees, and never let it influence the verdict (§7.2).
export interface ScanResult {
  status: (typeof SCAN_STATUSES)[number];
  files: { path: string; status: string; findings: { type: string; count: number; ranges: [number, number][]; lang: string }[] }[];
  versions: { detectSecrets: string; anydoc: string; rules: string };
}

// Output of deploy/checker/run-checks.mjs after the trust-boundary strip: no `detail` (AR-1).
export interface CheckerOutput {
  schema: 1;
  checksVersion: string;
  results: { checkId: string; verdict: CheckVerdict; errorCode: string | null }[];
  limitations: string[];
  scan: ScanResult | null;
}

export interface Verdict {
  verdict: CheckVerdict;
  code: string;
  failed: { checkId: string; errorCode: string }[];
  findings: string[];
}

// A fresh object each time: callers may mutate what they receive.
const scanFailed = (): ScanResult => ({ status: "scan_failed", files: [], versions: { detectSecrets: "", anydoc: "", rules: "" } });
const isObj = (v: unknown): v is Record<string, unknown> => typeof v === "object" && v !== null && !Array.isArray(v);
const str = (v: unknown): string => {
  if (typeof v !== "string") throw new Error("bad scan field");
  return v;
};
const num = (v: unknown): number => {
  if (typeof v !== "number" || !Number.isFinite(v)) throw new Error("bad scan field");
  return v;
};

// A malformed scan never throws: it is user-facing only, so it degrades to scan_failed (the verdict is unaffected).
function sanitizeScan(raw: unknown): ScanResult | null {
  if (raw === null || raw === undefined) return null;
  try {
    if (!isObj(raw) || !SCAN_STATUSES.includes(raw.status as never)) return scanFailed();
    const status = raw.status as ScanResult["status"];
    if (status === "scan_failed" && raw.files === undefined) return scanFailed();
    if (!Array.isArray(raw.files) || !isObj(raw.versions)) return scanFailed();
    return {
      status,
      files: raw.files.map((f) => {
        if (!isObj(f) || !Array.isArray(f.findings)) throw new Error("bad scan file");
        return {
          path: str(f.path),
          status: str(f.status),
          findings: f.findings.map((x) => {
            if (!isObj(x) || !Array.isArray(x.ranges)) throw new Error("bad finding");
            return {
              type: str(x.type),
              count: num(x.count),
              ranges: x.ranges.map((r): [number, number] => {
                if (!Array.isArray(r) || r.length !== 2) throw new Error("bad range");
                return [num(r[0]), num(r[1])];
              }),
              lang: str(x.lang),
            };
          }),
        };
      }),
      versions: { detectSecrets: str(raw.versions.detectSecrets), anydoc: str(raw.versions.anydoc), rules: str(raw.versions.rules) },
    };
  } catch {
    return scanFailed();
  }
}

// Requires exactly one non-empty stdout line (a second line means something else wrote to the channel) and
// keeps only checkId / verdict / errorCode per result (AR-1: `detail` stops here).
export function parseCheckerStdout(stdout: string): CheckerOutput {
  const lines = stdout.split("\n").filter((l) => l.trim() !== "");
  if (lines.length !== 1) throw new Error(`checker output must be exactly one line (got ${lines.length})`);
  let parsed: unknown;
  try {
    parsed = JSON.parse(lines[0]!);
  } catch {
    throw new Error("checker output is not JSON");
  }
  if (!isObj(parsed) || parsed.schema !== 1 || !Array.isArray(parsed.results)) throw new Error("checker output has an unexpected shape");
  const results = parsed.results.map((r) => {
    if (!isObj(r) || typeof r.checkId !== "string" || !VERDICTS.includes(r.verdict as string)) throw new Error("checker output has an invalid result");
    if (r.errorCode !== null && typeof r.errorCode !== "string") throw new Error("checker output has an invalid result");
    return { checkId: r.checkId, verdict: r.verdict as CheckVerdict, errorCode: r.errorCode };
  });
  return {
    schema: 1,
    checksVersion: typeof parsed.checksVersion === "string" ? parsed.checksVersion : "",
    results,
    limitations: Array.isArray(parsed.limitations) ? parsed.limitations.filter((l): l is string => typeof l === "string") : [],
    scan: sanitizeScan(parsed.scan),
  };
}

const ORDER = new Map(CHECK_CODES.map((c) => [c.checkId, c]));

// Fails closed: no required checks, or a missing, duplicated, unknown or unavailable mandatory check, never
// yields "pass". The scan is ignored on purpose (§7.2). A definite failure takes precedence over unavailability;
// among failures the CHECK_CODES order decides.
export function evaluate(output: CheckerOutput, requiredChecks: string[]): Verdict {
  const required = [...new Set(requiredChecks)];
  const byId = new Map<string, CheckerOutput["results"]>();
  for (const r of output.results) byId.set(r.checkId, [...(byId.get(r.checkId) ?? []), r]);

  let unavailable = required.length === 0;
  let noTests = false; // a workspace with no user test files is incomplete, not a quality failure (own code)
  const failed: { checkId: string; errorCode: string; order: number }[] = [];
  for (const id of required) {
    const entry = ORDER.get(id);
    const rs = byId.get(id);
    const r = rs?.length === 1 ? rs[0] : undefined;
    if (!entry || !r || r.verdict === "unavailable") {
      unavailable = true;
    } else if (r.verdict === "fail" && r.errorCode === "CODE_NO_TESTS") {
      noTests = true;
    } else if (r.verdict === "fail") {
      failed.push({ checkId: id, errorCode: entry.code, order: entry.order });
    } else if (r.verdict !== "pass") {
      unavailable = true;
    }
  }
  failed.sort((a, b) => a.order - b.order);
  const failedOut = failed.map(({ checkId, errorCode }) => ({ checkId, errorCode }));
  const findings = failedOut.map((f) => `${f.checkId}: ${f.errorCode}`);

  if (failed.length > 0) return { verdict: "fail", code: failed[0]!.errorCode, failed: failedOut, findings };
  if (unavailable || noTests) return { verdict: "unavailable", code: noTests && !unavailable ? "CODE_NO_TESTS" : "CHECK_UNAVAILABLE", failed: [], findings: [] };
  return { verdict: "pass", code: "OK", failed: [], findings: [] };
}

// ---- Disposable checker sandbox (ACHL): no grant, no proxy env, killed when the run ends ----

export interface CheckerRunInput {
  snapshotTar: Buffer; // full workspace snapshot, including task inputs
  template: unknown;
  requiredChecks: string[];
  env?: { rendererAvailable?: boolean; serviceAvailable?: boolean };
}

export interface CheckerSandbox {
  run(input: CheckerRunInput, signal: AbortSignal): Promise<CheckerOutput>;
}

export interface CheckerSandboxConfig {
  domain: string;
  apiKey?: string;
  protocol: "http" | "https";
  image: string; // settings.checkerImage
  /** host:port targets (management plane, proxy, gateway) the sandbox must NOT reach; at least one. */
  probeTargets: string[];
  /** Default true. False only where the server rejects a networkPolicy (docker user-defined network): egress is then enforced by the host firewall and the probe. */
  networkPolicy?: boolean;
  /** Default true (same as config.ts ACHL_CHECKER_ISOLATION; only an explicit false turns it off). True: untrusted code, the scan and the probe run in an empty user+network namespace (execd unreachable, no nested userns); needs the confinement-free container (no seccomp/apparmor, SYS_ADMIN) the server grants for bootstrap.execd.isolation. */
  isolation?: boolean;
  sdk?: SdkFacade;
}

// Runs as `node -e` under uid 1000; argv[1..] are host:port targets. It first proves its own connect mechanism
// against a listener it starts on loopback (exit 5 if that fails, so a broken tool can never read as "blocked"),
// then tries every target in parallel: any successful connect is exit 4, otherwise "blocked" exit 0.
export const CHECKER_PROBE_SCRIPT = String.raw`
const net = require("node:net");
const connect = (host, port, ms) => new Promise((resolve) => {
  const s = net.connect({ host, port });
  const done = (ok) => { s.destroy(); resolve(ok); };
  s.setTimeout(ms, () => done(false));
  s.once("connect", () => done(true));
  s.once("error", (e) => done(net.isIP(host) && (e.code === "ENOTFOUND" || e.code === "EAI_AGAIN") ? "bad" : false));
});
(async () => {
  const srv = net.createServer((c) => c.destroy());
  const port = await new Promise((res, rej) => { srv.once("error", rej); srv.listen(0, "127.0.0.1", () => res(srv.address().port)); }).catch(() => 0);
  const control = port ? await connect("127.0.0.1", port, 2000).catch(() => false) : false;
  srv.close();
  if (!control) { console.log("control_failed"); process.exit(5); }
  const targets = process.argv.slice(1);
  const hits = (await Promise.all(targets.map(async (t) => {
    const i = t.lastIndexOf(":");
    const h = t.slice(0, i);
    const r = await connect(h.startsWith("[") && h.endsWith("]") ? h.slice(1, -1) : h, Number(t.slice(i + 1)), 3000);
    return r === "bad" ? "bad" : r ? t : null;
  }))).filter(Boolean);
  if (hits.includes("bad")) { console.log("control_failed"); process.exit(5); }
  if (hits.length) { console.log("reachable:" + hits[0]); process.exit(4); }
  console.log("blocked");
})().catch(() => { console.log("control_failed"); process.exit(5); });
`;

// Time budget (ms) for one run; the worst case of every stage must fit inside `total` with margin. The scan and run
// values mirror SCAN_TIMEOUT_MS / RUNNER_TIMEOUT_MS_DEFAULT in deploy/checker/run-checks.mjs (a test pins both).
//   create 15 + ready 20 + probe 5 + io (mkdir, writes, decode) 15 + scan 15 + run 30 + code 10 = 110 s; 10 s margin
//   (code = the isolated code.tests phase after the runner; author's call: it uses half the old margin, the total stays 120 s).
export const CHECKER_BUDGET = { total: 120_000, create: 15_000, ready: 20_000, probe: 5_000, io: 15_000, scan: 15_000, run: 30_000, code: 10_000 } as const;
const CHECKER_TOTAL_TIMEOUT_MS = CHECKER_BUDGET.total;
const CHECKER_TTL_SECONDS = 120;
const CHECKER_READY_TIMEOUT_SECONDS = CHECKER_BUDGET.ready / 1000;
// The in-sandbox execd listens here; the SDK creates sandboxes with secureAccess:false and that option only gates
// the external ingress gateway (Kubernetes), not loopback, so reachability is probed instead of trusted.
const EXECD_LOOPBACK = "127.0.0.1:44772";
const CHECKER_UID = 1000; // `node` in the base image; only the probe and the checks themselves run as this uid
const CHECKER_DIR = "/check";
// Same wrapper run-checks.mjs puts around the runner: uid 1000, own user+network namespace, loopback only, no capabilities.
// Absolute paths; a test pins this to run-checks.mjs netnsPrefix(1000).
export const NETNS_PREFIX = ["/usr/bin/setpriv", "--reuid=1000", "--regid=1000", "--clear-groups", "/usr/bin/unshare", "-Urn", "--", "/bin/sh", "/opt/checker/netns-exec.sh"];

export function createCheckerSandbox(cfg: CheckerSandboxConfig): CheckerSandbox {
  if (cfg.probeTargets.length === 0) throw new Error("checker sandbox needs at least one egress probe target");
  for (const t of cfg.probeTargets) splitHostPort(t);
  const probeTargets = [EXECD_LOOPBACK, ...cfg.probeTargets];
  const isolation = cfg.isolation ?? true;
  const sdk = cfg.sdk ?? createRealSdk({ domain: cfg.domain, apiKey: cfg.apiKey, protocol: cfg.protocol });
  // Inputs are root-owned: run-checks.mjs runs as root and drops to uid 1000 only for the checks themselves.
  const owner = { owner: "root", group: "root" };
  return {
    async run(input, outerSignal) {
      const signal = AbortSignal.any([outerSignal, AbortSignal.timeout(CHECKER_TOTAL_TIMEOUT_MS)]);
      const asRoot = { uid: 0, gid: 0, workingDirectory: CHECKER_DIR };
      let id: string | undefined;
      try {
        const created = await sdk.create({
          image: cfg.image,
          entrypoint: ["sleep", "infinity"],
          metadata: { achlChecker: "1" },
          timeoutSeconds: CHECKER_TTL_SECONDS,
          signal,
          skipHealthCheck: true,
          ...(cfg.networkPolicy === false ? {} : { networkPolicy: { defaultAction: "deny" as const } }),
          ...(isolation ? { extensions: { "bootstrap.execd.isolation": "enable" } } : {}),
        });
        id = created.id;
        await created.close().catch(() => {});
        const handle = await sdk.connect(id, { readyTimeoutSeconds: CHECKER_READY_TIMEOUT_SECONDS, signal });
        try {
          // Isolation: the probe runs as root through the same wrapper as the checks (empty netns, lo up, then uid 1000), so it proves what the checks see.
          const probe = isolation
            ? await handle.run([...NETNS_PREFIX, "node", "-e", CHECKER_PROBE_SCRIPT, ...probeTargets], { uid: 0, gid: 0 }, signal)
            : await handle.run(["node", "-e", CHECKER_PROBE_SCRIPT, ...probeTargets], { uid: CHECKER_UID, gid: CHECKER_UID }, signal);
          if (probe.exitCode !== 0) throw new Error(`checker sandbox egress probe failed: ${probe.stdout.trim()}`);
          // Isolation: the probe above ran in an EMPTY netns, so it says nothing about the container's own netns (where root run-checks and
          // execd live). Probe that too, as uid 1000 without the wrapper, against the egress targets only (execd is reachable there by
          // design): with networkPolicy off, a missing host firewall must fail closed here instead of going unnoticed.
          if (isolation) {
            const outer = await handle.run(["node", "-e", CHECKER_PROBE_SCRIPT, ...probeTargets.slice(1)], { uid: CHECKER_UID, gid: CHECKER_UID }, signal);
            if (outer.exitCode !== 0) throw new Error(`checker sandbox container egress probe failed: ${outer.stdout.trim()}`);
          }
          await handle.createDirectories([{ path: CHECKER_DIR, mode: 755, ...owner }]);
          // The SDK file write takes text, so the tar travels base64-encoded and is decoded in the sandbox.
          await handle.writeFiles([
            { path: `${CHECKER_DIR}/input.json`, data: JSON.stringify({ template: input.template, requiredChecks: input.requiredChecks, env: input.env ?? {} }), mode: 644, ...owner },
            { path: `${CHECKER_DIR}/snapshot.b64`, data: input.snapshotTar.toString("base64"), mode: 600, ...owner },
          ]);
          const decode = await handle.run(
            ["sh", "-c", `base64 -d ${CHECKER_DIR}/snapshot.b64 > ${CHECKER_DIR}/snapshot.tar && rm -f ${CHECKER_DIR}/snapshot.b64`],
            asRoot,
            signal,
          );
          if (decode.exitCode !== 0) throw new Error("checker snapshot decode failed");
          const result = await handle.run(["node", "--disable-sigusr1", "/opt/checker/run-checks.mjs", ...(isolation ? ["--netns"] : [])], asRoot, signal);
          if (result.exitCode !== 0) throw new Error(`checker run failed (exit ${result.exitCode})`);
          return parseCheckerStdout(result.stdout);
        } finally {
          await handle.close().catch(() => {});
        }
      } finally {
        if (id !== undefined) await sdk.kill(id).catch(() => {});
      }
    },
  };
}
