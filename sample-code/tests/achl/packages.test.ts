import { createHash } from "node:crypto";
import { existsSync, mkdtempSync, readdirSync, readFileSync, rmSync, statSync, utimesSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { spawnSync } from "node:child_process";
import { afterEach, describe, expect, it } from "vitest";
import { openAchlDb } from "../../app/achl/db.js";
import { seedAchl } from "../../app/achl/fixtures.js";
import { SEED_CATALOG, type Template } from "../../app/achl/templates.js";
import { buildAssignment, buildPackage, type RouteBinding, type TaskContract } from "../../app/achl/packages.js";

const SEED_ROOT = fileURLToPath(new URL("../../achl-seed/", import.meta.url));
// Real binary: ACHL_RUST_BIN, else the repo's debug build (repo root = nearest ancestor holding a built rust-lightweight-agent/).
function findRustBin(): string {
  if (process.env.ACHL_RUST_BIN) return process.env.ACHL_RUST_BIN;
  let dir = dirname(fileURLToPath(import.meta.url));
  for (let i = 0; i < 8; i++, dir = dirname(dir)) {
    const bin = join(dir, "rust-lightweight-agent/target/debug/rust-lightweight-agent" + (process.platform === "win32" ? ".exe" : ""));
    if (existsSync(bin)) return bin; // worktrees fall through to the main checkout's build
  }
  return "";
}
const RUST_BIN = findRustBin();

const dirs: string[] = [];
function tempDir(): string {
  const dir = mkdtempSync(join(tmpdir(), "achl-pkg-"));
  dirs.push(dir);
  return dir;
}
afterEach(() => {
  for (const d of dirs.splice(0)) rmSync(d, { recursive: true, force: true });
});

// Seed fragments are read from achl-seed/catalog by the sha256 that seedAchl recorded in the DB.
function seededFragments(): Record<string, string> {
  const dir = tempDir();
  const db = openAchlDb(join(dir, "achl.db"));
  seedAchl(db, SEED_ROOT);
  const rows = db.prepare("SELECT item_ref, sha256 FROM achl_catalog_item").all() as { item_ref: string; sha256: string }[];
  db.close();
  const out: Record<string, string> = {};
  for (const row of rows) {
    const entry = SEED_CATALOG.find((e) => e.ref === row.item_ref)!;
    const buf = readFileSync(join(SEED_ROOT, "catalog", entry.family, entry.file));
    expect(createHash("sha256").update(buf).digest("hex")).toBe(row.sha256);
    out[row.item_ref] = buf.toString("utf8");
  }
  return out;
}

const TEMPLATES = (JSON.parse(readFileSync(join(SEED_ROOT, "templates.json"), "utf8")) as { templates: Template[] }).templates;
const TEMPLATE = TEMPLATES.find((t) => t.id === "jobbench_professional")!;

function contractOf(t: Template): TaskContract {
  return {
    templateId: t.id,
    family: t.family,
    language: t.language,
    constraints: t.constraints,
    outputContract: t.outputContract,
    requiredChecks: t.requiredChecks,
    sourceHandles: [],
  };
}
const CONTRACT = contractOf(TEMPLATE);

function packageInput(overrides: Partial<Parameters<typeof buildPackage>[1]> = {}): Parameters<typeof buildPackage>[1] {
  const frags = seededFragments();
  return {
    release: "rel-test-1",
    family: TEMPLATE.family,
    profile: "production",
    image: "achl-image:1",
    policy: "default-policy",
    promptId: "prompt-base",
    skillId: "skill-reconcile",
    active: ["read"],
    deferred: ["write"],
    checks: ["prof.artifacts", "prof.totals"],
    limits: { turns: 20, repairs: 1, delegates: 0, toolCalls: 10 },
    items: [
      { id: "prompt-base", kind: "prompt", text: frags["jobbench_professional-base@1"], language: "en" },
      { id: "skill-reconcile", kind: "skill", text: frags["jobbench_professional-reconcile-totals@1"], language: "en", triggers: ["totals"] },
    ],
    ...overrides,
  };
}

function sha256(buf: Buffer | string): string {
  return createHash("sha256").update(buf).digest("hex");
}

const ROUTE: RouteBinding = {
  profileId: "production",
  provider: "test-provider",
  modelId: "test-model",
  reportedRevision: "achlsvc-0.3.0",
  gatewayDeployment: "gw-test",
  proxyUrl: "http://127.0.0.1:8787/v1",
  protocolAdapter: "openai-completions",
  region: "test-region",
  language: "en",
  policy: "default-policy",
  contextWindow: 32768,
  maxTokens: 4096,
  localOnly: false,
  scopedGrantEnv: "ACHL_GRANT",
};

function assignmentFor(
  dataDir: string,
  digest: string,
  entries: ReturnType<typeof buildPackage>["entries"],
  t: Template = TEMPLATE,
  tools: string[] = ["read", "write"],
): string {
  return buildAssignment({
    binding: "binding-test-1",
    expiresAt: Math.floor(Date.now() / 1000) + 3600,
    packageDigest: digest,
    entries,
    contract: contractOf(t),
    route: { ...ROUTE, language: t.language },
    allowedTools: tools,
    limits: { maxTurns: 20, maxRepairs: 1, maxDelegates: 0, maxToolCalls: 10 },
    family: t.family,
    profile: "production",
    image: "achl-image:1",
    policy: "default-policy",
  });
}

describe("buildPackage", () => {
  it("digest is sha256 of manifest bytes and rebuild is byte-identical", () => {
    const dataDir = tempDir();
    const first = buildPackage(dataDir, packageInput());
    const manifestBytes = readFileSync(join(first.dir, "manifest.json"));
    expect(first.digest).toBe(sha256(manifestBytes));
    expect(first.dir).toBe(join(dataDir, "packages", first.digest));

    const second = buildPackage(dataDir, packageInput());
    expect(second.digest).toBe(first.digest);
    expect(readFileSync(join(second.dir, "manifest.json"))).toEqual(manifestBytes);

    for (const entry of first.entries) {
      const itemBytes = readFileSync(join(first.dir, entry.path));
      expect(entry.path).toBe(`items/${entry.sha256}.md`);
      expect(entry.bytes).toBe(itemBytes.length);
      expect(sha256(itemBytes)).toBe(entry.sha256);
    }
  });

  it("rejects .py, .mjs and shebang items", () => {
    const dataDir = tempDir();
    const base = packageInput().items;
    expect(() => buildPackage(dataDir, packageInput({ items: [...base, { id: "helper.py", kind: "reference", text: "x = 1\n" }] }))).toThrow();
    expect(() => buildPackage(dataDir, packageInput({ items: [...base, { id: "helper.mjs", kind: "reference", text: "export {};\n" }] }))).toThrow();
    expect(() => buildPackage(dataDir, packageInput({ items: [...base, { id: "run-me", kind: "reference", text: "#!/bin/sh\necho hi\n" }] }))).toThrow();
  });

  it("same manifest with an extra unnamed item throws; identical rebuild is a no-op", () => {
    const dataDir = tempDir();
    const first = buildPackage(dataDir, packageInput());
    const again = buildPackage(dataDir, packageInput());
    expect(again.digest).toBe(first.digest);
    const extra = [...packageInput().items, { id: "ref-extra", kind: "reference" as const, text: "extra reference\n" }];
    expect(() => buildPackage(dataDir, packageInput({ items: extra }))).toThrow();
    // the live release dir is untouched
    expect(readdirSync(join(first.dir, "items")).length).toBe(first.entries.length);
  });

  it("rejects active and deferred tools that overlap", () => {
    expect(() => buildPackage(tempDir(), packageInput({ active: ["read"], deferred: ["read"] }))).toThrow();
  });

  it("manifest checks cover contract.requiredChecks", () => {
    const built = buildPackage(tempDir(), packageInput());
    const manifest = JSON.parse(readFileSync(join(built.dir, "manifest.json"), "utf8")) as { checks: string[]; active: string[]; deferred: string[] };
    for (const id of CONTRACT.requiredChecks) expect(manifest.checks).toContain(id);
    expect(manifest.active.filter((t) => manifest.deferred.includes(t))).toEqual([]);
  });
});

describe("buildAssignment", () => {
  it("emits camelCase schema-1 JSON within the 256 KiB limit", () => {
    const dataDir = tempDir();
    const built = buildPackage(dataDir, packageInput());
    const text = assignmentFor(dataDir, built.digest, built.entries);
    expect(Buffer.byteLength(text)).toBeLessThanOrEqual(256 * 1024);
    const parsed = JSON.parse(text) as Record<string, unknown>;
    expect(parsed.schema).toBe(1);
    expect(parsed.maxPackageBytes).toBe(4194304);
    expect(parsed.packageDigest).toBe(built.digest);
    expect(parsed.expiresAt).toEqual(expect.any(Number));
    expect(parsed.route).toMatchObject({ protocolAdapter: "openai-completions", scopedGrantEnv: "ACHL_GRANT" });
    expect(parsed.catalog).toEqual(built.entries);
  });
});

const rustBinAvailable = RUST_BIN !== "" && existsSync(RUST_BIN);
if (!rustBinAvailable) console.warn("ACHL real-binary tests SKIPPED: set ACHL_RUST_BIN or build rust-lightweight-agent (cargo build)");

function runLaunch(assignmentPath: string, packageDir: string, stdin: string) {
  return spawnSync(RUST_BIN, ["run", "--rpc", "--achl-assignment", assignmentPath, "--achl-package", packageDir], {
    input: stdin,
    timeout: 20000,
    encoding: "utf8",
    env: {
      PATH: process.env.PATH ?? "",
      SYSTEMROOT: process.env.SYSTEMROOT ?? "",
      TEMP: process.env.TEMP ?? "",
      TMP: process.env.TMP ?? "",
      ACHL_GRANT: "x",
    },
  });
}

describe("Rust load_launch compatibility", () => {
  it.skipIf(!rustBinAvailable)("Rust load_launch accepts the package", () => {
    const dataDir = tempDir();
    const built = buildPackage(dataDir, packageInput());
    const assignmentPath = join(dataDir, "assignment.json");
    writeFileSync(assignmentPath, assignmentFor(dataDir, built.digest, built.entries));
    const res = runLaunch(assignmentPath, built.dir, '{"id":"s1","type":"get_state"}\n');
    expect(res.stderr).not.toMatch(/invalid_assignment|digest_mismatch|undeclared_file|missing_catalog_ref|invalid_route|profile_mismatch/);
    expect(res.status).toBe(0);
    expect(res.stdout).toContain("achlMetrics");
  });

  it.skipIf(!rustBinAvailable)("Rust rejects a tampered item", () => {
    const dataDir = tempDir();
    const built = buildPackage(dataDir, packageInput());
    const assignmentPath = join(dataDir, "assignment.json");
    writeFileSync(assignmentPath, assignmentFor(dataDir, built.digest, built.entries));
    const target = join(built.dir, built.entries[0].path);
    const bytes = readFileSync(target);
    bytes[0] = bytes[0] ^ 0x01;
    writeFileSync(target, bytes);
    const res = runLaunch(assignmentPath, built.dir, '{"id":"s1","type":"get_state"}\n');
    expect(res.status).not.toBe(0);
    expect(res.stderr).toContain("digest_mismatch");
  });
});


describe("seed templates launch with the real binary", () => {
  for (const t of TEMPLATES) {
    it.skipIf(!rustBinAvailable)(`${t.id}: package built from toolCeiling is accepted`, () => {
      const frags = seededFragments();
      const prompt = SEED_CATALOG.find((e) => e.family === t.family && e.kind === "prompt")!;
      const skill = SEED_CATALOG.find((e) => e.family === t.family && e.kind === "skill")!;
      const dataDir = tempDir();
      const built = buildPackage(dataDir, {
        release: `rel-${t.id}`,
        family: t.family,
        profile: "production",
        image: "achl-image:1",
        policy: "default-policy",
        promptId: "prompt-base",
        skillId: "skill-1",
        active: t.toolCeiling,
        deferred: [],
        checks: t.requiredChecks,
        limits: { turns: 20, repairs: 1, delegates: 0, toolCalls: 10 },
        items: [
          { id: "prompt-base", kind: "prompt", text: frags[prompt.ref], language: t.language },
          { id: "skill-1", kind: "skill", text: frags[skill.ref], language: t.language, triggers: t.keywords.en },
        ],
      });
      const assignmentPath = join(dataDir, "assignment.json");
      writeFileSync(assignmentPath, assignmentFor(dataDir, built.digest, built.entries, t, t.toolCeiling));
      const res = runLaunch(assignmentPath, built.dir, '{"id":"s1","type":"get_state"}\n');
      expect(res.stderr).toBe("");
      expect(res.status).toBe(0);
      expect(res.stdout).toContain("achlMetrics");
    });
  }
});

describe("N-3 package reuse", () => {
  it("rebuilding an existing digest refreshes its mtime so the draft prune keeps it", () => {
    const dataDir = tempDir();
    const first = buildPackage(dataDir, packageInput());
    const old = new Date(Date.now() - 3 * 86_400_000);
    utimesSync(first.dir, old, old);
    buildPackage(dataDir, packageInput());
    expect(Date.now() - statSync(first.dir).mtimeMs).toBeLessThan(60_000);
  });
});
