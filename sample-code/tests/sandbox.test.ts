import { execFileSync } from "node:child_process";
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import tls from "node:tls";
import type { AddressInfo } from "node:net";
import { SandboxApiException } from "@alibaba-group/opensandbox";
import { afterEach, describe, expect, it } from "vitest";
import {
  AmbiguousCreateError,
  createSandboxClient,
  generateRunTls,
  splitHostPort,
  type SdkFacade,
  type SdkHandle,
  type SdkRunOpts,
  type SdkWriteEntry,
} from "../app/sandbox.js";
import { runPreflight, type PreflightDeps } from "../scripts/preflight.js";

const BEARER = "bearer-secret-do-not-leak";
const MODEL = "model-a";
const PROXY_BASE = "http://192.168.1.10:8788/v1";
const ENDPOINT = "203.0.113.7:31234";

interface FakeOpts {
  createError?: unknown;
  endpoint?: string;
  probe?: { exitCode: number | null; stdout: string };
  wrapperProbe?: { exitCode: number | null; stdout: string };
  states?: Record<string, string>;
  killError?: unknown;
  list?: { id: string; state: string }[];
}

function fakeSdk(o: FakeOpts = {}) {
  const log = {
    created: [] as Parameters<SdkFacade["create"]>[0][],
    files: [] as SdkWriteEntry[],
    dirs: [] as { path: string; mode: number; owner: string; group: string }[],
    runs: [] as { cmd: string[]; opts: SdkRunOpts; signal?: AbortSignal }[],
    connects: [] as { id: string; opts: Parameters<SdkFacade["connect"]>[1] }[],
    killed: [] as string[],
    listCalls: [] as Record<string, string>[],
    closedHandles: 0,
  };
  const states = new Map(Object.entries(o.states ?? {}));
  const handle = (id: string): SdkHandle => ({
    id,
    getEndpoint: async () => ({ endpoint: o.endpoint ?? ENDPOINT }),
    createDirectories: async (e) => {
      log.dirs.push(...e);
    },
    writeFiles: async (e) => {
      log.files.push(...e);
    },
    run: async (cmd, opts, signal) => {
      log.runs.push({ cmd, opts, signal });
      if (cmd[0] === "bash" && cmd[3] === "wprobe") return o.wrapperProbe ?? { exitCode: 0, stdout: "wrapper_probe=ok\n" };
      if (cmd[0] === "bash") {
        return o.probe ?? { exitCode: 0, stdout: "proxy_probe=ok\nmanagement_probe=blocked\ntoken_mode=ok\n" };
      }
      return { exitCode: 0, stdout: "" };
    },
    close: async () => {
      log.closedHandles++;
    },
  });
  const sdk: SdkFacade = {
    create: async (opts) => {
      log.created.push(opts);
      if (o.createError) throw o.createError;
      return handle("sbx-1");
    },
    connect: async (id, opts) => {
      log.connects.push({ id, opts });
      return handle(id);
    },
    getState: async (id) => (states.has(id) ? (states.get(id) as string) : null),
    list: async (md) => {
      log.listCalls.push(md);
      return o.list ?? [];
    },
    kill: async (id) => {
      log.killed.push(id);
      if (o.killError) throw o.killError;
    },
    ping: async () => {},
  };
  return { sdk, log };
}

const notFound = () => new SandboxApiException({ message: "not found", statusCode: 404 });

function makeClient(sdk: SdkFacade, extra: Partial<Parameters<typeof createSandboxClient>[0]> = {}) {
  return createSandboxClient({
    domain: "unused:8080",
    protocol: "http",
    image: "img:test",
    sdk,
    openssl: async () => ({ ca: "CA-PEM", cert: "CERT-PEM", key: "KEY-PEM" }),
    waitForTls: async () => {},
    managementHostPort: "10.0.0.5:8080",
    proxyProbeHostPort: "192.168.1.10:8788",
    destroyTimeoutMs: 50,
    destroyPollMs: 5,
    ...extra,
  });
}

const provisionOpts = (signal = new AbortController().signal) => ({
  proxyBaseUrl: PROXY_BASE,
  bearer: BEARER,
  model: MODEL,
  signal,
});

