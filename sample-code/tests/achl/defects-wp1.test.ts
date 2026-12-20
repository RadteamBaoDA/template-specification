import { spawnSync } from "node:child_process";
import { readFileSync } from "node:fs";
import net from "node:net";
import tls from "node:tls";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { afterEach, describe, expect, it, vi } from "vitest";
import { BridgeClient } from "../../app/achl/bridge-client.js";
import { wireGrantUsage } from "../../app/achl/budget.js";
import { openAchlDb } from "../../app/achl/db.js";
import { storeUpload } from "../../app/achl/files.js";
import { judgeRoute } from "../../app/achl/routes-policy.js";
import { GrantStore } from "../../app/proxy.js";
import { CHECKER_PROBE_SCRIPT } from "../../app/achl/checker.js";
import { splitHostPort, type RunSandbox } from "../../app/sandbox.js";
import { zip } from "./zip.js";

const certs = join(resolve(dirname(fileURLToPath(import.meta.url)), "../.."), "tests/fixtures/certs");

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

describe("B2 macro content type obfuscation", () => {
  let dir: string;
  const up = (bytes: Buffer) => {
    dir = mkdtempSync(join(tmpdir(), "achl-wp1-"));
    const db = openAchlDb(join(dir, "t.sqlite"));
    try {
      return storeUpload(db, dir, { name: "a.xlsx", bytes });
    } finally {
      db.close();
    }
  };
  afterEach(() => rmSync(dir, { recursive: true, force: true, maxRetries: 5, retryDelay: 50 }));
  const base = (ct: string) => zip({ "[Content_Types].xml": ct, "xl/workbook.xml": "<w/>" });
  it("decodes numeric character references", () => {
    const ct = '<Types><Override ContentType="application/vnd.ms-office.&#x76;baProject"/></Types>';
    expect(() => up(base(ct))).toThrow(expect.objectContaining({ code: "macro_refused" }));
  });
  it("decodes UTF-16LE with BOM", () => {
    const txt = "<Types><Override ContentType='application/vnd.ms-office.vbaProject'/></Types>"; // even length ASCII
    const pad = txt.length % 2 ? txt + " " : txt;
    const body = Buffer.concat([Buffer.from([0xff, 0xfe]), Buffer.from(pad, "utf16le")]);
    const ph = "Q".repeat(body.length);
    const zb = base(ph);
    const at = zb.indexOf(ph);
    body.copy(zb, at);
    expect(() => up(zb)).toThrow(expect.objectContaining({ code: "macro_refused" }));
  });
  // raw bytes substituted into a stored entry (placeholder keeps the zip layout valid)
  const raw = (body: Buffer) => {
    const ph = "Q".repeat(body.length);
    const zb = base(ph);
    body.copy(zb, zb.indexOf(ph));
    return zb;
  };
  const vba = "<Types><Override ContentType='application/vnd.ms-office.vbaProject'/></Types>";
  const u32 = (be: boolean) => {
    const b = Buffer.alloc(vba.length * 4);
    [...vba].forEach((c, i) => (be ? b.writeUInt32BE(c.charCodeAt(0), i * 4) : b.writeUInt32LE(c.charCodeAt(0), i * 4)));
    return b;
  };
  it.each([
    ["BOM-less UTF-16LE", () => Buffer.from(vba, "utf16le")],
    ["BOM-less UTF-16BE", () => Buffer.from(vba, "utf16le").swap16()],
    ["BOM-less UTF-32LE", () => u32(false)],
    ["UTF-32LE with BOM", () => Buffer.concat([Buffer.from([0xff, 0xfe, 0, 0]), u32(false)])],
  ])("refuses %s", (_n, mk) => {
    expect(() => up(raw(mk()))).toThrow(expect.objectContaining({ code: "file_content_mismatch" }));
  });
  it("still accepts plain UTF-8", () => {
    expect(up(base("<Types/>")).name).toBe("a.xlsx");
  });
  it("refuses duplicate entry names", () => {
    const zb = zip({ "[Content_Types].xml": "<Types/>", "xl/workbook.xml": "<w/>", "xl/b.xml": "<b/>", "xl/a.xml": "<a/>" });
    for (let at = zb.indexOf("xl/b.xml"); at >= 0; at = zb.indexOf("xl/b.xml", at + 1)) Buffer.from("xl/a.xml").copy(zb, at);
    expect(() => up(zb)).toThrow(expect.objectContaining({ code: "file_content_mismatch" }));
  });
  it("refuses entry names that differ only in case (OPC part names are case-insensitive)", () => {
    const zb = zip({ "[Content_Types].xml": "<Types/>", "xl/workbook.xml": "<w/>", "xl/b.xml": "<b/>", "xl/a.xml": "<a/>" });
    for (let at = zb.indexOf("xl/b.xml"); at >= 0; at = zb.indexOf("xl/b.xml", at + 1)) Buffer.from("XL/A.xml").copy(zb, at);
    expect(() => up(zb)).toThrow(expect.objectContaining({ code: "file_content_mismatch" }));
  });
});

