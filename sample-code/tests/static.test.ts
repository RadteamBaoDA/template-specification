import { mkdtempSync, mkdirSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import express from "express";
import request from "supertest";
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { createApp } from "../app/main.js";
import { mountStatic } from "../app/static.js";
import { makeFixture, type Fixture } from "./fixtures.js";

// Disposable stand-in for web/dist: the test never depends on a real build.
let dist: string;

beforeEach(() => {
  dist = mkdtempSync(join(tmpdir(), "static-dist-"));
  mkdirSync(join(dist, "assets"));
  writeFileSync(join(dist, "index.html"), "<!doctype html><title>app</title>");
  writeFileSync(join(dist, "assets", "app.js"), "console.log('built');");
});

afterEach(() => rmSync(dist, { recursive: true, force: true }));

function build() {
  const app = express();
  app.get("/api/ping", (_req, res) => res.json({ ok: true }));
  mountStatic(app, dist);
  return app;
}

describe("mountStatic", () => {
  it("serves a built asset", async () => {
    const res = await request(build()).get("/assets/app.js");
    expect(res.status).toBe(200);
    expect(res.text).toContain("built");
  });

  it("keeps API 404s as JSON, never the SPA shell", async () => {
    const res = await request(build()).get("/api/nope").set("Accept", "text/html");
    expect(res.status).toBe(404);
    expect(res.headers["content-type"]).toMatch(/json/);
    expect(res.body).toEqual({ error: "not_found" });
    expect(res.text).not.toContain("<title>app</title>");
  });

  it("falls back to index.html for client routes that accept html", async () => {
    const res = await request(build()).get("/some/route").set("Accept", "text/html");
    expect(res.status).toBe(200);
    expect(res.text).toContain("<title>app</title>");
  });

  it("does not fall back for non-HTML requests", async () => {
    const res = await request(build()).get("/some/route").set("Accept", "application/json");
    expect(res.status).toBe(404);
    expect(res.text).not.toContain("<title>app</title>");
  });
});

describe("createApp static mount", () => {
  let fx: Fixture;
  beforeEach(() => {
    fx = makeFixture();
  });
  afterEach(() => fx.close());

  it("serves index.html at / and keeps /api 404s as JSON", async () => {
    const app = createApp(fx.settings, fx.store, { staticDir: dist });
    const root = await request(app).get("/").set("Accept", "text/html");
    expect(root.status).toBe(200);
    expect(root.text).toContain("<title>app</title>");
    const api = await request(app)
      .get("/api/nope")
      .set("Authorization", "Bearer " + fx.settings.operatorToken)
      .set("Accept", "text/html");
    expect(api.status).toBe(404);
    expect(api.headers["content-type"]).toMatch(/json/);
    expect(api.body).toEqual({ error: "not_found" });
  });
});