describe("SandboxClient.create", () => {
  it("creates a labelled TTL container with an idle entrypoint and passes the signal", async () => {
    const { sdk, log } = fakeSdk();
    const ac = new AbortController();
    const r = await makeClient(sdk).create("run-1", ac.signal);
    expect(r).toEqual({ id: "sbx-1" });
    expect(log.created).toHaveLength(1);
    expect(log.created[0]).toMatchObject({
      image: "img:test",
      entrypoint: ["sleep", "infinity"],
      metadata: { agentSampleRun: "run-1" },
      timeoutSeconds: 1200,
    });
    // I1: only the POST window is abortable; readiness is waited for in provision.
    expect(log.created[0].skipHealthCheck).toBe(true);
    expect(log.created[0].signal).toBe(ac.signal);
    expect(log.closedHandles).toBe(1);
  });

  it("requests bootstrap.execd.isolation only when the sandbox runs the tool network wrapper (toolNetns)", async () => {
    const { sdk, log } = fakeSdk();
    await makeClient(sdk).create("run-1", new AbortController().signal, { toolNetns: true });
    expect(log.created[0].extensions).toEqual({ "bootstrap.execd.isolation": "enable" });
  });

  it("I1: a create without toolNetns (ACHL solver sandboxes) carries no extensions: default seccomp/apparmor stay", async () => {
    const { sdk, log } = fakeSdk();
    await makeClient(sdk).create("run-1", new AbortController().signal);
    expect(log.created[0]).not.toHaveProperty("extensions");
  });

  it("maps a timeout after the request was sent to AmbiguousCreateError", async () => {
    const { sdk } = fakeSdk({ createError: new Error("socket timeout") });
    await expect(makeClient(sdk).create("run-1", new AbortController().signal)).rejects.toBeInstanceOf(
      AmbiguousCreateError,
    );
  });

  it("maps a 5xx server failure to AmbiguousCreateError", async () => {
    const { sdk } = fakeSdk({
      createError: new SandboxApiException({ message: "boom", statusCode: 503 }),
    });
    await expect(makeClient(sdk).create("run-1", new AbortController().signal)).rejects.toBeInstanceOf(
      AmbiguousCreateError,
    );
  });

  it.each([408, 404, 409, 429])("maps a %i response to AmbiguousCreateError (not a definite rejection)", async (statusCode) => {
    const { sdk } = fakeSdk({ createError: new SandboxApiException({ message: "odd", statusCode }) });
    await expect(makeClient(sdk).create("run-1", new AbortController().signal)).rejects.toBeInstanceOf(AmbiguousCreateError);
  });

  it.each([400, 401, 403, 422])("maps a %i response to a definite rejection", async (statusCode) => {
    const { sdk } = fakeSdk({ createError: new SandboxApiException({ message: "no", statusCode }) });
    const err = await makeClient(sdk).create("run-1", new AbortController().signal).catch((e: unknown) => e);
    expect(err).toBeInstanceOf(Error);
    expect(err).not.toBeInstanceOf(AmbiguousCreateError);
  });

  it("maps a 4xx validation rejection to a plain Error", async () => {
    const { sdk } = fakeSdk({
      createError: new SandboxApiException({ message: "bad image", statusCode: 400 }),
    });
    const err = await makeClient(sdk)
      .create("run-1", new AbortController().signal)
      .catch((e: unknown) => e);
    expect(err).toBeInstanceOf(Error);
    expect(err).not.toBeInstanceOf(AmbiguousCreateError);
  });

  it("does not send a create when the signal is already aborted", async () => {
    const { sdk, log } = fakeSdk();
    const ac = new AbortController();
    ac.abort();
    await expect(makeClient(sdk).create("run-1", ac.signal)).rejects.toThrow();
    expect(log.created).toHaveLength(0);
  });
});

