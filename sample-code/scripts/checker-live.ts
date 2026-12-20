// Live checker isolation check against a RUNNING OpenSandbox (run inside the compose e2e network namespace). Not part of CI.
//   docker compose --profile e2e run --rm --entrypoint sh e2e -c 'npx tsx scripts/checker-live.ts'
// Creates disposable checker sandboxes (killed at the end) and prints one PASS/FAIL line per fact; exit 1 on any FAIL.
//   A. positive control: execd 127.0.0.1:44772 IS reachable from uid 1000 in the plain checker sandbox.
//   B. mitigation: the same probe through the empty user+network namespace wrapper reports it blocked (the control listener still works).
//   D. the wrapper forbids nested user namespaces: `unshare -U true` fails inside it (seccomp filter), a planted socket.py in the cwd is not imported, and ordinary threads still start (D3).
//   C. the real createCheckerSandbox (isolation on) runs the pinned checks end to end and returns a trusted result.
import { Sandbox } from "@alibaba-group/opensandbox";
import { loadSettings, sandboxClientConfig } from "../app/config.js";
import { CHECKER_PROBE_SCRIPT, NETNS_PREFIX, createCheckerSandbox } from "../app/achl/checker.js";
import { createRealSdk } from "../app/sandbox.js";

const settings = loadSettings(process.env);
const cfg = sandboxClientConfig(settings);
const conn = { domain: cfg.domain, apiKey: cfg.apiKey, protocol: cfg.protocol };
const sdk = createRealSdk(conn);
const signal = AbortSignal.timeout(180_000);
let failed = 0;
const report = (ok: boolean, what: string, detail: string) => {
  if (!ok) failed++;
  console.log(`${ok ? "PASS" : "FAIL"} ${what}: ${detail}`);
};

async function withSandbox<T>(extensions: Record<string, string> | undefined, fn: (h: Awaited<ReturnType<typeof sdk.connect>>) => Promise<T>): Promise<T> {
  const created = await Sandbox.create({ connectionConfig: conn, image: settings.checkerImage, entrypoint: ["sleep", "infinity"], metadata: { achlChecker: "1", ow4Live: "1" }, timeoutSeconds: 120, signal, skipHealthCheck: true, ...(extensions ? { extensions } : {}) } as Parameters<typeof Sandbox.create>[0] & { extensions?: Record<string, string> });
  const id = created.id;
  await created.close().catch(() => {});
  try {
    const h = await sdk.connect(id, { readyTimeoutSeconds: 20, signal });
    try {
      return await fn(h);
    } finally {
      await h.close().catch(() => {});
    }
  } finally {
    await sdk.kill(id).catch(() => {});
  }
}

const uid1000 = { uid: 1000, gid: 1000, workingDirectory: "/tmp" };
const root = { uid: 0, gid: 0, workingDirectory: "/tmp" };

