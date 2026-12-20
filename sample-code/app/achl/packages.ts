import { createHash } from "node:crypto";
import { existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, renameSync, rmSync, utimesSync, writeFileSync } from "node:fs";
import { join } from "node:path";

// Rust limits (rust-lightweight-agent/src/achl.rs HARD_MAX_*): package 4 MiB, manifest 64 KiB, assignment 256 KiB.
const MAX_PACKAGE_BYTES = 4 * 1024 * 1024;
const MAX_MANIFEST_BYTES = 64 * 1024;
const MAX_ASSIGNMENT_BYTES = 256 * 1024;
const FORBIDDEN_EXTENSIONS = new Set(["exe", "bat", "cmd", "ps1", "sh", "py", "mjs", "js", "dll", "so", "dylib", "com", "vbs"]);

export type CatalogKind = "prompt" | "skill" | "lesson" | "reference";

export interface CatalogEntry {
  id: string;
  kind: CatalogKind;
  path: string;
  bytes: number;
  sha256: string;
  profile?: string;
  language?: string;
  triggers?: string[];
}

export interface PackageManifest {
  schema: 1;
  release: string;
  family: string;
  profile: string;
  image: string;
  policy: string;
  prompt: string;
  skill: string;
  lesson?: string;
  active: string[];
  deferred: string[];
  checks: string[];
  limits: { turns: number; repairs: number; delegates: 0; toolCalls?: number };
}

export interface TaskContract {
  templateId: string;
  family: string;
  language: string;
  constraints: string[];
  outputContract: string;
  requiredChecks: string[];
  sourceHandles: string[];
}

export interface RouteBinding {
  profileId: string;
  provider: string;
  modelId: string;
  reportedRevision: string;
  gatewayDeployment: string;
  proxyUrl: string;
  protocolAdapter: "openai-completions";
  region: string;
  language: string;
  policy: string;
  contextWindow: number;
  maxTokens: number;
  localOnly: boolean;
  routeAvailable?: boolean;
  scopedGrantEnv: "ACHL_GRANT"; // required: Rust skips the grant (launch without key) when omitted
  requiredCapabilities?: string[];
  supportedCapabilities?: string[];
  optionalParams?: Record<string, unknown>;
  providerManagedFields?: string[];
}

export interface PackageItem {
  id: string;
  kind: CatalogKind;
  text: string;
  profile?: string;
  language?: string;
  triggers?: string[];
}

export interface PackageInput {
  release: string;
  family: string;
  profile: string;
  image: string;
  policy: string;
  promptId: string;
  skillId: string;
  lessonId?: string;
  active: string[];
  deferred: string[];
  checks: string[];
  limits: PackageManifest["limits"];
  /** Exactly one skill and the manifest-named lessons (Rust trusted_named_sections rejects other counts). */
  items: PackageItem[];
}

export interface AssignmentInput {
  binding: string;
  expiresAt: number;
  packageDigest: string;
  entries: CatalogEntry[];
  contract: TaskContract;
  route: RouteBinding;
  allowedTools: string[];
  limits: { maxTurns: number; maxRepairs: 0 | 1; maxDelegates: 0; maxToolCalls?: number };
  family: string;
  profile: string;
  image: string;
  policy: string;
}

function sha256Hex(buf: Buffer): string {
  return createHash("sha256").update(buf).digest("hex");
}

function extensionOf(id: string): string {
  const name = id.split(/[\\/]/).pop() ?? id;
  const dot = name.lastIndexOf(".");
  return dot < 0 ? "" : name.slice(dot + 1).toLowerCase();
}