describe("SandboxClient.provision", () => {
  it("writes TLS and token files as mode 0600 owned by agent and returns connection material", async () => {
    const { sdk, log } = fakeSdk();
    const ret = await makeClient(sdk).provision("sbx-1", provisionOpts());
    expect(log.files.map((f) => f.path)).toEqual(
      expect.arrayContaining([
        expect.stringMatching(/cert\.pem$/),
        expect.stringMatching(/key\.pem$/),
        expect.stringMatching(/token$/),
      ]),
    );
    // SDK mode is the decimal digits of an octal mode (default 755), so 600 / 700 rather than 0o600 / 0o700.
    expect(log.files.every((f) => f.mode === 600 && f.owner === "agent")).toBe(true);
    expect(log.dirs).toEqual([expect.objectContaining({ mode: 700, owner: "agent" })]);
    const tokenFile = log.files.find((f) => f.path.endsWith("/token"));
    expect(tokenFile?.data).toBe(ret.agentToken);
    expect(ret).toEqual({
      id: "sbx-1",
      wssUrl: `wss://${ENDPOINT}/stream`,
      ca: "CA-PEM",
      servername: "203.0.113.7",
      agentToken: expect.stringMatching(/^[0-9a-f]{64}$/),
    });
    expect(log.closedHandles).toBe(1);
  });

  it("I1: waits for readiness in provision via connect with a 60 s budget and the run signal", async () => {
    const { sdk, log } = fakeSdk();
    const ac = new AbortController();
    await makeClient(sdk).provision("sbx-1", provisionOpts(ac.signal));
    expect(log.connects).toHaveLength(1);
    expect(log.connects[0].id).toBe("sbx-1");
    expect(log.connects[0].opts).toEqual({ readyTimeoutSeconds: 60, signal: ac.signal });
  });

  it("I4: passes the run signal to sandbox commands", async () => {
    const { sdk, log } = fakeSdk();
    const ac = new AbortController();
    await makeClient(sdk).provision("sbx-1", provisionOpts(ac.signal));
    const serve = log.runs.find((r) => r.cmd[0] === "rust-lightweight-agent");
    expect(serve?.signal).toBe(ac.signal);
  });

  it("runs every agent tool command in its own empty network namespace (execd unreachable)", async () => {
    const { sdk, log } = fakeSdk();
    await makeClient(sdk).provision("sbx-1", provisionOpts());
    const serve = log.runs.find((r) => r.cmd[0] === "rust-lightweight-agent");
    const i = serve?.cmd.indexOf("--client-wrapper") ?? -1;
    expect(i).toBeGreaterThan(0);
    // C2: --keep-cwd, so commands run in /workspace (or the bash workdir) instead of /
    expect(serve?.cmd[i + 1]).toBe("/bin/sh /opt/sandbox/tool-exec.sh");
  });

  it("I3a: wss-serve is started with --no-mcp (no project MCP env can reach the wrapper program)", async () => {
    const { sdk, log } = fakeSdk();
    await makeClient(sdk).provision("sbx-1", provisionOpts());
    expect(log.runs.find((r) => r.cmd[0] === "rust-lightweight-agent")?.cmd).toContain("--no-mcp");
  });

  it("C1/I4: the wrapper is run once as uid 1000 from /workspace before wss-serve starts", async () => {
    const { sdk, log } = fakeSdk();
    await makeClient(sdk).provision("sbx-1", provisionOpts());
    const iProbe = log.runs.findIndex((r) => r.cmd[0] === "bash" && r.cmd[3] === "wprobe");
    const iServe = log.runs.findIndex((r) => r.cmd[0] === "rust-lightweight-agent");
    expect(iProbe).toBeGreaterThanOrEqual(0);
    expect(iProbe).toBeLessThan(iServe);
    const probe = log.runs[iProbe];
    expect(probe.cmd.slice(4)).toEqual(["/bin/sh", "/opt/sandbox/tool-exec.sh"]);
    expect(probe.opts).toMatchObject({ uid: 1000, gid: 1000, workingDirectory: "/workspace" });
    for (const needle of ["= /workspace", "44772", "unshare -U true", "pidns=outer_process_visible", "tool_namespace=not_shared_between_calls", "holder.pid", "pidfile=forged_pid_not_refused", "ptrace=blocked", "pidfd_getfd=allowed"]) expect(probe.cmd[2]).toContain(needle);
  });

  it("C1: a broken or missing wrapper fails provisioning (fail closed): wss-serve never starts, TLS material is removed", async () => {
    const { sdk, log } = fakeSdk({ wrapperProbe: { exitCode: 6, stdout: "wrapper=does_not_start_or_lost_cwd\n" } });
    await expect(makeClient(sdk).provision("sbx-1", provisionOpts())).rejects.toThrow(/tool wrapper self-check failed: wrapper=does_not_start/);
    expect(log.runs.some((r) => r.cmd[0] === "rust-lightweight-agent")).toBe(false);
    expect(log.runs.some((r) => r.cmd[0] === "rm")).toBe(true);
  });

  it("C2: netns-exec.sh restores the caller's cwd only with --keep-cwd, after python's work from / and just before the cap drop", () => {
    const sh = readFileSync(fileURLToPath(new URL("../deploy/checker/netns-exec.sh", import.meta.url)), "utf8");
    const code = sh.split("\n").filter((l) => !l.startsWith("#"));
    const at = (needle: string) => code.findIndex((l) => l.includes(needle));
    expect(at("--keep-cwd) KEEP=$(pwd -P)")).toBeGreaterThanOrEqual(0);
    expect(at("--keep-cwd) KEEP=$(pwd -P)")).toBeLessThan(at("cd / || exit 1")); // recorded before cd /
    expect(at("os.chdir(keep_cwd)")).toBeGreaterThan(at("libc.unshare(0x10000000) != -1")); // after the filter and its self-check
    expect(at("os.chdir(keep_cwd)")).toBeLessThan(at('os.execv("/usr/bin/setpriv"'));
    expect(at('os.environ.pop(k, "") for k in ("NETNS_KEEP_CWD"')).toBeGreaterThanOrEqual(0); // never leaks into the command
    expect(sh).toContain('exec /usr/bin/python3 -I -S -c "$PY" "$@"'); // python still starts from / with -I -S
  });

  it("PID namespace: the wrapper has its own PID namespace + fresh /proc, and the filter denies the cross-process syscalls", () => {
    const sh = readFileSync(fileURLToPath(new URL("../deploy/checker/netns-exec.sh", import.meta.url)), "utf8");
    // GENERIC carries pidfd_getfd (438); EXTRA carries ptrace, process_vm_readv/writev, kcmp for x86_64 then aarch64
    expect(sh).toMatch(/GENERIC = \([^)]*\b438\)/);
    expect(sh).toContain("101, 310, 311, 312)");
    expect(sh).toContain("117, 270, 271, 272)");
  });

  it("the cross-process denies stay in the default filter; only --allow-ptrace removes ptrace/process_vm/kcmp, never pidfd_getfd", () => {
    const sh = readFileSync(fileURLToPath(new URL("../deploy/checker/netns-exec.sh", import.meta.url)), "utf8");
    expect(sh).toContain("([] if ptrace else list(XPROC[arch]))"); // checker passes no flag: filter unchanged
    expect(sh).toMatch(/EXTRA = \{0xC000003E: \(248, 249, 250, 298, 321, 323\)/);
    expect(sh).toMatch(/GENERIC = \([^)]*\b438\)/); // pidfd_getfd denied either way
    for (const f of ["--keep-cwd", "--allow-ptrace", "--supervise", "--holder"]) expect(sh).toContain(f + ")");
  });

  it("the call supervisor arms PR_SET_PDEATHSIG, closes the getppid race and kills the process group", () => {
    const sh = readFileSync(fileURLToPath(new URL("../deploy/checker/netns-exec.sh", import.meta.url)), "utf8");
    expect(sh).toContain("libc.prctl(1, signal.SIGTERM, 0, 0, 0) != 0 or os.getppid() != parent");
    expect(sh).toContain("os.killpg(child, signal.SIGKILL)");
    expect(sh).toContain("os.setpgid(0, 0)");
  });

  it("tool-exec.sh treats the pidfile as untrusted: all four namespaces must differ from ours, entered by verified fds, never un-isolated", () => {
    const sh = readFileSync(fileURLToPath(new URL("../deploy/checker/tool-exec.sh", import.meta.url)), "utf8");
    expect(sh).toContain('NS = ("user", "net", "pid", "mnt")');
    expect(sh).toContain("if (st.st_dev, st.st_ino) == own[n]:");
    expect(sh).toContain('os.stat("/proc/%d" % pid).st_uid != uid');
    expect(sh).toContain('"--%s=/proc/self/fd/%d"'); // nsenter enters the exact files that were checked
    expect(sh).toContain('"--keep-cwd", "--allow-ptrace", "--supervise"');
    expect(sh).toContain('exec /usr/bin/python3 -I -S -c "$PY" "$@"');
    expect(sh.match(/os\.execv\(/g)).toHaveLength(1); // the command is only ever exec'd through nsenter: no fallback exec of the program itself
  });

  it("C1: the default sandbox image installs the wrapper script from the shared source file", () => {
    const df = readFileSync(fileURLToPath(new URL("../../rust-lightweight-agent/Dockerfile.sandbox", import.meta.url)), "utf8");
    expect(df).toMatch(/COPY --from=netns [^\n]*netns-exec\.sh \/opt\/sandbox\/netns-exec\.sh/);
    expect(df).toMatch(/COPY --from=netns [^\n]*tool-exec\.sh \/opt\/sandbox\/tool-exec\.sh/);
    expect(df).toContain("/usr/bin/nsenter --version");
    expect(df).toContain("/usr/bin/setpriv --version");
    expect(df).toContain("/usr/bin/unshare --version");
    expect(df).toContain("-perm /6000");
  });

  it("starts wss-serve as uid 1000 with the bearer only in envs, never in the command", async () => {
    const { sdk, log } = fakeSdk();
    const ret = await makeClient(sdk).provision("sbx-1", provisionOpts());
    const serve = log.runs.find((r) => r.cmd[0] === "rust-lightweight-agent");
    expect(serve).toBeDefined();
    expect(serve?.cmd[1]).toBe("wss-serve");
    expect(serve?.opts).toMatchObject({
      background: true,
      uid: 1000,
      envs: { OPENAI_BASE_URL: PROXY_BASE, OPENAI_API_KEY: BEARER, AGENT_MODEL: MODEL },
    });
    expect(serve?.cmd).toEqual(
      expect.arrayContaining([
        "--listen",
        "0.0.0.0:8080",
        "--lock-permissions",
        "--permission-mode",
        "ask",
        "--project-trust",
        "always",
        "--cwd",
        "/workspace",
      ]),
    );
    for (const run of log.runs) {
      const line = run.cmd.join(" ");
      expect(line).not.toContain(BEARER);
      expect(line).not.toContain(ret.agentToken);
    }
  });

  it("runs the sandbox probes after wss-serve is listening and does not clean up on success", async () => {
    const { sdk, log } = fakeSdk();
    await makeClient(sdk).provision("sbx-1", provisionOpts());
    const probe = log.runs.find((r) => r.cmd[0] === "bash" && r.cmd[3] === "probe");
    expect(probe?.cmd).toEqual(["bash", "-c", expect.any(String), "probe", "192.168.1.10", "8788", "10.0.0.5", "8080", "/home/agent/.agent-sample/token"]);
    expect(log.runs.some((r) => r.cmd[0] === "rm")).toBe(false);
  });

  it("passes extra management probe targets as trailing positional args", async () => {
    const { sdk, log } = fakeSdk();
    await makeClient(sdk, { managementProbeExtra: ["h.docker.internal:8790", "172.28.250.10:8787"] }).provision("sbx-1", provisionOpts());
    const probe = log.runs.find((r) => r.cmd[0] === "bash" && r.cmd[3] === "probe");
    expect(probe?.cmd.slice(-3)).toEqual(["/home/agent/.agent-sample/token", "h.docker.internal:8790", "172.28.250.10:8787"]);
  });

  it("throws and cleans up when a probe reports management reachable", async () => {
    const { sdk, log } = fakeSdk({ probe: { exitCode: 4, stdout: "management_probe=reachable\n" } });
    await expect(makeClient(sdk).provision("sbx-1", provisionOpts())).rejects.toThrow(/probe/);
    expect(log.runs.some((r) => r.cmd[0] === "rm")).toBe(true);
    expect(log.closedHandles).toBe(1);
  });

  it("throws and cleans up when the sandbox cannot reach the proxy", async () => {
    const { sdk, log } = fakeSdk({ probe: { exitCode: 3, stdout: "proxy_probe=fail\n" } });
    await expect(makeClient(sdk).provision("sbx-1", provisionOpts())).rejects.toThrow(/probe/);
    expect(log.runs.some((r) => r.cmd[0] === "rm")).toBe(true);
  });

  it("throws and cleans up when wss-serve never accepts TLS", async () => {
    const { sdk, log } = fakeSdk();
    const client = makeClient(sdk, {
      waitForTls: async () => {
        throw new Error("ECONNREFUSED");
      },
    });
    await expect(client.provision("sbx-1", provisionOpts())).rejects.toThrow(/ECONNREFUSED/);
    expect(log.runs.some((r) => r.cmd[0] === "rm")).toBe(true);
  });
});

