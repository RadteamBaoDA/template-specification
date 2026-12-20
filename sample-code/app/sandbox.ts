import { execFile } from "node:child_process";
import { randomBytes } from "node:crypto";
import { mkdtemp, readFile, rm, writeFile } from "node:fs/promises";
import { isIP } from "node:net";
import { tmpdir } from "node:os";
import { join } from "node:path";
import tls from "node:tls";
import { promisify } from "node:util";
import { Sandbox, SandboxApiException, SandboxManager } from "@alibaba-group/opensandbox";
import { parseCheckerStdout, type CheckerOutput } from "./achl/checker.js";

const execFileAsync = promisify(execFile);

// Create outcome unknown (timeout/network after the request was sent) and no sandbox id known.
export class AmbiguousCreateError extends Error {}

export interface RunSandbox {
  id: string;
  wssUrl: string; // wss://<endpoint-host>:<port>/stream
  ca: string; // per-run CA PEM (memory only)
  servername: string; // host part matching the cert SAN
  agentToken: string; // wss-serve auth token (memory only)
}

export interface ProvisionOptions {
  proxyBaseUrl: string;
  bearer: string;
  model: string;
  signal: AbortSignal;
}

export interface AchlProvisionOptions {
  files: Array<{ path: string; data: string | Buffer; mode: number }>;
  signal: AbortSignal;
}

export interface SandboxClient {
  create(runId: string, signal: AbortSignal): Promise<{ id: string }>;
  provision(id: string, opts: ProvisionOptions): Promise<RunSandbox>;
  /** ACHL: starts the TLS bridge (not wss-serve) after writing opts.files; /achl/** is read-only to the agent by mode only (dirs 755, files 444, owned by the execd user = uid 1000: the agent can still chmod/replace them, owner open point); grant files go under /home/agent/.achl-secret (agent 700). */
  provisionAchl(id: string, opts: AchlProvisionOptions): Promise<RunSandbox>;
  findByRun(runId: string): Promise<string[]>;
  destroy(id: string): Promise<void>;
}

// ---- SDK facade: the only place that touches @alibaba-group/opensandbox ----

export interface SdkWriteEntry {
  path: string;
  data: string | Uint8Array;
  mode: number;
  owner: string;
  group: string;
}

export interface SdkRunOpts {
  background?: boolean;
  uid?: number;
  gid?: number;
  envs?: Record<string, string>;
  workingDirectory?: string;
}

export interface SdkRunResult {
  exitCode: number | null;
  stdout: string;
}

export interface SdkHandle {
  id: string;
  getEndpoint(port: number): Promise<{ endpoint: string }>;
  createDirectories(entries: { path: string; mode: number; owner: string; group: string }[]): Promise<void>;
  writeFiles(entries: SdkWriteEntry[]): Promise<void>;
  run(command: string[], opts: SdkRunOpts, signal?: AbortSignal): Promise<SdkRunResult>;
  close(): Promise<void>;
}

export interface SdkFacade {
  create(opts: {
    image: string;
    entrypoint: string[];
    metadata: Record<string, string>;
    timeoutSeconds: number;
    signal: AbortSignal;
    /** Always true: only the create POST is abortable, so the id is returned; readiness is waited for in connect. */
    skipHealthCheck: true;
    /** Explicit egress policy; omitted for agent sandboxes. */
    networkPolicy?: { defaultAction: "deny" | "allow" };
    /** Server extensions, passed through (checker: bootstrap.execd.isolation removes seccomp/apparmor confinement and adds SYS_ADMIN so uid 1000 may create a user+network namespace; netns-exec.sh then forbids nested userns). */
    extensions?: Record<string, string>;
  }): Promise<SdkHandle>;
  /** Waits for readiness (health check) within readyTimeoutSeconds. */
  connect(id: string, opts: { readyTimeoutSeconds: number; signal: AbortSignal }): Promise<SdkHandle>;
  /** Returns the state, or null when the server answers 404. */
  getState(id: string): Promise<string | null>;
  list(metadata: Record<string, string>): Promise<{ id: string; state: string }[]>;
  /** Rejects with SandboxApiException(404) when the sandbox is already gone. */
  kill(id: string): Promise<void>;
  ping(): Promise<void>;
}

