import { spawn, spawnSync, type ChildProcess } from "node:child_process";
import { mkdirSync, readFileSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { BridgeClient, type BridgeEvent } from "../../app/achl/bridge-client.js";
import type { RunSandbox } from "../../app/sandbox.js";

import tls from "node:tls";
const root = resolve(dirname(fileURLToPath(import.meta.url)), "../..");
const certs = join(root, "tests/fixtures/certs");
const hasPy = spawnSync("py", ["-3.12", "--version"]).status === 0;
const havePython = hasPy || spawnSync("python3", ["--version"]).status === 0;
// Resolve the real interpreter so killing the process does not leave the py launcher's child running.
const pyExe = hasPy ? spawnSync("py", ["-3.12", "-c", "import sys;print(sys.executable)"], { encoding: "utf8" }).stdout.trim() : "python3";
const TOKEN = "tok-ts";

describe.skipIf(!havePython)("BridgeClient against a real bridge", () => {
  let dir: string;
  let proc: ChildProcess;
  let sb: RunSandbox;
  let client: BridgeClient;

  beforeEach(async () => {
    dir = mkdtempSync(join(tmpdir(), "achl-bc-"));
    const achl = join(dir, "achl");
    mkdirSync(achl);
    mkdirSync(join(dir, "workspace"));
    mkdirSync(join(dir, "secret"));
    writeFileSync(join(dir, "token"), TOKEN);
    writeFileSync(join(dir, "secret", "env.json"), JSON.stringify({ ACHL_GRANT: "g" }));
    const fake = join(root, "deploy/testdata/fake_agent.py");
    const args = [join(root, "deploy/achl-bridge.py"), "--listen", "127.0.0.1:0",
      "--tls-cert", join(certs, "server.pem"), "--tls-key", join(certs, "server.key"),
      "--token-file", join(dir, "token"), "--achl-dir", achl, "--workspace", join(dir, "workspace"), "--secret-dir", join(dir, "secret")];
    const fakeCmd = `"${pyExe}" "${fake}"`;
    proc = spawn(pyExe, args, { env: { ...process.env, ACHL_BRIDGE_TEST: "1", ACHL_BRIDGE_AGENT_CMD: fakeCmd }, stdio: ["ignore", "pipe", "ignore"] });
    const port = await new Promise<number>((res) => proc.stdout!.once("data", (d) => res(Number(String(d).split(" ")[1]))));
    sb = { id: "s", wssUrl: `wss://127.0.0.1:${port}/stream`, ca: readFileSync(join(certs, "ca1.pem"), "utf8"), servername: "localhost", agentToken: TOKEN };
    client = new BridgeClient();
    await client.connect(sb);
  });

  afterEach(async () => {
    client.kill();
    client.close();
    proc.kill();
    await new Promise((r) => setTimeout(r, 300));
    rmSync(dir, { recursive: true, force: true, maxRetries: 10, retryDelay: 100 });
  });

  async function collect(until: (e: BridgeEvent) => boolean): Promise<BridgeEvent[]> {
    const out: BridgeEvent[] = [];
    for await (const e of client.events()) {
      out.push(e);
      if (until(e)) break;
    }
    return out;
  }

  it("agent_end with promptId resolves the turn", async () => {
    await client.launch("achl", Date.now() / 1000 + 60);
    await client.prompt("p1", "hello");
    const evs = await collect((e) => e.kind === "agent_event" && e.event.type === "agent_end");
    const end = evs.at(-1) as Extract<BridgeEvent, { kind: "agent_event" }>;
    expect(end.promptId).toBe("p1");
    expect(evs[0]).toMatchObject({ kind: "agent_event", event: { type: "started" } });
  });

  it("turn_error before agent_end is reported", async () => {
    await client.launch("achl", Date.now() / 1000 + 60);
    await client.prompt("p2", "fail");
    const evs = await collect((e) => e.kind === "agent_event" && e.event.type === "agent_end");
    const types = evs.map((e) => (e.kind === "agent_event" ? e.event.type : "exit"));
    expect(types.indexOf("turn_error")).toBeGreaterThan(-1);
    expect(types.indexOf("turn_error")).toBeLessThan(types.indexOf("agent_end"));
  });

  it("duplicate seq after reconnect is ignored", async () => {
    await client.launch("achl", Date.now() / 1000 + 60);
    await client.prompt("p3", "hi");
    const first = await collect((e) => e.kind === "agent_event" && e.event.type === "agent_end");
    client.ackedSeq = 0; // force a full replay
    (client as unknown as { sock: { destroy(): void } }).sock.destroy();
    await new Promise((r) => setTimeout(r, 800));
    await client.prompt("p4", "again");
    const next = await collect((e) => e.kind === "agent_event" && e.event.type === "agent_end");
    expect(next.filter((e) => e.kind === "agent_event" && e.event.type === "started")).toHaveLength(0);
    expect(next.at(-1)).toMatchObject({ promptId: "p4" });
    expect(first.length).toBeGreaterThan(0);
  });

  it("refused command surfaces as error", async () => {
    await client.launch("achl", Date.now() / 1000 + 60);
    await expect(client.rpc({ type: "shutdown" })).rejects.toThrow(/refused/);
  });
});

describe("bridge client defects", () => {
  const certs = join(resolve(dirname(fileURLToPath(import.meta.url)), "../.."), "tests/fixtures/certs");

  // ---- bridge client -------------------------------------------------------------------------------------------------
  const line = (o: unknown) => JSON.stringify(o) + "\n";
  let servers: tls.Server[] = [];
  let clients: BridgeClient[] = [];
  afterEach(() => {
    clients.forEach((c) => c.close());
    servers.forEach((s) => s.close());
    clients = [];
    servers = [];
  });
  async function setup(onMsg: (m: Record<string, unknown>, s: tls.TLSSocket) => void, authDelayMs = 0) {
    const stats = { closed: 0, connections: 0 };
    const srv = tls.createServer({ cert: readFileSync(join(certs, "server.pem")), key: readFileSync(join(certs, "server.key")) }, (s) => {
      stats.connections++;
      let buf = "";
      s.on("error", () => {});
      s.on("close", () => stats.closed++);
      s.on("data", (d) => {
        buf += d.toString();
        let i: number;
        while ((i = buf.indexOf("\n")) >= 0) {
          const m = JSON.parse(buf.slice(0, i)) as Record<string, unknown>;
          buf = buf.slice(i + 1);
          if (m.op === "auth") setTimeout(() => s.writable && s.write(line({ kind: "auth_ok" })), authDelayMs);
          else onMsg(m, s);
        }
      });
    });
    servers.push(srv);
    await new Promise<void>((r) => srv.listen(0, "127.0.0.1", r));
    const port = (srv.address() as { port: number }).port;
    const sb: RunSandbox = { id: "s", wssUrl: `wss://127.0.0.1:${port}/stream`, ca: readFileSync(join(certs, "ca1.pem"), "utf8"), servername: "localhost", agentToken: "t" };
    const client = new BridgeClient();
    clients.push(client);
    return { client, sb, stats };
  }
  const resp = (id: string) => line({ seq: 1, kind: "stdout", line: JSON.stringify({ type: "response", id, success: true, data: { ok: 1 } }) });

  describe("B5 abort not_running does not reject an unrelated rpc", () => {
    it("get_state still resolves", async () => {
      const { client, sb } = await setup((m, s) => {
        const c = m.command as { type: string; id?: string };
        if (c.type === "abort") s.write(line({ kind: "error", code: "not_running" }));
        else setTimeout(() => s.write(resp(c.id!)), 100);
      });
      await client.connect(sb);
      const p = client.getState();
      client.abort();
      await expect(p).resolves.toMatchObject({ usage: { input: 0, output: 0 } });
    });
    it("a non-snapshot error code does not reject an in-progress snapshot", async () => {
      const { client, sb } = await setup((m, s) => {
        if (m.op === "snapshot") {
          s.write(line({ kind: "error", code: "bogus" }));
          const tar = Buffer.alloc(0);
          setTimeout(() => s.write(line({ kind: "snapshot_end", sha256: "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855", bytes: tar.length })), 50);
        }
      });
      await client.connect(sb);
      const p = client.snapshot("/w");
      const ev = client.events().next().catch((e: Error) => e); // the error frame is surfaced as an event error
      await expect(p).resolves.toMatchObject({ tar: expect.any(Buffer) });
      void ev;
    });
  });

  describe("B6 exit frame rejects pending", () => {
    it("get_state rejects promptly", async () => {
      const { client, sb } = await setup((m, s) => {
        if ((m.command as { type: string }).type === "get_state") s.write(line({ seq: 1, kind: "exit", code: 0 }));
      });
      await client.connect(sb);
      await expect(client.getState()).rejects.toThrow(/agent exited/);
    });
  });

  describe("B6 exit frame vs snapshot", () => {
    it("rejects pending rpcs but not an in-progress snapshot", async () => {
      const { client, sb } = await setup((m, s) => {
        if (m.op === "snapshot") setTimeout(() => s.write(line({ kind: "snapshot_end", sha256: "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855", bytes: 0 })), 150);
        else if ((m.command as { type: string }).type === "get_state") s.write(line({ seq: 1, kind: "exit", code: 0 }));
      });
      await client.connect(sb);
      const snap = client.snapshot("/w");
      const rpc = client.getState();
      await expect(rpc).rejects.toThrow(/agent exited/);
      await expect(snap).resolves.toMatchObject({ tar: expect.any(Buffer) });
    });
  });

  describe("B7 close wakes events()", () => {
    it("iterator settles", async () => {
      const { client, sb } = await setup(() => {});
      await client.connect(sb);
      const it = client.events().next();
      setTimeout(() => client.close(), 20);
      const r = await Promise.race([it, new Promise((res) => setTimeout(() => res("hang"), 500))]);
      expect(r).toMatchObject({ done: true });
    });
  });

  describe("B8 close during the auth handshake destroys the socket", () => {
    it("server sees the connection close", async () => {
      const { client, sb, stats } = await setup(() => {}, 300);
      const p = client.connect(sb);
      p.catch(() => {});
      await new Promise((r) => setTimeout(r, 100));
      client.close();
      await expect(p).rejects.toThrow();
      await new Promise((r) => setTimeout(r, 500));
      expect(stats.closed).toBe(stats.connections);
    });
  });
});