describe("SandboxClient.findByRun", () => {
  it("filters by the run label and drops Deleted sandboxes", async () => {
    const { sdk, log } = fakeSdk({
      list: [
        { id: "a", state: "Running" },
        { id: "b", state: "Deleted" },
        { id: "c", state: "Error" },
      ],
    });
    expect(await makeClient(sdk).findByRun("run-1")).toEqual(["a", "c"]);
    expect(log.listCalls).toEqual([{ agentSampleRun: "run-1" }]);
  });
});

describe("SandboxClient.destroy", () => {
  it("is idempotent when kill reports 404 and absence is confirmed", async () => {
    const { sdk, log } = fakeSdk({ killError: notFound() });
    await expect(makeClient(sdk).destroy("sbx-1")).resolves.toBeUndefined();
    expect(log.killed).toEqual(["sbx-1"]);
  });

  it("resolves when the sandbox reports Deleted", async () => {
    const { sdk } = fakeSdk({ states: { "sbx-1": "Deleted" } });
    await expect(makeClient(sdk).destroy("sbx-1")).resolves.toBeUndefined();
  });

  it("throws when absence is not confirmed before the deadline", async () => {
    const { sdk } = fakeSdk({ states: { "sbx-1": "Running" } });
    await expect(makeClient(sdk).destroy("sbx-1")).rejects.toThrow(/not confirmed/);
  });

  it("rethrows a non-404 kill failure", async () => {
    const { sdk } = fakeSdk({ killError: new SandboxApiException({ message: "down", statusCode: 500 }) });
    await expect(makeClient(sdk).destroy("sbx-1")).rejects.toThrow(/down/);
  });
});