const isNotFound = (e: unknown) => e instanceof SandboxApiException && e.statusCode === 404;
// Only these mean the server definitely did not create anything; any other failure leaves the outcome unknown.
const DEFINITE_REJECTIONS = new Set([400, 401, 403, 422]);
const isClientRejection = (e: unknown) => e instanceof SandboxApiException && DEFINITE_REJECTIONS.has(e.statusCode as number);

export interface SdkConfig {
  domain: string;
  apiKey?: string;
  protocol: "http" | "https";
}

export function createRealSdk(cfg: SdkConfig): SdkFacade {
  const connectionConfig = { domain: cfg.domain, apiKey: cfg.apiKey, protocol: cfg.protocol };
  // A manager per call so its HTTP agent is always released via close().
  const withManager = async <T>(fn: (m: SandboxManager) => Promise<T>): Promise<T> => {
    const m = SandboxManager.create({ connectionConfig });
    try {
      return await fn(m);
    } finally {
      await m.close();
    }
  };
  const wrap = (s: Sandbox): SdkHandle => ({
    id: s.id,
    getEndpoint: (port) => s.getEndpoint(port),
    createDirectories: (e) => s.files.createDirectories(e),
    writeFiles: (e) => s.files.writeFiles(e),
    run: async (command, opts, signal) => {
      const x = await s.commands.run(command, opts, undefined, signal);
      return { exitCode: x.exitCode ?? null, stdout: x.logs.stdout.map((m) => m.text).join("") };
    },
    close: () => s.close(),
  });
  return {
    create: async (o) => wrap(await Sandbox.create({ connectionConfig, ...o } as Parameters<typeof Sandbox.create>[0] & { extensions?: Record<string, string> })),
    connect: async (id, o) =>
      wrap(await Sandbox.connect({ sandboxId: id, connectionConfig, skipHealthCheck: false, readyTimeoutSeconds: o.readyTimeoutSeconds, signal: o.signal })),
    getState: (id) =>
      withManager(async (m) => {
        try {
          return (await m.getSandboxInfo(id)).status.state;
        } catch (e) {
          if (isNotFound(e)) return null;
          throw e;
        }
      }),
    list: (metadata) =>
      withManager(async (m) => {
        const out: { id: string; state: string }[] = [];
        for (let page = 1; ; page++) {
          const r = await m.listSandboxInfos({ metadata, page, pageSize: 100 });
          for (const i of r.items) out.push({ id: i.id, state: i.status.state });
          if (!r.pagination?.hasNextPage) return out;
        }
      }),
    kill: (id) => withManager((m) => m.killSandbox(id)),
    ping: () => withManager((m) => m.listSandboxInfos({ pageSize: 1 })).then(() => undefined),
  };
}

// ---- TLS material (host openssl CLI; Node cannot mint X.509) ----

export interface RunTls {
  ca: string;
  cert: string;
  key: string;
}
export type OpensslFn = (host: string) => Promise<RunTls>;