// A + B in one sandbox that has the capability, so both probes see the same container.
await withSandbox({ "bootstrap.execd.isolation": "enable" }, async (h) => {
  const before = await h.run(["node", "-e", CHECKER_PROBE_SCRIPT, "127.0.0.1:44772"], uid1000, signal);
  report(before.exitCode === 4, "A. execd reachable from uid 1000 without the mitigation (positive control)", `exit=${before.exitCode} ${before.stdout.trim()}`);
  const after = await h.run([...NETNS_PREFIX, "node", "-e", CHECKER_PROBE_SCRIPT, "127.0.0.1:44772"], root, signal);
  report(after.exitCode === 0 && after.stdout.trim() === "blocked", "B. execd blocked from uid 1000 in the empty netns (control listener ok)", `exit=${after.exitCode} ${after.stdout.trim()}`);
  // D1: untrusted code inside the wrapper must not be able to create a nested user namespace (positive control: it can outside the wrapper).
  const outside = await h.run(["sh", "-c", "unshare -U true && echo nested_ok"], uid1000, signal);
  report(outside.exitCode === 0 && outside.stdout.includes("nested_ok"), "D0. unshare -U works outside the wrapper (positive control)", `exit=${outside.exitCode} ${outside.stdout.trim()}`);
  // "inside" must be printed: a wrapper that itself exits 1 (e.g. the seccomp install failed) must not count as PASS.
  const inside = await h.run([...NETNS_PREFIX, "sh", "-c", "echo inside; unshare -U true && echo nested_ok"], root, signal);
  report(inside.stdout.includes("inside") && inside.exitCode !== 0 && !inside.stdout.includes("nested_ok"), "D1. unshare -U fails inside the wrapper (seccomp filter)", `exit=${inside.exitCode} ${inside.stdout.trim()}`);
  // D3: the same filter must not break ordinary threads (clone3 -> ENOSYS -> clone fallback).
  const threads = await h.run([...NETNS_PREFIX, "node", "-e", "const {Worker}=require('node:worker_threads');new Worker('process.exit(0)',{eval:true}).on('exit',c=>{console.log('worker_ok',c);process.exit(c)})"], root, signal);
  report(threads.exitCode === 0 && threads.stdout.includes("worker_ok"), "D3. a node worker thread still starts inside the wrapper", `exit=${threads.exitCode} ${threads.stdout.trim()}`);
  const pyThr = await h.run([...NETNS_PREFIX, "/usr/bin/python3", "-c", "import threading;t=threading.Thread(target=lambda:print('thread_ok'));t.start();t.join()"], root, signal);
  report(pyThr.exitCode === 0 && pyThr.stdout.includes("thread_ok"), "D3b. a python thread still starts inside the wrapper", `exit=${pyThr.exitCode} ${pyThr.stdout.trim()}`);
  // D2: a socket.py planted in the cwd must not run (python -I -S, cwd /). A wrapper that imported it would print PWNED and/or exit non-zero.
  const planted = await h.run(["sh", "-c", "mkdir -p /tmp/plant && echo 'print(\"PWNED\")' > /tmp/plant/socket.py && cd /tmp/plant && " + NETNS_PREFIX.map((a) => `'${a}'`).join(" ") + " echo ran"], root, signal);
  report(planted.exitCode === 0 && !planted.stdout.includes("PWNED") && planted.stdout.includes("ran"), "D2. a planted socket.py in the cwd is not imported by the wrapper", `exit=${planted.exitCode} ${planted.stdout.trim()}`);
});

// C: the production path. A minimal ustar snapshot with one file.
function tarOf(name: string, text: string): Buffer {
  const body = Buffer.from(text);
  const h = Buffer.alloc(512);
  h.write(name, 0);
  h.write("0000644\0", 100);
  h.write("0000000\0", 108);
  h.write("0000000\0", 116);
  h.write(body.length.toString(8).padStart(11, "0") + "\0", 124);
  h.write("00000000000\0", 136);
  h.write("        ", 148);
  h.write("0", 156);
  h.write("ustar\0" + "00", 257);
  let sum = 0;
  for (const b of h) sum += b;
  h.write(sum.toString(8).padStart(6, "0") + "\0 ", 148);
  const pad = Buffer.alloc((512 - (body.length % 512)) % 512);
  return Buffer.concat([h, body, pad, Buffer.alloc(1024)]);
}
try {
  const checker = createCheckerSandbox({ ...conn, image: settings.checkerImage, networkPolicy: settings.checkerNetworkPolicy ?? true, isolation: settings.checkerIsolation ?? true, probeTargets: [cfg.managementHostPort, cfg.proxyProbeHostPort] });
  const out = await checker.run({ snapshotTar: tarOf("report.md", "TOTAL: 1\n"), template: {}, requiredChecks: ["prof.artifacts"], env: {} }, signal);
  const trusted = !out.limitations.some((l) => /did not produce a trusted result/.test(l));
  report(trusted && out.scan?.status !== "scan_failed", "C. createCheckerSandbox (isolation) returns a trusted checker result", JSON.stringify({ results: out.results, limitations: out.limitations, scan: out.scan?.status }));
} catch (e) {
  report(false, "C. createCheckerSandbox (isolation)", e instanceof Error ? e.message : String(e));
}
process.exit(failed ? 1 : 0);