describe("splitHostPort", () => {
  it("parses host:port and rejects route-style endpoints", () => {
    expect(splitHostPort("203.0.113.7:31234")).toEqual({ host: "203.0.113.7", port: 31234 });
    expect(() => splitHostPort("domain/route/8443")).toThrow();
  });
});

describe("preflight", () => {
  const okDeps: PreflightDeps = {
    listSandboxes: async () => {},
    dockerInfo: async () => {},
    imageInspect: async () => {},
    opensslVersion: async () => {},
  };
  const goodEnv = {
    OPEN_SANDBOX_DOMAIN: "localhost:8080",
    AGENT_OPERATOR_TOKEN: "x".repeat(32),
    AGENT_MASTER_KEY_B64: Buffer.alloc(32, 1).toString("base64"),
    AGENT_PROVIDER_ALLOWLIST: "https://provider.example/v1",
    AGENT_PROXY_PUBLIC_URL: "http://192.168.1.10:8788/v1",
  };

  it("passes when every check succeeds", async () => {
    const r = await runPreflight(goodEnv, okDeps);
    expect(r.exitCode).toBe(0);
  });

  it("fails with a preflight message when OpenSandbox is missing", async () => {
    const r = await runPreflight(goodEnv, {
      ...okDeps,
      listSandboxes: async () => {
        throw new Error("ECONNREFUSED 127.0.0.1:8080");
      },
    });
    expect(r.exitCode).toBe(1);
    expect(r.lines.some((l) => l.includes("preflight failed") && l.includes("opensandbox"))).toBe(true);
  });

  it("fails when a required env value is missing, naming only the variable", async () => {
    const r = await runPreflight({ ...goodEnv, AGENT_MASTER_KEY_B64: "" }, okDeps);
    expect(r.exitCode).toBe(1);
    const failLine = r.lines.find((l) => l.includes("preflight failed")) ?? "";
    expect(failLine).toContain("AGENT_MASTER_KEY_B64");
  });
});