export async function generateRunTls(host: string): Promise<RunTls> {
  const dir = await mkdtemp(join(tmpdir(), "agent-sample-tls-"));
  try {
    const openssl = (args: string[]) => execFileAsync("openssl", args, { cwd: dir });
    const san = isIP(host) ? `IP:${host}` : `DNS:${host}`;
    await writeFile(
      join(dir, "server.ext"),
      `subjectAltName=${san}\nbasicConstraints=CA:FALSE\nkeyUsage=critical,digitalSignature,keyEncipherment\nextendedKeyUsage=serverAuth\n`,
    );
    await openssl([
      "req", "-x509", "-newkey", "rsa:2048", "-nodes",
      "-keyout", "ca.key", "-out", "ca.pem", "-days", "1",
      "-subj", "/CN=agent-sample-run-ca",
      "-addext", "basicConstraints=critical,CA:TRUE",
      "-addext", "keyUsage=critical,keyCertSign,cRLSign",
    ]);
    await openssl(["genpkey", "-algorithm", "RSA", "-pkeyopt", "rsa_keygen_bits:2048", "-out", "server.key"]);
    await openssl(["req", "-new", "-key", "server.key", "-subj", `/CN=${host}`, "-out", "server.csr"]);
    await openssl([
      "x509", "-req", "-in", "server.csr", "-CA", "ca.pem", "-CAkey", "ca.key", "-CAcreateserial",
      "-days", "1", "-extfile", "server.ext", "-out", "server.pem",
    ]);
    return {
      ca: await readFile(join(dir, "ca.pem"), "utf8"),
      cert: await readFile(join(dir, "server.pem"), "utf8"),
      key: await readFile(join(dir, "server.key"), "utf8"),
    };
  } finally {
    await rm(dir, { recursive: true, force: true });
  }
}

// ---- Sandbox-side probes ----

// Runs inside the sandbox: $1/$2 proxy host/port, $3/$4 management host/port, $5 token file, $6.. extra host:port
// management targets (e.g. a gateway path). Management and every extra target must refuse the connection.
// Proxy must answer an HTTP 404 status line; management must refuse the connection.
export const PROBE_SCRIPT = String.raw`
set -u
proxy_line=$(timeout 5 bash -c 'exec 3<>"/dev/tcp/$1/$2" && printf "GET /v1/__agent_sample_probe__ HTTP/1.0\r\nHost: probe\r\n\r\n" >&3 && IFS= read -r l <&3 && printf "%s" "$l"' _ "$1" "$2" 2>/dev/null) || proxy_line=""
case "$proxy_line" in "HTTP/1."*" 404"*) echo "proxy_probe=ok" ;; *) echo "proxy_probe=fail"; exit 3 ;; esac
if timeout 5 bash -c 'exec 3<>"/dev/tcp/$1/$2"' _ "$3" "$4" 2>/dev/null; then echo "management_probe=reachable"; exit 4; fi
token=$5
shift 5
for t in "$@"; do
  case "$t" in *:*:*|\[*) echo "management_probe=unsupported_ipv6:$t"; exit 5 ;; esac
  IFS=: read -r h p <<<"$t"
  if timeout 5 bash -c 'exec 3<>"/dev/tcp/$1/$2"' _ "$h" "$p" 2>/dev/null; then echo "management_probe=reachable:$t"; exit 4; fi
done
echo "management_probe=blocked"
[ "$(stat -c '%a %U' "$token")" = "600 agent" ] || { echo "token_mode=bad"; exit 5; }
echo "token_mode=ok"
`;

export function splitHostPort(value: string): { host: string; port: number } {
  const i = value.lastIndexOf(":");
  const port = Number(value.slice(i + 1));
  if (i <= 0 || value.includes("/") || !Number.isInteger(port) || port <= 0 || port > 65535) {
    throw new Error("unexpected sandbox endpoint form (expected host:port)");
  }
  const host = value.slice(0, i);
  return { host: host.startsWith("[") && host.endsWith("]") ? host.slice(1, -1) : host, port };
}

const sleep = (ms: number) => new Promise<void>((resolve) => setTimeout(resolve, ms));

function tlsOnce(host: string, port: number, ca: string, servername: string): Promise<void> {
  return new Promise((resolve, reject) => {
    // Node warns on an IP servername; the IP SAN is still checked against host.
    const sock = tls.connect({ host, port, ca, servername: isIP(servername) ? undefined : servername, timeout: 3000 });
    sock.once("secureConnect", () => {
      sock.destroy();
      resolve();
    });
    sock.once("timeout", () => {
      sock.destroy();
      reject(new Error("TLS connect timed out"));
    });
    sock.once("error", reject);
  });
}