export function buildPackage(dataDir: string, input: PackageInput): { digest: string; dir: string; entries: CatalogEntry[] } {
  if (input.active.some((t) => input.deferred.includes(t))) throw new Error("active and deferred tools overlap");

  const ids = new Set<string>();
  const files = new Map<string, Buffer>();
  const entries: CatalogEntry[] = [];
  for (const item of input.items) {
    if (!item.id.trim() || ids.has(item.id)) throw new Error("invalid or duplicate item id");
    ids.add(item.id);
    if (FORBIDDEN_EXTENSIONS.has(extensionOf(item.id))) throw new Error("forbidden item extension");
    if (item.text.startsWith("#!")) throw new Error("shebang item");
    const buf = Buffer.from(item.text, "utf8");
    const sha256 = sha256Hex(buf);
    const path = `items/${sha256}.md`;
    if (files.has(path)) throw new Error("duplicate item content");
    files.set(path, buf);
    entries.push({
      id: item.id,
      kind: item.kind,
      path,
      bytes: buf.length,
      sha256,
      ...(item.profile === undefined ? {} : { profile: item.profile }),
      ...(item.language === undefined ? {} : { language: item.language }),
      ...(item.triggers === undefined ? {} : { triggers: item.triggers }),
    });
  }

  const manifest: PackageManifest = {
    schema: 1,
    release: input.release,
    family: input.family,
    profile: input.profile,
    image: input.image,
    policy: input.policy,
    prompt: input.promptId,
    skill: input.skillId,
    ...(input.lessonId === undefined ? {} : { lesson: input.lessonId }),
    active: input.active,
    deferred: input.deferred,
    checks: input.checks,
    limits: input.limits,
  };
  const manifestBytes = Buffer.from(JSON.stringify(manifest), "utf8");
  if (manifestBytes.length > MAX_MANIFEST_BYTES) throw new Error("manifest too large");
  const total = [...files.values()].reduce((n, b) => n + b.length, manifestBytes.length);
  if (total > MAX_PACKAGE_BYTES) throw new Error("package too large");

  const digest = sha256Hex(manifestBytes);
  const dir = join(dataDir, "packages", digest);
  const all = new Map<string, Buffer>([["manifest.json", manifestBytes], ...files]);
  if (existsSync(dir)) {
    // Items outside the manifest are not in the digest: a live release dir must match byte-for-byte.
    const have = readdirSync(dir, { recursive: true, withFileTypes: true })
      .filter((e) => e.isFile())
      .map((e) => join(e.parentPath, e.name).slice(dir.length + 1).replaceAll("\\", "/"))
      .sort();
    const want = [...all.keys()].sort();
    if (have.join("\n") !== want.join("\n") || want.some((f) => !readFileSync(join(dir, f)).equals(all.get(f)!))) {
      throw new Error("package dir exists with different content");
    }
    // A reused draft is live again: refresh its mtime so the hourly draft prune (older than a day) cannot remove it mid-study.
    const t = new Date();
    utimesSync(dir, t, t);
    return { digest, dir, entries };
  }
  const parent = join(dataDir, "packages");
  mkdirSync(parent, { recursive: true });
  const tmp = mkdtempSync(join(parent, ".tmp-"));
  try {
    mkdirSync(join(tmp, "items"));
    for (const [path, buf] of all) writeFileSync(join(tmp, path), buf);
    // Windows can refuse the rename for a moment while a scanner holds the fresh files (EPERM/EBUSY): retry briefly.
    for (let i = 0; ; i++) {
      try {
        renameSync(tmp, dir);
        break;
      } catch (e) {
        const code = (e as NodeJS.ErrnoException).code;
        if (i >= 8 || (code !== "EPERM" && code !== "EBUSY")) throw e;
        Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0, 25 * (i + 1));
      }
    }
  } catch (e) {
    rmSync(tmp, { recursive: true, force: true });
    throw e;
  }
  return { digest, dir, entries };
}

export function buildAssignment(input: AssignmentInput): string {
  const record = {
    schema: 1,
    binding: input.binding,
    expiresAt: input.expiresAt,
    image: input.image,
    profile: input.profile,
    policy: input.policy,
    family: input.family,
    packageDigest: input.packageDigest,
    maxPackageBytes: MAX_PACKAGE_BYTES,
    allowedTools: input.allowedTools,
    catalog: input.entries,
    contract: input.contract,
    route: input.route,
    limits: input.limits,
  };
  const text = JSON.stringify(record);
  if (Buffer.byteLength(text, "utf8") > MAX_ASSIGNMENT_BYTES) throw new Error("assignment too large");
  return text;
}
