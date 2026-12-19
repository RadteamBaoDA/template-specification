import { readFileSync } from "node:fs";
import tls from "node:tls";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { afterEach, describe, expect, it } from "vitest";
import { BridgeClient } from "../../app/achl/bridge-client.js";
import type { RunSandbox } from "../../app/sandbox.js";

const certs = join(resolve(dirname(fileURLToPath(import.meta.url)), "../.."), "tests/fixtures/certs");
type Msg = Record<string, unknown>;
const line = (o: unknown) => JSON.stringify(o) + "\n";
const stdout = (seq: number) => line({ seq, kind: "stdout", line: JSON.stringify({ type: "event", event: { type: "x" } }) });

// A hostile bridge: speaks the protocol (auth, auth_ok) and then does whatever `onMsg` says.
let servers: tls.Server[] = [];
let clients: BridgeClient[] = [];
afterEach(() => {
  clients.forEach((c) => c.close());
  servers.forEach((s) => s.close());
  clients = [];
  servers = [];
});

async function setup(onMsg: (m: Msg, s: tls.TLSSocket) => void, opts: { authOk?: boolean; dropAfterAuth?: boolean; stallReauth?: boolean } = {}) {
  const stats = { connections: 0 };
  const srv = tls.createServer({ cert: readFileSync(join(certs, "server.pem")), key: readFileSync(join(certs, "server.key")) }, (s) => {
    stats.connections++;
    let buf = "";
    s.on("error", () => {});
    s.on("data", (d) => {
      buf += d.toString();
      let i: number;
      while ((i = buf.indexOf("\n")) >= 0) {
        const m = JSON.parse(buf.slice(0, i)) as Msg;
        buf = buf.slice(i + 1);
        if (m.op === "auth") {
          if (opts.stallReauth && stats.connections > 1) setTimeout(() => s.destroy(), 1500); // TLS up, never auth_ok
          else if (opts.authOk === false) s.destroy();
          else {
            s.write(line({ kind: "auth_ok" }));
            if (opts.dropAfterAuth && stats.connections > 1) setTimeout(() => s.destroy(), 20);
          }
        } else onMsg(m, s);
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

const drain = async (c: BridgeClient) => {
  try {
    for await (const _ of c.events()) void _;
  } catch (e) {
    return e as Error;
  }
  return null;
};

describe("BridgeClient treats bridge frames as hostile", () => {
  it("bad token: connect rejects promptly, no reconnect storm", async () => {
    const { client, sb, stats } = await setup(() => {}, { authOk: false });
    await expect(client.connect(sb)).rejects.toThrow(/connect failed/);
    await new Promise((r) => setTimeout(r, 1500));
    expect(stats.connections).toBe(1);
  });

  it("replay_gap is fatal: pending rejects, events error, no reconnect", async () => {
    const { client, sb, stats } = await setup((m, s) => {
      if (m.op === "rpc") {
        s.write(line({ kind: "error", code: "replay_gap" }));
        s.destroy();
      }
    });
    await client.connect(sb);
    const p = client.rpc({ type: "get_state", id: "a" });
    await expect(p).rejects.toThrow(/replay_gap/);
    expect((await drain(client))?.message).toMatch(/replay_gap/);
    await new Promise((r) => setTimeout(r, 1000));
    expect(stats.connections).toBe(1);
  });

  it("reconnects are capped across the client lifetime", async () => {
    const { client, sb, stats } = await setup((_m, s) => s.destroy(), { dropAfterAuth: true });
    await client.connect(sb);
    client.kill(); // server drops us after every successful auth
    expect((await drain(client))?.message).toMatch(/reconnect failed/);
    expect(stats.connections).toBeLessThanOrEqual(11);
  }, 20_000);

  it("a request written after secureConnect but before auth_ok on a failing reconnect settles", async () => {
    const { client, sb } = await setup((_m, s) => s.destroy(), { stallReauth: true });
    await client.connect(sb);
    client.kill(); // server drops us; the reconnect's TLS comes up but auth never completes
    await new Promise((r) => setTimeout(r, 450)); // past RECONNECT_DELAY_MS, inside the pre-auth window
    const r = await Promise.race([client.rpc({ type: "get_state", id: "z" }).then(() => "ok", () => "rejected"), new Promise((x) => setTimeout(() => x("hung"), 1000))]);
    expect(r).toBe("rejected");
  }, 20_000);

  it("snapshot chunks must be contiguous", async () => {
    const { client, sb } = await setup((m, s) => {
      if (m.op === "snapshot") s.write(line({ kind: "snapshot_chunk", index: 0, data: "AA==" }) + line({ kind: "snapshot_chunk", index: 2, data: "AA==" }));
    });
    await client.connect(sb);
    await expect(client.snapshot("/workspace/out")).rejects.toThrow(/out of order/);
  });

  it("snapshot accumulation is capped", async () => {
    const big = Buffer.alloc(1024 * 1024).toString("base64");
    const { client, sb } = await setup((m, s) => {
      if (m.op !== "snapshot") return;
      for (let i = 0; i < 53; i++) s.write(line({ kind: "snapshot_chunk", index: i, data: big }));
    });
    await client.connect(sb);
    await expect(client.snapshot("/workspace/out")).rejects.toThrow(/too large/);
  });

  it("rpc-scoped not_running error rejects the pending request", async () => {
    const { client, sb } = await setup((m, s) => {
      if (m.op === "rpc") s.write(line({ kind: "error", code: "not_running" }));
    });
    await client.connect(sb);
    await expect(client.prompt("p1", "hi")).rejects.toThrow(/not_running/);
    await expect(client.getState()).rejects.toThrow(/not_running/);
  });

  it("event queue overflow is terminal", async () => {
    const { client, sb } = await setup((m, s) => {
      if (m.op !== "launch") return;
      let out = "";
      for (let i = 1; i <= 10_100; i++) out += stdout(i);
      s.write(out);
    });
    await client.connect(sb);
    await client.launch("achl", Date.now() / 1000 + 60);
    await new Promise((r) => setTimeout(r, 1000)); // a consumer that does not keep up
    expect((await drain(client))?.message).toMatch(/overflow/);
  });

  it("null child lines are ignored; null/array frames surface as a stream error, not a crash", async () => {
    const a = await setup((m, s) => {
      if (m.op === "launch") s.write(line({ seq: 1, kind: "stdout", line: "null" }) + stdout(2) + line({ seq: 3, kind: "exit", code: 0 }));
    });
    await a.client.connect(a.sb);
    await a.client.launch("achl", Date.now() / 1000 + 60);
    const kinds: string[] = [];
    for await (const e of a.client.events()) kinds.push(e.kind);
    expect(kinds).toEqual(["agent_event", "exit"]);
    const b = await setup((m, s) => {
      if (m.op === "launch") s.write("null\n[]\n");
    });
    await b.client.connect(b.sb);
    await b.client.launch("achl", Date.now() / 1000 + 60);
    expect((await drain(b.client))?.message).toMatch(/malformed/);
  });
});