export async function waitForWss(host: string, port: number, ca: string, servername: string, signal: AbortSignal) {
  const deadline = Date.now() + 20_000;
  for (;;) {
    if (signal.aborted) throw new Error("provision aborted while waiting for wss-serve");
    try {
      await tlsOnce(host, port, ca, servername);
      return;
    } catch (e) {
      if (Date.now() >= deadline) {
        throw new Error(`wss-serve did not accept TLS on ${host}:${port}: ${(e as Error).message}`);
      }
    }
    await sleep(500);
  }
}

// ---- Client ----

const TTL_SECONDS = 1200;
const READY_TIMEOUT_SECONDS = 60;
const IDLE_ENTRYPOINT = ["sleep", "infinity"]; // image ENTRYPOINT is tini; wss-serve is started via exec, not CMD
// OpenSandbox Docker bridge maps only container port 8080 (and execd 44772) as raw host ports; other ports come back as an HTTP /proxy/ path.
const WSS_PORT = 8080;
const AGENT_USER = "agent";
const AGENT_UID = 1000;
const TLS_DIR = "/home/agent/.agent-sample";
const WORKSPACE = "/workspace";
const ACHL_DIR = "/achl";
const ACHL_BRIDGE = "/opt/achl/achl-bridge.py";
const ACHL_SECRET_DIR = "/home/agent/.achl-secret"; // agent-only; the grant lives here, outside /achl (agent-owned, created at image build time)
const ACHL_PREFIXES = [ACHL_DIR, ACHL_SECRET_DIR, WORKSPACE];
// The SDK/server read mode as the decimal digits of an octal mode (default 755), not a numeric 0o value.

export interface SandboxClientConfig {
  domain: string;
  apiKey?: string;
  protocol: "http" | "https";
  image: string;
  managementHostPort: string; // host:port that the sandbox must NOT reach
  proxyProbeHostPort: string; // host:port of the bridge proxy the sandbox must reach
  managementProbeExtra?: string[]; // more host:port the sandbox must NOT reach (gateway paths)
  sdk?: SdkFacade;
  openssl?: OpensslFn;
  waitForTls?: (host: string, port: number, ca: string, servername: string, signal: AbortSignal) => Promise<void>;
  destroyTimeoutMs?: number;
  destroyPollMs?: number;
}

