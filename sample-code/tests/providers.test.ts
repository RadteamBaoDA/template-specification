import { readFileSync } from "node:fs";
import { randomBytes } from "node:crypto";
import { DatabaseSync } from "node:sqlite";
import { ProviderStore } from "../app/store.js";
import request from "supertest";
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import {
  ALLOWED_URL,
  LOCAL_URL,
  OTHER_ALLOWED_URL,
  SYNTHETIC_KEY,
  SYNTHETIC_KEY_2,
  makeFixture,
  type Fixture,
} from "./fixtures.js";

import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { vi } from "vitest";
type Client = ReturnType<typeof request.agent>;

describe("provider settings", () => {
  let fx: Fixture;
  let client: Client;

  beforeEach(async () => {
    fx = makeFixture();
    client = request.agent(fx.app);
    const login = await client.post("/api/login").send({ token: fx.settings.operatorToken });
    expect(login.status).toBe(200);
  });

  afterEach(() => fx.close());

  async function createProvider(overrides: Record<string, unknown> = {}) {
    const res = await client.post("/api/providers").send({
      name: "Primary",
      baseUrl: ALLOWED_URL,
      model: "model-a",
      apiKey: SYNTHETIC_KEY,
      ...overrides,
    });
    expect(res.status).toBe(201);
    return res.body as { id: string; name: string; baseUrl: string; model: string; hasKey: boolean };
  }

  it("lists and creates providers without exposing the key", async () => {
    const created = await createProvider();
    expect(created).toEqual({
      id: expect.any(String),
      name: "Primary",
      baseUrl: ALLOWED_URL,
      model: "model-a",
      hasKey: true,
      envManaged: false,
    });

    const list = await client.get("/api/providers");
    expect(list.status).toBe(200);
    expect(list.body).toEqual([created]);
    expect(list.text).not.toContain(SYNTHETIC_KEY);
  });

  it("requires a key decision when changing the URL", async () => {
    const provider = await createProvider();

    const res = await client.patch("/api/providers/" + provider.id).send({ baseUrl: OTHER_ALLOWED_URL });
    expect(res.status).toBe(422);
    expect(res.text).not.toContain(SYNTHETIC_KEY);
    expect(res.text).not.toContain(OTHER_ALLOWED_URL);

    const list = await client.get("/api/providers");
    expect(list.body[0].baseUrl).toBe(ALLOWED_URL);
    expect(list.body[0].hasKey).toBe(true);
    expect(fx.store.resolve(provider.id).apiKey).toBe(SYNTHETIC_KEY);
  });

  it("keeps the model change and the key when apiKey is omitted", async () => {
    const provider = await createProvider();

    const res = await client.patch("/api/providers/" + provider.id).send({ model: "model-b" });
    expect(res.status).toBe(200);
    expect(res.body.model).toBe("model-b");
    expect(res.body.hasKey).toBe(true);
    expect(fx.store.resolve(provider.id).apiKey).toBe(SYNTHETIC_KEY);
  });

  it("clears the key when apiKey is null", async () => {
    const provider = await createProvider();

    const res = await client.patch("/api/providers/" + provider.id).send({ apiKey: null });
    expect(res.status).toBe(200);
    expect(res.body.hasKey).toBe(false);
    expect(fx.store.resolve(provider.id).apiKey).toBeNull();
  });

  it("replaces the key when a URL changes with an explicit new key", async () => {
    const provider = await createProvider();

    const res = await client
      .patch("/api/providers/" + provider.id)
      .send({ baseUrl: OTHER_ALLOWED_URL, apiKey: SYNTHETIC_KEY_2 });
    expect(res.status).toBe(200);
    expect(res.body.baseUrl).toBe(OTHER_ALLOWED_URL);
    expect(res.text).not.toContain(SYNTHETIC_KEY_2);
    expect(fx.store.resolve(provider.id)).toMatchObject({
      baseUrl: OTHER_ALLOWED_URL,
      apiKey: SYNTHETIC_KEY_2,
    });
  });

  it("rejects duplicate provider names with 409", async () => {
    await createProvider();
    const res = await client.post("/api/providers").send({
      name: "Primary",
      baseUrl: OTHER_ALLOWED_URL,
      model: "model-z",
    });
    expect(res.status).toBe(409);
  });

  it.each([
    ["not in the allowlist", { baseUrl: "https://evil.test/v1" }],
    ["carries userinfo", { baseUrl: "https://user:pw-synthetic@provider.test/v1" }],
    ["carries a query", { baseUrl: ALLOWED_URL + "?x=1" }],
    ["carries a fragment", { baseUrl: ALLOWED_URL + "#frag" }],
    ["is plain http and not trusted", { baseUrl: "http://provider.test/v1" }],
    ["has a blank model", { model: "   " }],
    ["has a blank name", { name: "  " }],
  ])("returns 422 without echoing input when the endpoint or field is invalid (%s)", async (_label, patch) => {
    const res = await client.post("/api/providers").send({
      name: "Bad",
      baseUrl: ALLOWED_URL,
      model: "m",
      apiKey: SYNTHETIC_KEY,
      ...patch,
    });
    expect(res.status).toBe(422);
    expect(res.text).not.toContain("pw-synthetic");
    expect(res.text).not.toContain(SYNTHETIC_KEY);
  });

  it("accepts a trusted local http endpoint", async () => {
    const res = await client.post("/api/providers").send({ name: "Local", baseUrl: LOCAL_URL, model: "m" });
    expect(res.status).toBe(201);
  });

  it("returns 404 for unknown provider ids on PATCH and DELETE", async () => {
    const id = randomBytes(16).toString("hex");
    expect((await client.patch("/api/providers/" + id).send({ model: "x" })).status).toBe(404);
    expect((await client.delete("/api/providers/" + id)).status).toBe(404);
  });

  it("deletes a provider with 204 and then reports it missing", async () => {
    const provider = await createProvider();
    const res = await client.delete("/api/providers/" + provider.id);
    expect(res.status).toBe(204);
    expect((await client.get("/api/providers")).body).toEqual([]);
    expect((await client.delete("/api/providers/" + provider.id)).status).toBe(404);
  });

  it("returns 409 for PATCH and DELETE while a provider is reserved", async () => {
    const provider = await createProvider();
    const db = new DatabaseSync(fx.settings.dbPath);
    db.prepare("INSERT INTO active_slot (id, sessionId, providerId) VALUES (1, ?, ?)").run("session-1", provider.id);

    expect((await client.patch("/api/providers/" + provider.id).send({ model: "x" })).status).toBe(409);
    expect((await client.delete("/api/providers/" + provider.id)).status).toBe(409);

    db.prepare("DELETE FROM active_slot WHERE id = 1").run();
    db.close();
    expect((await client.delete("/api/providers/" + provider.id)).status).toBe(204);
  });

  it("stores the key encrypted: the database file has no plaintext", async () => {
    await createProvider();
    const bytes = readFileSync(fx.settings.dbPath);
    expect(bytes.includes(Buffer.from(SYNTHETIC_KEY))).toBe(false);
  });

  it("refuses an unreadable stored key instead of falling back to plaintext", async () => {
    const provider = await createProvider();
    const db = new DatabaseSync(fx.settings.dbPath);
    db.prepare("UPDATE providers SET api_key_ct = ? WHERE id = ?").run(randomBytes(32), provider.id);
    db.close();
    let message = "";
    try {
      fx.store.resolve(provider.id);
    } catch (err) {
      message = (err as Error).message;
    }
    expect(message).toBe("stored provider key is unreadable");
    expect(message).not.toContain(SYNTHETIC_KEY);
  });

  function resolveError(id: string): string {
    try {
      fx.store.resolve(id);
    } catch (err) {
      return (err as Error).message;
    }
    return "";
  }

  it("binds the encrypted key to its row: a DB-level base_url edit makes resolve fail", async () => {
    const provider = await createProvider();
    const db = new DatabaseSync(fx.settings.dbPath);
    db.prepare("UPDATE providers SET base_url = ? WHERE id = ?").run(OTHER_ALLOWED_URL, provider.id);
    db.close();
    const message = resolveError(provider.id);
    expect(message).toBe("stored provider key is unreadable");
    expect(message).not.toContain(SYNTHETIC_KEY);
  });

  it("refuses to resolve a provider whose URL left the allowlist", async () => {
    const provider = await createProvider();
    const narrowed = new ProviderStore(fx.settings.dbPath, fx.settings.masterKey, {
      allowedBaseUrls: [OTHER_ALLOWED_URL],
      trustedLocalUrls: [],
    });
    try {
      expect(() => narrowed.resolve(provider.id)).toThrow();
      expect(narrowed.listPublic()).toHaveLength(1);
    } finally {
      narrowed.close();
    }
  });

  it("rejects a truncated GCM tag", async () => {
    const provider = await createProvider();
    const db = new DatabaseSync(fx.settings.dbPath);
    const row = db.prepare("SELECT api_key_tag AS t FROM providers WHERE id = ?").get(provider.id) as { t: Uint8Array };
    db.prepare("UPDATE providers SET api_key_tag = ? WHERE id = ?").run(row.t.slice(0, 4), provider.id);
    db.close();
    expect(resolveError(provider.id)).toBe("stored provider key is unreadable");
  });

  it("returns a JSON 404 for unknown /api routes without echoing the path", async () => {
    const res = await client.get("/api/nope");
    expect(res.status).toBe(404);
    expect(res.body).toEqual({ error: "not_found" });
    expect(res.text).not.toContain("nope");
  });

  it("answers 401 before parsing a malformed JSON body", async () => {
    const res = await request(fx.app)
      .post("/api/providers")
      .set("Content-Type", "application/json")
      .send("{bad");
    expect(res.status).toBe(401);
  });

  it("accepts a same-origin Origin header", async () => {
    const res = await client
      .post("/api/providers")
      .set("Host", "127.0.0.1:3000")
      .set("Origin", "http://127.0.0.1:3000")
      .send({ name: "Origin", baseUrl: ALLOWED_URL, model: "m" });
    expect(res.status).toBe(201);
  });

  it("AC-01: model change persists, URL change without key is refused, nothing leaks", async () => {
    const provider = await createProvider();
    expect((await client.patch("/api/providers/" + provider.id).send({ model: "model-b" })).status).toBe(200);
    const res = await client.patch("/api/providers/" + provider.id).send({ baseUrl: OTHER_ALLOWED_URL });
    expect(res.status).toBe(422);
    expect(res.text).not.toContain(SYNTHETIC_KEY);
    const list = await client.get("/api/providers");
    expect(list.body[0]).toMatchObject({ model: "model-b", baseUrl: ALLOWED_URL });
  });

  it("rejects unauthenticated writes, a forged cookie and a wrong bearer with 401", async () => {
    const provider = await createProvider();
    const anon = request(fx.app);
    expect((await anon.post("/api/providers").send({})).status).toBe(401);
    expect((await anon.patch("/api/providers/" + provider.id).send({ model: "x" })).status).toBe(401);
    expect((await anon.delete("/api/providers/" + provider.id)).status).toBe(401);
    expect((await anon.get("/api/providers").set("Cookie", "agent_session=forged")).status).toBe(401);
    expect((await anon.get("/api/providers").set("Authorization", "Bearer wrong")).status).toBe(401);
  });

  it.each([
    ["trailing slash", ALLOWED_URL + "/"],
    ["uppercase scheme", "HTTPS://provider.test/v1"],
    ["uppercase host", "https://PROVIDER.test/v1"],
    ["explicit :443", "https://provider.test:443/v1"],
    ["leading space", " " + ALLOWED_URL],
  ])("rejects a non-normalized URL with 422 (%s)", async (_label, baseUrl) => {
    const res = await client.post("/api/providers").send({ name: "N", baseUrl, model: "m" });
    expect(res.status).toBe(422);
  });

  it("requires authentication for management routes", async () => {
    const anon = request(fx.app);
    expect((await anon.get("/api/providers")).status).toBe(401);
    expect((await anon.post("/api/login").send({ token: "wrong-token" })).status).toBe(401);
  });

  it("accepts a bearer token as an alternative to the cookie", async () => {
    const res = await request(fx.app)
      .get("/api/providers")
      .set("Authorization", "Bearer " + fx.settings.operatorToken);
    expect(res.status).toBe(200);
  });

  it("issues an HttpOnly SameSite=Strict session cookie at login", async () => {
    const res = await request(fx.app).post("/api/login").send({ token: fx.settings.operatorToken });
    const cookie = String(res.headers["set-cookie"]?.[0] ?? "");
    expect(cookie).toMatch(/HttpOnly/i);
    expect(cookie).toMatch(/SameSite=Strict/i);
  });

  it("rejects a foreign browser Origin with 403 even when authenticated", async () => {
    const res = await client.get("/api/providers").set("Origin", "https://evil.test");
    expect(res.status).toBe(403);
  });

  it("rejects a non-loopback Host header with 403", async () => {
    const res = await request(fx.app)
      .get("/api/providers")
      .set("Authorization", "Bearer " + fx.settings.operatorToken)
      .set("Host", "evil.test");
    expect(res.status).toBe(403);
  });
});

describe("provider listing", () => {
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


  // ---- B24: the public provider says whether the boot seed owns it ---------------------------------------------------
  describe("B24 provider listing marks env-managed rows", () => {
    it("envManaged is true for an env-seeded provider and false for a UI-created one", () => {
      const dir = tempDir();
      const store = new ProviderStore(join(dir, "p.sqlite"), randomBytes(32), { allowedBaseUrls: [ALLOWED_URL], trustedLocalUrls: [] });
      store.upsertEnvProvider({ name: "env-model", baseUrl: ALLOWED_URL, model: "m", apiKey: null });
      store.create({ name: "ui-model", baseUrl: ALLOWED_URL, model: "m", apiKey: null });
      const byName = Object.fromEntries(store.listPublic().map((p) => [p.name, p]));
      expect(byName["env-model"]).toMatchObject({ envManaged: true });
      expect(byName["ui-model"]).toMatchObject({ envManaged: false });
      store.close();
    });
  });
});