const hasOpenssl = (() => {
  try {
    execFileSync("openssl", ["version"], { stdio: "ignore" });
    return true;
  } catch {
    return false;
  }
})();

describe.skipIf(!hasOpenssl)("generateRunTls (real openssl)", () => {
  let server: tls.Server | undefined;
  afterEach(() => {
    server?.close();
    server = undefined;
  });

  async function serve(cert: string, key: string): Promise<number> {
    server = tls.createServer({ cert, key }, (sock) => sock.end());
    await new Promise<void>((resolve) => server?.listen(0, "127.0.0.1", () => resolve()));
    return (server?.address() as AddressInfo).port;
  }

  function connect(port: number, opts: { host: string; ca: string; servername: string }): Promise<void> {
    return new Promise((resolve, reject) => {
      const s = tls.connect({ port, ...opts });
      s.once("secureConnect", () => {
        s.destroy();
        resolve();
      });
      s.once("error", reject);
    });
  }

  it("issues a server cert with an IP SAN that Node tls accepts against the per-run CA", async () => {
    const m = await generateRunTls("127.0.0.1");
    expect(m.key).toContain("BEGIN PRIVATE KEY");
    expect(m.key).not.toContain("RSA PRIVATE KEY");
    const port = await serve(m.cert, m.key);
    await expect(connect(port, { host: "127.0.0.1", ca: m.ca, servername: "127.0.0.1" })).resolves.toBeUndefined();
  });

  it("issues a DNS SAN that matches the servername passed to tls", async () => {
    const m = await generateRunTls("localhost");
    const port = await serve(m.cert, m.key);
    await expect(connect(port, { host: "127.0.0.1", ca: m.ca, servername: "localhost" })).resolves.toBeUndefined();
  });
});