export function createSandboxClient(cfg: SandboxClientConfig): SandboxClient {
  const sdk = cfg.sdk ?? createRealSdk({ domain: cfg.domain, apiKey: cfg.apiKey, protocol: cfg.protocol });
  const openssl = cfg.openssl ?? generateRunTls;
  const waitForTls = cfg.waitForTls ?? waitForWss;
  const destroyTimeoutMs = cfg.destroyTimeoutMs ?? 30_000;
  const destroyPollMs = cfg.destroyPollMs ?? 1_000;
  const owner = { owner: AGENT_USER, group: AGENT_USER };

  return {
    async create(runId, signal) {
      if (signal.aborted) throw new Error("sandbox create aborted before request");
      let handle: SdkHandle;
      try {
        handle = await sdk.create({
          image: cfg.image,
          entrypoint: IDLE_ENTRYPOINT,
          metadata: { agentSampleRun: runId },
          timeoutSeconds: TTL_SECONDS,
          signal,
          skipHealthCheck: true,
        });
      } catch (e) {
        if (isClientRejection(e)) throw new Error(`sandbox create rejected: ${(e as Error).message}`);
        throw new AmbiguousCreateError(`sandbox create outcome unknown for run ${runId}`);
      }
      try {
        return { id: handle.id };
      } finally {
        await handle.close().catch(() => {});
      }
    },

    async provision(id, opts) {
      const handle = await sdk.connect(id, { readyTimeoutSeconds: READY_TIMEOUT_SECONDS, signal: opts.signal });
      try {
        const endpoint = await handle.getEndpoint(WSS_PORT);
        const { host, port } = splitHostPort(endpoint.endpoint);
        const tlsMaterial = await openssl(host);
        const agentToken = randomBytes(32).toString("hex");
        const paths = { cert: `${TLS_DIR}/cert.pem`, key: `${TLS_DIR}/key.pem`, token: `${TLS_DIR}/token` };
        const proxy = splitHostPort(cfg.proxyProbeHostPort);
        const mgmt = splitHostPort(cfg.managementHostPort);
        try {
          await handle.createDirectories([{ path: TLS_DIR, mode: 700, ...owner }]);
          await handle.writeFiles([
            { path: paths.cert, data: tlsMaterial.cert, mode: 600, ...owner },
            { path: paths.key, data: tlsMaterial.key, mode: 600, ...owner },
            { path: paths.token, data: agentToken, mode: 600, ...owner },
          ]);
          await handle.run(
            [
              "rust-lightweight-agent", "wss-serve",
              "--listen", `0.0.0.0:${WSS_PORT}`,
              "--tls-cert", paths.cert,
              "--tls-key", paths.key,
              "--token-file", paths.token,
              "--cwd", WORKSPACE,
              "--adaptive", "auto",
              "--tools", [
                "read", "write", "edit", "grep", "find", "ls", "bash", "shell_output", "shell_kill",
                "ask_user", "update_plan", "web_fetch", "tool_search", "calculator", "csv_aggregate",
                "json_schema", "citation_check", "html_extract", "xlsx_read", "xlsx_write", "docx_write", "pdf_extract",
              ].join(","),
              "--permission-mode", "ask",
              "--lock-permissions",
              "--project-trust", "always",
            ],
            {
              background: true,
              uid: AGENT_UID,
              gid: AGENT_UID,
              workingDirectory: WORKSPACE,
              envs: { OPENAI_BASE_URL: opts.proxyBaseUrl, OPENAI_API_KEY: opts.bearer, AGENT_MODEL: opts.model },
            },
            opts.signal,
          );
          await waitForTls(host, port, tlsMaterial.ca, host, opts.signal);
          const probe = await handle.run(
            ["bash", "-c", PROBE_SCRIPT, "probe", proxy.host, String(proxy.port), mgmt.host, String(mgmt.port), paths.token, ...(cfg.managementProbeExtra ?? [])],
            { uid: AGENT_UID, gid: AGENT_UID },
            opts.signal,
          );
          if (probe.exitCode !== 0) throw new Error(`sandbox probe failed: ${probe.stdout.trim()}`);
        } catch (err) {
          await handle.run(["rm", "-rf", TLS_DIR], {}).catch(() => {});
          throw err;
        }
        return {
          id,
          wssUrl: `wss://${host}:${port}/stream`,
          ca: tlsMaterial.ca,
          servername: host,
          agentToken,
        };
      } finally {
        await handle.close().catch(() => {});
      }
    },

    async provisionAchl(id, opts) {
      const handle = await sdk.connect(id, { readyTimeoutSeconds: READY_TIMEOUT_SECONDS, signal: opts.signal });
      try {
        const endpoint = await handle.getEndpoint(WSS_PORT);
        const { host, port } = splitHostPort(endpoint.endpoint);
        const tlsMaterial = await openssl(host);
        const agentToken = randomBytes(32).toString("hex");
        const paths = { cert: `${TLS_DIR}/cert.pem`, key: `${TLS_DIR}/key.pem`, token: `${TLS_DIR}/token` };
        const proxy = splitHostPort(cfg.proxyProbeHostPort);
        const mgmt = splitHostPort(cfg.managementHostPort);
        const under = (p: string, d: string) => p === d || p.startsWith(`${d}/`);
        const inAchl = (p: string) => under(p, ACHL_DIR); // execd runs as the image user (agent), so these cannot be root-owned; /achl itself is created at image build time
        const skip = new Set(["/", "/home", "/home/agent", WORKSPACE]);
        const dirs = new Map<string, { path: string; mode: number; owner: string; group: string }>();
        dirs.set(TLS_DIR, { path: TLS_DIR, mode: 700, ...owner });
        dirs.set(ACHL_DIR, { path: ACHL_DIR, mode: 755, ...owner });
        dirs.set(ACHL_SECRET_DIR, { path: ACHL_SECRET_DIR, mode: 700, ...owner });
        for (const f of opts.files) {
          if (!f.path.startsWith("/") || f.path.split("/").includes("..")) throw new Error("achl file path must be absolute and normalized");
          if (!ACHL_PREFIXES.some((d) => f.path.startsWith(`${d}/`))) throw new Error("achl file path not allowed");
          for (let d = f.path.slice(0, f.path.lastIndexOf("/")); d && !skip.has(d); d = d.slice(0, d.lastIndexOf("/"))) {
            if (!dirs.has(d)) dirs.set(d, inAchl(d) ? { path: d, mode: 755, ...owner } : { path: d, mode: 700, ...owner });
          }
        }
        try {
          await handle.createDirectories([...dirs.values()].sort((a, b) => a.path.length - b.path.length));
          await handle.writeFiles([
            { path: paths.cert, data: tlsMaterial.cert, mode: 600, ...owner },
            { path: paths.key, data: tlsMaterial.key, mode: 600, ...owner },
            { path: paths.token, data: agentToken, mode: 600, ...owner },
            ...opts.files.map((f) =>
              inAchl(f.path) ? { path: f.path, data: f.data, mode: 444, ...owner } : { path: f.path, data: f.data, mode: f.mode, ...owner },
            ),
          ]);
          await handle.run(
            [
              "python3", ACHL_BRIDGE,
              "--listen", `0.0.0.0:${WSS_PORT}`,
              "--tls-cert", paths.cert,
              "--tls-key", paths.key,
              "--token-file", paths.token,
            ],
            { background: true, uid: AGENT_UID, gid: AGENT_UID, workingDirectory: WORKSPACE },
            opts.signal,
          );
          await waitForTls(host, port, tlsMaterial.ca, host, opts.signal);
          const probe = await handle.run(
            ["bash", "-c", PROBE_SCRIPT, "probe", proxy.host, String(proxy.port), mgmt.host, String(mgmt.port), paths.token, ...(cfg.managementProbeExtra ?? [])],
            { uid: AGENT_UID, gid: AGENT_UID },
            opts.signal,
          );
          if (probe.exitCode !== 0) throw new Error(`sandbox probe failed: ${probe.stdout.trim()}`);
        } catch (err) {
          await handle.run(["rm", "-rf", TLS_DIR, ACHL_DIR, ACHL_SECRET_DIR], {}).catch(() => {});
          throw err;
        }
        return { id, wssUrl: `wss://${host}:${port}/stream`, ca: tlsMaterial.ca, servername: host, agentToken };
      } finally {
        await handle.close().catch(() => {});
      }
    },

    async findByRun(runId) {
      const items = await sdk.list({ agentSampleRun: runId });
      return items.filter((i) => i.state !== "Deleted").map((i) => i.id);
    },

    async destroy(id) {
      try {
        await sdk.kill(id);
      } catch (e) {
        if (!isNotFound(e)) throw e;
      }
      const deadline = Date.now() + destroyTimeoutMs;
      let last = "unknown";
      for (;;) {
        try {
          const state = await sdk.getState(id);
          if (state === null || state === "Deleted") return;
          last = `state ${state}`;
        } catch (e) {
          last = `lookup error: ${(e as Error).message}`;
        }
        if (Date.now() >= deadline) throw new Error(`sandbox ${id} absence not confirmed (last: ${last})`);
        await sleep(destroyPollMs);
      }
    },
  };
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
//   create 15 + ready 20 + probe 5 + io (mkdir, writes, decode) 15 + scan 15 + run 30 = 100 s; 20 s margin.
export const CHECKER_BUDGET = { total: 120_000, create: 15_000, ready: 20_000, probe: 5_000, io: 15_000, scan: 15_000, run: 30_000 } as const;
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
