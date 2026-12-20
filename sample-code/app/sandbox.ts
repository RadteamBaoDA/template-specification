import { execFile } from "node:child_process";
import { randomBytes } from "node:crypto";
import { mkdtemp, readFile, rm, writeFile } from "node:fs/promises";
import { isIP } from "node:net";
import { tmpdir } from "node:os";
import { join } from "node:path";
import tls from "node:tls";
import { promisify } from "node:util";
import { Sandbox, SandboxApiException, SandboxManager } from "@alibaba-group/opensandbox";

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
  /** toolNetns: the sandbox will run wss-serve with the tool-command network wrapper (needs bootstrap.execd.isolation). ACHL solver sandboxes leave it off and keep the default confinement. */
  create(runId: string, signal: AbortSignal, opts?: { toolNetns?: boolean }): Promise<{ id: string }>;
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
// Agent tool subprocesses (bash, hooks, stdio MCP) run as `<wrapper> <program> <args>`: tool-exec.sh puts them all into ONE long-lived user + network +
// PID + mount namespace per sandbox (a holder process, PID 1 there, reaps orphans; only a fresh loopback, so execd on 127.0.0.1:44772,
// unauthenticated and same uid, is unreachable). Servers and background jobs of one call are reachable/visible from the next; wss-serve and
// execd are invisible and unsignalable. Each call then runs through netns-exec.sh (--keep-cwd --allow-ptrace --supervise): seccomp filter,
// dropped capabilities, its own process group killed when the wrapper dies. Both fail closed: if the namespace, the holder check or the
// filter cannot be set up the command never runs. Split on whitespace by wss-serve, so no argument may contain a space.
const TOOL_NETNS_WRAPPER = "/bin/sh /opt/sandbox/tool-exec.sh";
// Run once as uid 1000 from /workspace BEFORE wss-serve starts ($@ = the wrapper argv): the wrapper must start and keep the cwd, execd
// (127.0.0.1:44772) must be reachable unwrapped (positive control) and refused through the wrapper, nested unshare must fail, the
// provisioning shell must be invisible and unsignalable from a call, a listener started by one call must be reachable from the next, a
// pidfile pointed at the provisioning shell must be refused (the command still runs only in the tool namespace), ptrace of an own child
// must work and pidfd_getfd must be denied.
export const WRAPPER_PROBE_SCRIPT = String.raw`
set -u
wrapper="$*" # no argument contains a space
w() { $wrapper "$@"; }
[ "$(w pwd 2>&1)" = /workspace ] || { echo "wrapper=does_not_start_or_lost_cwd"; exit 6; }
dial() { timeout 5 bash -c 'exec 3<>/dev/tcp/127.0.0.1/44772' 2>/dev/null; }
dial || { echo "execd_positive_control=unreachable"; exit 6; }
if w timeout 5 bash -c 'exec 3<>/dev/tcp/127.0.0.1/44772' 2>/dev/null; then echo "execd_through_wrapper=reachable"; exit 6; fi
if w unshare -U true 2>/dev/null; then echo "nested_userns=allowed"; exit 6; fi
bash -c 'exec -a toolns-probe-marker sleep 60' & # an outer process of the same uid: must stay invisible (so also unsignalable) from a call
trap 'kill $! 2>/dev/null' EXIT
seen() { w sh -c 'cat /proc/[0-9]*/cmdline 2>/dev/null | tr "\0" " " | grep -c "[t]oolns-probe-marker"'; }
[ "$(seen)" = 0 ] || { echo "pidns=outer_process_visible"; exit 6; }
w python3 -c 'import socket; s = socket.socket(); s.bind(("127.0.0.1", 18099)); s.listen(); s.settimeout(30); s.accept()' >/dev/null 2>&1 &
w python3 -c 'import socket, time
for _ in range(100):
    try: socket.create_connection(("127.0.0.1", 18099), 1).close(); raise SystemExit(0)
    except OSError: time.sleep(0.1)
raise SystemExit(1)' || { echo "tool_namespace=not_shared_between_calls"; exit 6; }
pf=/tmp/.toolns-$(id -u)/holder.pid
good=$(cat "$pf" 2>/dev/null) || { echo "holder=no_pidfile"; exit 6; }
echo $$ > "$pf"
out=$(w sh -c 'echo ran' 2>/dev/null; seen)
[ "$out" = "ran
0" ] || { echo "pidfile=forged_pid_not_refused"; exit 6; }
bad=$(cat "$pf"); [ "$bad" != "$$" ] && [ "$bad" != "$good" ] && kill -9 "$bad" 2>/dev/null
echo "$good" > "$pf"
w python3 -c 'import ctypes as c, os, signal
l = c.CDLL(None, use_errno=True)
pid = os.fork()
if pid == 0:
    if l.ptrace(0, 0, 0, 0) != 0: os._exit(3)
    os.kill(os.getpid(), signal.SIGSTOP); os._exit(0)
st = os.waitpid(pid, 0)[1]
if not os.WIFSTOPPED(st): raise SystemExit(4)
l.ptrace(7, pid, 0, 0)
st = os.waitpid(pid, 0)[1]
raise SystemExit(0 if os.WIFEXITED(st) and os.WEXITSTATUS(st) == 0 else 5)' 2>/dev/null || { echo "ptrace=blocked"; exit 6; }
w python3 -c 'import ctypes as c; l = c.CDLL(None, use_errno=True); raise SystemExit(0 if l.syscall(438, 0, 0, 0) == -1 and c.get_errno() == 1 else 1)' 2>/dev/null || { echo "pidfd_getfd=allowed"; exit 6; }
echo "wrapper_probe=ok"
`;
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
    async create(runId, signal, createOpts) {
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
          // lets uid 1000 create the tool netns (see TOOL_NETNS_WRAPPER); only the wss-serve agent path asks for it
          ...(createOpts?.toolNetns ? { extensions: { "bootstrap.execd.isolation": "enable" } } : {}),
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
          // Fail closed: a missing or broken wrapper fails provisioning here, never every tool call later and never unwrapped.
          const wrapperCheck = await handle.run(
            ["bash", "-c", WRAPPER_PROBE_SCRIPT, "wprobe", ...TOOL_NETNS_WRAPPER.split(" ")],
            { uid: AGENT_UID, gid: AGENT_UID, workingDirectory: WORKSPACE },
            opts.signal,
          );
          if (wrapperCheck.exitCode !== 0) throw new Error(`tool wrapper self-check failed: ${wrapperCheck.stdout.trim()}`);
          await handle.run(
            [
              "rust-lightweight-agent", "wss-serve",
              "--listen", `0.0.0.0:${WSS_PORT}`,
              "--tls-cert", paths.cert,
              "--tls-key", paths.key,
              "--token-file", paths.token,
              "--cwd", WORKSPACE,
              "--client-wrapper", TOOL_NETNS_WRAPPER,
              "--no-mcp", // the sample uses no MCP; an MCP server's env would reach the wrapper program itself (LD_PRELOAD before the namespace)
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