describe("B3 GrantStore totals pruned after revoke", () => {
  it("drops totals 10 minutes after revoke", () => {
    vi.useFakeTimers();
    try {
      const g = new GrantStore();
      g.issue("r1", "s", "p", "m", Date.now() + 3_600_000);
      g.record({ runId: "r1" } as never, { input: 1, output: 1, known: true });
      g.revoke("r1");
      expect(g.usage("r1").known).toBe(true);
      vi.advanceTimersByTime(10 * 60_000 + 1);
      expect(g.usage("r1").known).toBe(false);
    } finally {
      vi.useRealTimers();
    }
  });
  it("does not drop totals of a re-issued run id", () => {
    vi.useFakeTimers();
    try {
      const g = new GrantStore();
      g.issue("r1", "s", "p", "m", Date.now() + 3_600_000);
      g.revoke("r1");
      g.issue("r1", "s", "p", "m", Date.now() + 3_600_000);
      g.record({ runId: "r1" } as never, { input: 1, output: 1, known: true });
      vi.advanceTimersByTime(10 * 60_000 + 1);
      expect(g.usage("r1").known).toBe(true);
      g.revoke("r1");
    } finally {
      vi.useRealTimers();
    }
  });
});

describe("B4 budget hook falls back to unknown charge", () => {
  it("records an unknown charge when the price lookup throws", () => {
    const db = openAchlDb(":memory:");
    db.prepare("INSERT INTO achl_study(scope, id, cell, code, window_end, fixture_revision, status) VALUES ('local','s1','c','x','w',1,'leased')").run();
    db.exec("DROP TABLE achl_route_price");
    const grants = new GrantStore();
    wireGrantUsage(db, grants);
    const g = { runId: "r", providerId: "p", purpose: "run", studyId: "s1", achl: { routeRevision: "1" } } as never;
    grants.record(g, { input: 1, output: 1, known: true });
    expect((db.prepare("SELECT COUNT(*) AS n FROM achl_charge_unknown").get() as { n: number }).n).toBe(1);
    db.close();
  });
});

describe("B39 fault-path cost validation", () => {
  const profile = { profileId: "p" } as never;
  it.each([-1, NaN, Infinity])("billedCostUsd %s becomes null", (c) => {
    expect(judgeRoute({ profile, fault: "route_drift", billedCostUsd: c }).observedCounters.billedCostUsd).toBeNull();
  });
  it.each([-1, NaN, Infinity])("no-fault billedCostUsd %s is held", (c) => {
    expect(judgeRoute({ profile, billedCostUsd: c })).toMatchObject({ disposition: "held", reasonCodes: ["MISSING_OR_OVERLAPPING_USAGE"] });
  });
  it("keeps a valid cost", () => {
    expect(judgeRoute({ profile, fault: "route_drift", billedCostUsd: 0.5 }).observedCounters.billedCostUsd).toBe(0.5);
  });
});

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