describe("SandboxClient.provisionAchl", () => {
  const sig = () => new AbortController().signal;
  it("makes /achl read-only by mode (agent-owned: execd runs as the image user), keeps the grant in an agent-only dir, starts the bridge as uid 1000", async () => {
    const { sdk, log } = fakeSdk();
    const files = [
      { path: "/achl/assignment.json", data: "{}", mode: 600 },
      { path: "/achl/package/a/x.md", data: Buffer.from("x"), mode: 600 },
      { path: "/home/agent/.achl-secret/env.json", data: "{}", mode: 600 },
      { path: "/workspace/in/a.txt", data: "a", mode: 644 },
    ];
    const sb = await makeClient(sdk).provisionAchl("sbx-1", { files, signal: sig() });
    expect(sb.servername).toBe("203.0.113.7");
    expect(log.files.find((f) => f.path === "/achl/package/a/x.md")).toMatchObject({ mode: 444, owner: "agent" });
    expect(log.files.find((f) => f.path === "/achl/assignment.json")).toMatchObject({ mode: 444, owner: "agent" });
    expect(log.files.find((f) => f.path === "/home/agent/.achl-secret/env.json")).toMatchObject({ mode: 600, owner: "agent" });
    for (const d of ["/achl", "/achl/package", "/achl/package/a"]) expect(log.dirs.find((x) => x.path === d)).toMatchObject({ owner: "agent", mode: 755 });
    expect(log.dirs.find((x) => x.path === "/home/agent/.achl-secret")).toMatchObject({ owner: "agent", mode: 700 });
    const start = log.runs.find((r) => r.cmd[0] === "python3")!;
    expect(start.cmd[1]).toBe("/opt/achl/achl-bridge.py");
    expect(start.opts).toMatchObject({ background: true, uid: 1000 });
    expect(log.runs.some((r) => r.cmd[0] === "rust-lightweight-agent")).toBe(false);
  });

  it("rejects relative, traversing or out-of-prefix file paths", async () => {
    const { sdk } = fakeSdk();
    const run = (path: string) => makeClient(sdk).provisionAchl("sbx-1", { files: [{ path, data: "x", mode: 600 }], signal: sig() });
    await expect(run("/achl/../etc/x")).rejects.toThrow(/normalized/);
    for (const p of ["/etc/cron.d/x", "/opt/achl/achl-bridge.py", "/achlx/a", "/home/agent/.bashrc", "/tmp/x"]) await expect(run(p)).rejects.toThrow(/not allowed/);
  });
});
