import { createServer } from "node:net";
import { mkdtempSync, existsSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { expect, it, vi } from "vitest";
import { main } from "../../scripts/achl-sweep.js";

import { type AddressInfo } from "node:net";
import { afterEach, describe } from "vitest";
import { main as sweepMain } from "../../scripts/achl-sweep.js";
// I-2: the sweep starts its own app stack on the same DB, so it must refuse while another app holds the ports.
it("refuses with exit 1, before opening the DB or starting anything, while the app's port answers", async () => {
  const srv = createServer();
  await new Promise<void>((r) => srv.listen(0, "127.0.0.1", r));
  const port = (srv.address() as { port: number }).port;
  const dir = mkdtempSync(join(tmpdir(), "achl-sweepscript-"));
  const dbPath = join(dir, "t.sqlite");
  const err = vi.spyOn(console, "error").mockImplementation(() => undefined);
  try {
    const env = {
      AGENT_OPERATOR_TOKEN: "o".repeat(40), AGENT_MASTER_KEY_B64: Buffer.alloc(32, 1).toString("base64"), ACHL_ENABLED: "1",
      AGENT_DB_PATH: dbPath, AGENT_MGMT_PORT: String(port), AGENT_PROXY_PORT: "0",
    } as NodeJS.ProcessEnv;
    expect(await main([], env)).toBe(1);
    expect(err.mock.calls.flat().join(" ")).toContain("app_running");
    expect(existsSync(dbPath)).toBe(false); // nothing was started or opened on the live DB
  } finally {
    err.mockRestore();
    srv.close();
    rmSync(dir, { recursive: true, force: true });
  }
});

describe("sweep port check", () => {
  const dirs: string[] = [];
  function tempDir(): string {
    const dir = mkdtempSync(join(tmpdir(), "achl-wp4-"));
    dirs.push(dir);
    return dir;
  }
  afterEach(() => {
    vi.restoreAllMocks();
    for (const d of dirs.splice(0)) rmSync(d, { recursive: true, force: true, maxRetries: 5, retryDelay: 50 });
  });


  // ---- B26: the sweep refuses when the app listens on a non-loopback proxy host ---------------------------------------
  describe("B26 achl-sweep port check follows the proxy host", () => {
    it("refuses with app_running when the proxy listens only on a non-loopback address", async () => {
      const srv = createServer();
      try {
        await new Promise<void>((resolve, reject) => {
          srv.once("error", reject);
          srv.listen(0, "127.0.0.2", () => resolve());
        });
      } catch {
        return; // this host cannot bind a second loopback address; the check cannot be exercised here
      }
      const port = (srv.address() as AddressInfo).port;
      const dir = tempDir();
      const dbPath = join(dir, "t.sqlite");
      const err = vi.spyOn(console, "error").mockImplementation(() => undefined);
      try {
        const env = {
          AGENT_OPERATOR_TOKEN: "o".repeat(40), AGENT_MASTER_KEY_B64: Buffer.alloc(32, 1).toString("base64"), ACHL_ENABLED: "1",
          AGENT_DB_PATH: dbPath, AGENT_MGMT_PORT: "0", AGENT_PROXY_PORT: String(port), AGENT_PROXY_HOST: "127.0.0.2",
        } as NodeJS.ProcessEnv;
        expect(await sweepMain([], env)).toBe(1);
        expect(err.mock.calls.flat().join(" ")).toContain("app_running");
      } finally {
        err.mockRestore();
        await new Promise<void>((r) => srv.close(() => r()));
      }
    });
  });
});
