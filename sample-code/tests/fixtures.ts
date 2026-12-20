import { mkdtempSync, rmSync } from "node:fs";
import { randomBytes } from "node:crypto";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { Express } from "express";
import { createApp, type Settings } from "../app/main.js";
import type { ProviderStore } from "../app/store.js";

// Synthetic secrets only.
export const SYNTHETIC_KEY = "sk-synthetic-test-key-0001";
export const SYNTHETIC_KEY_2 = "sk-synthetic-test-key-0002";
export const ALLOWED_URL = "https://provider.test/v1";
export const OTHER_ALLOWED_URL = "https://other.test/v1";
export const LOCAL_URL = "http://localhost:11434/v1";

export interface Fixture {
  settings: Settings;
  app: Express;
  store: ProviderStore;
  dir: string;
  close: () => void;
}

export function makeFixture(): Fixture {
  const dir = mkdtempSync(join(tmpdir(), "agent-sample-"));
  const settings: Settings = {
    operatorToken: randomBytes(32).toString("hex"),
    masterKey: randomBytes(32),
    dbPath: join(dir, "test.sqlite"),
    allowedBaseUrls: [ALLOWED_URL, OTHER_ALLOWED_URL],
    trustedLocalUrls: [LOCAL_URL],
    proxyHost: "127.0.0.1",
    proxyPort: 0,
    mgmtPort: 0,
    mgmtProbeExtra: [],
    openSandboxDomain: "127.0.0.1:8080",
    openSandboxProtocol: "http",
    sandboxImage: "agent-sample-rust:local",
    proxyPublicUrl: "http://host.docker.internal:8788/v1",
    achlEnabled: false,
    learnerPort: 0,
    learnerToken: null,
    thresholdProfile: "local",
    achlImage: "agent-sample-achl:local",
    checkerImage: "agent-sample-checker:local",
    dataDir: dir,
  };
  const app = createApp(settings);
  const store = app.locals.store as ProviderStore;
  return {
    settings,
    app,
    store,
    dir,
    close() {
      store.close();
      rmSync(dir, { recursive: true, force: true });
    },
  };
}
