import { createHash, randomUUID } from "node:crypto";
import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import type { DatabaseSync } from "node:sqlite";
import type { Settings } from "../config.js";
import type { EventHub } from "../events.js";
import type { GrantPurpose, GrantStore } from "../proxy.js";
import { STARTUP_MS, TOTAL_MS } from "../runs.js";
import { AmbiguousCreateError, type RunSandbox, type SandboxClient } from "../sandbox.js";
import type { CleanupReason, ProviderStore } from "../store.js";
import { usdFor } from "./budget.js";
import { achlOn } from "./rollout.js";
import { BridgeClient, type AchlMetrics, type BridgeEvent } from "./bridge-client.js";
import { SCAN_STATUSES, evaluate, type CheckerOutput, type CheckerSandbox, type ScanResult, type Verdict } from "./checker.js";
import { DEFAULT_CONTEXT_WINDOW, DEFAULT_MAX_OUTPUT_TOKENS, nowMs, tx } from "./db.js";
import { getFile, readFileBytes, storeOutput, type ScanStatus } from "./files.js";
import { SEED_SCOPE } from "./fixtures.js";
import { acquire, onCancel, queue, release as releaseSlot, SLOT_LEASE_MS } from "./learning-slot.js";
import { roleProvider } from "./model-roles.js";
import {
  buildAssignment,
  buildPackage,
  type CatalogEntry,
  type PackageInput,
  type PackageManifest,
  type RouteBinding,
} from "./packages.js";
import { commitReceipt, EventLedger, type AchlOutcome, type Lease } from "./receipt.js";
import { cellKey, getDeployment, getRelease, routeProfile, seedCellIdentity } from "./releases.js";
import { cohortBucket, recordAssignment, resolveRelease, type Arm } from "./resolve.js";
import type { RouteProfile } from "./routes-policy.js";
import { loadTemplate, loadTemplates } from "./suggest.js";
import { readTar, writeTar } from "./tarpack.js";
import type { FixtureTask, Template } from "./templates.js";

// The bridge client surface the one-shot needs (BridgeClient implements it; tests script it).
export interface Bridge {
  connect(sb: RunSandbox): Promise<void>;
  launch(mode: "achl" | "editor", leaseExpiresAt: number): Promise<void>;
  prompt(id: string, message: string): Promise<void>;
  getState(): Promise<{ achlMetrics?: AchlMetrics; usage: { input: number; output: number } }>;
  snapshot(dir: string): Promise<{ tar: Buffer; sha256: string }>;
  events(): AsyncGenerator<BridgeEvent>;
  abort(): void;
  kill(): void;
  close(): void;
}

export interface OneShotDeps {
  db: DatabaseSync;
  store: ProviderStore;
  hub: EventHub;
  grants: GrantStore;
  sandbox: SandboxClient;
  checker: CheckerSandbox;
  settings: Settings;
  clock?: () => number;
  bridgeFactory?: () => Bridge;
  /** Reconciles a finished session whose cleanup is pending (RunLifecycle.retryCleanup in production). */
  retryCleanup?: (sessionId: string) => Promise<unknown>;
  /** Delay between cleanup retries of an eval or editor run (default 5 s). */
  retryMs?: number;
  startupMs?: number;
  totalMs?: number;
}

/** What a finished run's teardown guaranteed (read by the contract driver). */
export interface TeardownRecord {
  grantRevoked: boolean;
  capacityReservedUntilAbsence: boolean;
  stateArchived: boolean;
  userCompletionBlocked: boolean;
  deleted: boolean;
}

export interface Usage {
  input: number;
  output: number;
  known: boolean;
}
export interface RolloutResult {
  verdicts: { checkId: string; verdict: "pass" | "fail" | "unavailable" }[];
  code: string;
  metrics: AchlMetrics | null;
  usage: Usage;
  deliverables: Record<string, string>; // valid UTF-8 files only, <= 1 MiB total
  omittedDeliverables: number; // files left out because they are not valid UTF-8
  trajectory: string; // [ACTION] / [OBSERVATION] / [ERROR] lines, <= 50 000 chars
  chargeUsd: number | null;
  packageDigest: string; // the package that ran (a draft is hashed by buildPackage)
}

const MAX_DELIVERABLES = 1024 * 1024;
const MAX_TRAJECTORY = 50_000;
const MAX_EDITOR_TEXT = 64 * 1024;
const SECRET_ENV = "/home/agent/.achl-secret/env.json";
// Checks that compare against fixture expected values; a user run has none, so they are not mandatory there (I4).
const VALUE_CHECKS: ReadonlySet<string> = new Set(["prof.totals", "legal.pinpoint", "office.coverage", "web.action", "code.boundary", "code.tests"]);
const NOT_RECOVERABLE = new Set(["OFFICE_HOSTILE"]); // a hostile output is not repaired
export const NAMES_NOT_CHECKED = "names_not_checked"; // the v1 scan does not detect person or place names (D-13)
const sha256 = (s: string | Buffer): string => createHash("sha256").update(s).digest("hex");

interface Halt {
  outcome: "cancelled" | "killed" | "expired";
  code: string;
}
class Fail extends Error {
  constructor(readonly code: string) {
    super(code);
  }
}

class Ctx {
  halt: Halt | null = null;
  readonly controller = new AbortController();
  readonly aborted: Promise<never>;
  readonly sandboxIds: string[] = [];
  createSent = false;
  createAmbiguous = false;
  bridge: Bridge | null = null;
  startup: NodeJS.Timeout | null = null;
  total: NodeJS.Timeout | null = null;
  constructor(readonly runId: string) {
    this.aborted = new Promise<never>((_, rej) => this.controller.signal.addEventListener("abort", () => rej(new Error("aborted")), { once: true }));
    this.aborted.catch(() => undefined);
  }
}

interface PackageData {
  digest: string;
  manifest: PackageManifest;
  files: [string, Buffer][];
  entries: CatalogEntry[];
}

/** The latest route row; contextWindow / maxTokens are the stored limits or the named defaults. */
interface RouteInfo {
  revision: string;
  region: string | null;
  localOnly: boolean;
  contextWindow: number;
  maxTokens: number;
}

interface Plan {
  runId: string;
  origin: "user" | "eval" | "sweep" | "synthetic_traffic";
  template: Template;
  cell: string;
  release: { digest: string; arm: Arm; revision: number };
  /** Re-reads the deployment revision right before launch; false means the release moved. */
  revisionStill?: () => boolean;
  pkg: PackageData;
  provider: { id: string; model: string };
  route: RouteInfo;
  inputs: { path: string; data: Buffer }[]; // relative to /workspace
  message: string;
  requiredChecks: string[];
  checkTemplate: unknown;
  purpose: GrantPurpose;
  studyId?: string;
  session: boolean;
  trace: boolean;
  stage?: (stage: string) => void;
  deliver?: (s: Solved) => Promise<void>;
}

interface Solved {
  outcome: AchlOutcome;
  code: string;
  firstCode: string | null;
  halted: Halt | null;
  verdicts: RolloutResult["verdicts"];
  limitations: string[];
  scan: ScanResult | null;
  files: Map<string, Buffer> | null; // accepted snapshot
  metrics: AchlMetrics | null;
  usage: Usage;
  repairs: number;
  trajectory: string;
  releaseId: string;
  cleanup: { ok: boolean; reason: CleanupReason | null };
}

export interface UserRunInput {
  sessionId: string;
  templateId: string;
  params: Record<string, string>;
  fileIds: string[];
  providerId: string;
  conversationId?: string;
  /** Operator traffic job (scripts/achl-traffic.ts): counted like user traffic, labelled apart. */
  origin?: "synthetic_traffic";
}

function mapSession(s: Pick<Solved, "outcome" | "code">): { outcome: "completed" | "failed" | "cancelled"; errorCode: string | null } {
  switch (s.outcome) {
    case "verified":
    case "incomplete":
      return { outcome: "completed", errorCode: null };
    case "cancelled":
    case "killed":
      return { outcome: "cancelled", errorCode: null };
    default:
      return { outcome: "failed", errorCode: s.code.toLowerCase() };
  }
}

// Fixed line appended to every user-run message that has input files (seed catalog fragments stay untouched, so digests do not change).
const RUN_CONTRACT = "Files under /workspace/in/ are read-only originals. Write every output under /workspace/ outside in/; a changed input goes to /workspace/<same name relative to in/> (this counts as editing that file).";
const UNCHANGED_NOTE = " Unchanged inputs need not be copied."; // only where the check lays inputs in (code.tests_workspace)

export class OneShot {
  private readonly active = new Map<string, Ctx>();
  private readonly stopBeforeStart = new Map<string, "cancelled" | "killed">();
  private slotRun: string | null = null; // run id that holds the learning slot now
  private readonly disposeCancel: () => void; // emergency-switch hook; removed at shutdown so a closed instance is never stopped
  private readonly retryMs: number;
  private readonly clock: () => number;
  private readonly startupMs: number;
  private readonly totalMs: number;

  constructor(private readonly deps: OneShotDeps) {
    this.clock = deps.clock ?? Date.now;
    this.startupMs = deps.startupMs ?? STARTUP_MS;
    this.totalMs = deps.totalMs ?? TOTAL_MS;
    this.retryMs = deps.retryMs ?? 5_000;
    // Emergency switch: stop the run that holds the learning slot.
    this.disposeCancel = onCancel(() => {
      if (this.slotRun) this.stop(this.slotRun, "killed");
    });
  }

  /** Proxy admission for runs that have no session row (eval and editor). */
  isLive(runId: string): boolean {
    return this.active.has(runId);
  }

  private closing = false;

  /** Process shutdown: halts every live run and waits (bounded) for each to release, so the database can close cleanly.
   *  Work that was queued behind the learning slot starts halted or is refused, so nothing outlives the wait. */
  async shutdown(waitMs = 5_000): Promise<void> {
    this.closing = true;
    this.disposeCancel();
    const until = Date.now() + waitMs;
    do {
      for (const id of [...this.active.keys()]) this.stop(id, "killed");
      if (this.active.size === 0) break;
      await new Promise<void>((r) => setTimeout(r, 25));
    } while (Date.now() < until);
  }

  /** Idempotent. Revokes the grant and aborts the agent now; the run's own flow deletes the sandbox, with no upload. */
  stop(runId: string, how: "cancelled" | "killed" = "cancelled"): void {
    const ctx = this.active.get(runId);
    if (!ctx) {
      this.stopBeforeStart.set(runId, how);
      return;
    }
    try {
      this.deps.store.setStatus(runId, "cleaning"); // visible at once, like RunLifecycle.stop; eval and editor runs have no session
      this.deps.hub.notify(runId);
    } catch {
      // no session, or already finished
    }
    this.halt(ctx, { outcome: how, code: how === "killed" ? "KILLED" : "CANCELLED" });
  }

  /**
   * Contract-driver hook: the run's real teardown (halt revokes the grant, then cleanup destroys and confirms absence)
   * inside the learning slot, with no upload. The caller supplies the sandbox (a fake in the contract driver).
   */
  async finalizeForContract(lease: Pick<Lease, "runId">): Promise<TeardownRecord> {
    const { db, grants } = this.deps;
    const bearer = grants.issue(lease.runId, `contract-${lease.runId}`, "contract", "contract", this.clock() + 60_000);
    const ctx = this.newCtx(lease.runId);
    ctx.createSent = true;
    let slotHeld = false;
    const held = (): boolean => db.prepare("SELECT 1 FROM learning_slot WHERE id = 1 AND holder IS NOT NULL").get() !== undefined;
    const cleaned = await this.serial(async () => {
      this.halt(ctx, { outcome: "cancelled", code: "CANCELLED" });
      let ok = (await this.cleanup(ctx)).ok;
      slotHeld = held(); // sampled with the first cleanup result in hand: a failed one must not have freed the slot
      if (!ok) {
        ok = await this.confirmCleanup(ctx); // as runEval/runEditor do
        slotHeld = slotHeld && held();
      }
      return { ok };
    });
    this.release(ctx);
    const archived = db.prepare("SELECT 1 FROM achl_run WHERE scope = ? AND run_id = ? AND snapshot_digests IS NOT NULL").get(SEED_SCOPE, lease.runId) !== undefined;
    return {
      grantRevoked: grants.lookup(bearer) === undefined,
      capacityReservedUntilAbsence: slotHeld,
      stateArchived: archived,
      // ponytail: capacityReservedUntilAbsence / stateArchived / userCompletionBlocked are structural: serial() holds the slot and releases it in finally
      // whatever the cleanup result, no archive writer exists on this path, and cleanup runs
      // after delivery in solve(), so a failed teardown never gates the user's completion.
      userCompletionBlocked: false,
      deleted: cleaned.ok,
    };
  }

  // ---- user run -----------------------------------------------------------------------------------------------

  /** Never rejects. Resolves when the session is terminal. */
  async startUserRun(input: UserRunInput): Promise<void> {
    const runId = input.sessionId;
    const ctx = this.newCtx(runId);
    try {
      await this.userRun(input, ctx);
    } catch {
      this.finishSession(runId, { outcome: "failed", errorCode: "agent_error" }, { ok: ctx.sandboxIds.length === 0 && !ctx.createSent, reason: null });
    } finally {
      this.release(ctx);
    }
  }

  private async userRun(input: UserRunInput, ctx: Ctx): Promise<void> {
    const { db, store, settings } = this.deps;
    const runId = input.sessionId;
    const early = (code: string): void => this.finishSession(runId, { outcome: "failed", errorCode: code }, { ok: true, reason: null });
    if (!achlOn(this.deps.db, settings)) return early("achl_disabled");
    store.setDeadline(runId, this.clock() + this.totalMs);
    const template = loadTemplate(db, input.templateId);
    if (!template) return early("template_not_found");

    const inputs: Plan["inputs"] = [];
    const used = new Set<string>();
    for (const id of input.fileIds) {
      const f = getFile(db, id);
      if (!f || f.role !== "input" || f.expiresAt <= nowMs()) return early("file_unavailable");
      let name = f.name;
      for (let n = 2; used.has(name); n++) name = `${n}-${f.name}`;
      used.add(name);
      try {
        inputs.push({ path: `in/${name}`, data: readFileBytes(settings.dataDir, f) });
      } catch {
        return early("file_unavailable");
      }
    }
    let provider;
    try {
      provider = store.resolve(input.providerId);
    } catch {
      return early("provider_failed");
    }
    const route = this.routeOf(provider.id);
    if (!route) return early("route_not_qualified");
    // The run belongs to the cell of the route it actually uses; a route that was never qualified has no cell (no learning).
    const cell = cellKey(seedCellIdentity(template, { image: settings.achlImage, profile: routeProfile(provider.id, provider.model, route.revision) }));

    // I4: a user run carries no fixture expected values, so checks that need them are not mandatory; they are listed as limitations.
    const skipped = template.requiredChecks.filter((c) => VALUE_CHECKS.has(c));
    const requiredChecks = template.userChecks ?? template.requiredChecks.filter((c) => !VALUE_CHECKS.has(c));

    // FR-REL-06: the deployment revision is re-read right before launch (after provisioning). A release that moved is resolved again once
    // within the startup budget; a second move fails the run without a receipt (infrastructure, not a learning signal).
    let solved: Solved | undefined;
    for (let attempt = 0; attempt < 2; attempt++) {
      const res = resolveRelease(db, cell, runId);
      if ("refused" in res) {
        db.prepare("INSERT INTO achl_gap(scope, cell, reason_code, created_at) VALUES (?, ?, 'NO_AUTHORIZED_RELEASE', ?)").run(SEED_SCOPE, cell, nowMs());
        return early("no_authorized_release");
      }
      let pkg: PackageData;
      try {
        pkg = this.loadPackage(res.digest);
      } catch {
        return early("package_unavailable");
      }
      const message = [
        ...Object.entries(input.params).map(([k, v]) => `${k}: ${v}`),
        ...(inputs.length ? ["Input files:", ...inputs.map((i) => `/workspace/${i.path}`), RUN_CONTRACT + (requiredChecks.includes("code.tests_workspace") ? UNCHANGED_NOTE : "")] : []),
      ].join("\n");
      const rev = res.revision;
      const plan: Plan = {
        runId, origin: input.origin ?? "user", template, cell, release: res, revisionStill: () => this.revisionOf(cell) === rev, pkg, provider, route, inputs, message,
        requiredChecks,
        checkTemplate: { templateId: template.id, family: template.family, outputContract: template.outputContract, permittedSources: template.permittedSources },
        purpose: "run", session: true, trace: false,
        stage: (stage) => this.deps.hub.append(runId, "achl.stage", { stage }),
        deliver: (s) => this.deliverUser(input, s, skipped),
      };
      solved = await this.solve(plan, ctx, attempt === 0);
      if (solved.code !== "RELEASE_MOVED" || attempt === 1) break;
      if (!solved.cleanup.ok) {
        try {
          await plan.deliver?.(solved);
        } catch {
          // the result card is best effort
        }
        break;
      }
      // Sandbox destroyed, grant revoked: drop the aborted attempt's lease and assignment, then resolve again.
      db.prepare("DELETE FROM achl_run WHERE scope = ? AND run_id = ?").run(SEED_SCOPE, runId);
      db.prepare("DELETE FROM achl_assignment WHERE scope = ? AND run_id = ?").run(SEED_SCOPE, runId);
      ctx.sandboxIds.length = 0;
    }
    this.finishSession(runId, mapSession(solved!), solved!.cleanup);
  }

  // Result card data: files with their scan state, authorized findings per check, release id, limitations.
  private async deliverUser(input: UserRunInput, s: Solved, skipped: string[]): Promise<void> {
    const { db, settings, hub } = this.deps;
    const files: { id: string; name: string; scanStatus: string }[] = [];
    if (s.files && !s.halted) {
      let n = 0;
      for (const [path, bytes] of [...s.files].sort(([a], [b]) => (a < b ? -1 : 1))) {
        if (path.startsWith("in/") || n >= 50) continue;
        const sc = scanOf(s.scan, path);
        try {
          const row = storeOutput(db, settings.dataDir, { runId: input.sessionId, conversationId: input.conversationId, name: path.replaceAll("/", "_"), bytes, scanStatus: sc.status, findings: sc.findings, versions: s.scan?.versions ?? null });
          files.push({ id: row.id, name: row.name, scanStatus: row.scanStatus });
          n++;
        } catch {
          // an unstorable output is simply not offered
        }
      }
    }
    const blocked = files.some((f) => f.scanStatus === "secret_blocked" || f.scanStatus === "scan_failed");
    // A blocked or failed scan keeps a verified run from reading as a deliverable success; the checks stay visible next to it.
    const status = s.outcome === "verified" && blocked ? "incomplete" : s.outcome === "killed" ? "cancelled" : s.outcome === "expired" ? "failed" : s.outcome;
    hub.append(input.sessionId, "achl.result", {
      status,
      checks: s.verdicts,
      releaseId: s.releaseId,
      conversationId: input.conversationId ?? null,
      files,
      limitations: [...s.limitations, ...skipped.map((c) => `NOT_CHECKED:${c}`), NAMES_NOT_CHECKED],
    });
  }

  private finishSession(runId: string, r: { outcome: "completed" | "failed" | "cancelled"; errorCode: string | null }, cleanup: { ok: boolean; reason: CleanupReason | null }): void {
    const { store, hub } = this.deps;
    try {
      hub.append(runId, "achl.stage", { stage: "done" });
      store.finish(runId, { outcome: r.outcome, cleanup: cleanup.ok ? "done" : "pending", errorCode: r.errorCode, cleanupReason: cleanup.ok ? null : cleanup.reason });
      hub.notify(runId);
    } catch {
      return; // already finished (startup recovery)
    }
    if (!cleanup.ok) void Promise.resolve(this.deps.retryCleanup?.(runId)).catch(() => undefined);
  }

  // ---- fixture rollout (Task 12) --------------------------------------------------------------------------------

  runFixture(input: {
    fixtureId: string;
    packageDigest?: string;
    packageDraft?: PackageInput;
    profile: RouteProfile;
    origin: "eval" | "sweep";
    studyId?: string;
    guard?: () => void; // runs inside the slot right before the run; a throw cancels it (budget re-check)
  }): Promise<RolloutResult> {
    return this.serial(async () => {
      const { db, store, settings } = this.deps;
      if (!achlOn(db, settings)) throw new Error("achl_disabled");
      const row = db.prepare("SELECT body FROM achl_fixture WHERE scope = ? AND id = ? ORDER BY revision DESC LIMIT 1").get(SEED_SCOPE, input.fixtureId) as { body: string } | undefined;
      if (!row) throw new Error("fixture_not_found");
      const fixture = JSON.parse(row.body) as FixtureTask;
      const template = loadTemplates(db).find((t) => t.family === fixture.family);
      if (!template) throw new Error("template_not_found");
      const cell = cellKey(seedCellIdentity(template, { image: settings.achlImage, profile: input.profile.profileId }));
      let pkg: PackageData;
      if (input.packageDraft) {
        const b = buildPackage(settings.dataDir, input.packageDraft);
        pkg = this.loadPackage(b.digest, b.entries);
      } else if (input.packageDigest) pkg = this.loadPackage(input.packageDigest);
      else throw new Error("package_required");
      const provider = store.resolve(input.profile.provider ?? "");
      const route = this.routeOf(provider.id);
      if (!route) throw new Error("route_not_qualified");
      // The run must be on the route revision (and model) the cell and package are pinned to; the slot wait can outlast a route PUT.
      const pinned = routeProfile(provider.id, provider.model, route.revision);
      if (pinned !== input.profile.profileId || pkg.manifest.profile !== pinned) throw new Error("solver_unpinned");
      const runId = `fx-${randomUUID()}`;
      const ctx = this.newCtx(runId);
      this.slotRun = runId;
      const inputs = Object.entries(fixture.inputs).map(([path, text]) => ({ path, data: Buffer.from(text, "utf8") }));
      const stable = getRelease(db, pkg.digest)?.status === "stable";
      try {
        const s = await this.solve(
          {
            runId, origin: input.origin, template, cell, release: { digest: pkg.digest, arm: stable ? "stable" : "candidate", revision: this.revisionOf(cell) },
            pkg, provider, route, inputs, message: fixture.prompt, requiredChecks: fixture.requiredChecks, checkTemplate: fixture.checkTemplate,
            purpose: "eval", studyId: input.studyId, session: false, trace: true,
          },
          ctx,
        );
        if (!s.cleanup.ok) await this.confirmCleanup(ctx);
        const deliverables: Record<string, string> = {};
        const utf8 = new TextDecoder("utf-8", { fatal: true });
        let omitted = 0;
        let total = 0;
        for (const [path, bytes] of [...(s.files ?? [])].sort(([a], [b]) => (a < b ? -1 : 1))) {
          const original = fixture.inputs[path];
          if (original !== undefined && Buffer.from(original, "utf8").equals(bytes)) continue;
          let text: string;
          try {
            text = utf8.decode(bytes);
          } catch {
            omitted += 1; // binary output: counted, never mangled into text
            continue;
          }
          if (total + bytes.length > MAX_DELIVERABLES) {
            omitted += 1; // over the cap: counted, and smaller later files still fit
            continue;
          }
          total += bytes.length;
          deliverables[path] = text;
        }
        return {
          verdicts: s.verdicts, code: s.code, metrics: s.metrics, usage: s.usage, deliverables, omittedDeliverables: omitted,
          trajectory: s.trajectory.slice(0, MAX_TRAJECTORY), chargeUsd: this.chargeOf(provider.id, route.revision, s.usage), packageDigest: pkg.digest,
        };
      } finally {
        this.slotRun = null;
        this.release(ctx);
      }
    }, input.guard);
  }

  // ---- editor session (Task 12) ---------------------------------------------------------------------------------

  runEditor(input: { studyId: string; contextTar: Buffer; mission: string; guard?: () => void }): Promise<{ tree: Buffer; text: string; chargeUsd: number | null }> {
    return this.serial(async () => {
      const { db, store, settings, grants } = this.deps;
      if (!achlOn(db, settings)) throw new Error("achl_disabled");
      const providerId = roleProvider(db, "editor");
      if (!providerId) throw new Error("editor_role_unset");
      const provider = store.resolve(providerId);
      const route = this.routeOf(provider.id);
      if (!route) throw new Error("route_not_qualified");
      const context = readTar(input.contextTar);
      const runId = `ed-${randomUUID()}`;
      const ctx = this.newCtx(runId);
      this.slotRun = runId;
      const deadline = this.clock() + this.totalMs;
      let text = "";
      let tree: Buffer | null = null;
      let usage: Usage = { input: 0, output: 0, known: false };
      let failure: string | null = null;
      try {
        const live = await this.boot(ctx, {
          provider, purpose: "editor", studyId: input.studyId, routeRevision: route.revision, mode: "editor", deadline, session: false,
          files: (bearer) => [
            { path: SECRET_ENV, data: JSON.stringify({ OPENAI_BASE_URL: settings.proxyPublicUrl, OPENAI_API_KEY: bearer, AGENT_MODEL: provider.model }), mode: 600 },
            ...[...context].map(([p, data]) => ({ path: `/workspace/${p}`, data, mode: 600 })),
          ],
        });
        await this.race(ctx, live.bridge.prompt(`${runId}:editor`, input.mission));
        const end = await this.awaitEnd(ctx, live.it, null, (t) => {
          text = t.slice(0, MAX_EDITOR_TEXT);
        });
        if (end !== "end") throw new Fail("UNKNOWN");
        usage = grants.usage(runId);
        const snap = await this.race(ctx, live.bridge.snapshot("/workspace"));
        tree = writeTar(readTar(snap.tar));
      } catch (e) {
        failure = ctx.halt?.code ?? (e instanceof Fail ? e.code : "UNKNOWN");
      } finally {
        grants.revoke(runId);
        const done = await this.cleanup(ctx);
        if (!done.ok) await this.confirmCleanup(ctx);
        this.slotRun = null;
        this.release(ctx);
      }
      if (failure !== null || tree === null) throw new Error("editor_failed");
      return { tree, text, chargeUsd: this.chargeOf(provider.id, route.revision, usage) };
    }, input.guard);
  }

  // ---- shared core --------------------------------------------------------------------------------------------

  // Eval and editor work: one at a time (FIFO) and holding the learning_slot row. User runs never come here.
  private serial<T>(fn: () => Promise<T>, guard?: () => void): Promise<T> {
    const { db } = this.deps;
    return queue(async () => {
      if (this.closing) throw new Error("shutting_down");
      const holder = `oneshot-${randomUUID()}`;
      if (!acquire(db, holder, SLOT_LEASE_MS)) throw new Error("learning_slot_busy");
      try {
        guard?.();
        return await fn();
      } finally {
        releaseSlot(db, holder);
      }
    }, db);
  }

  // Cleanup of an eval or editor run is retried (same idea as RunLifecycle.retryCleanup): a few tries inside the slot,
  // then unref'd background tries. A run whose sandbox cannot be confirmed gone never silently counts as clean.
  private async confirmCleanup(ctx: Ctx): Promise<boolean> {
    for (let i = 0; i < 3; i++) {
      await new Promise<void>((r) => this.timer(r, this.retryMs));
      if ((await this.cleanup(ctx)).ok) return true;
    }
    const again = (left: number): void => {
      if (left <= 0) return;
      this.timer(() => void this.cleanup(ctx).then((r) => (r.ok ? undefined : again(left - 1)), () => again(left - 1)), this.retryMs);
    };
    again(20);
    return false;
  }

  private newCtx(runId: string): Ctx {
    const ctx = new Ctx(runId);
    this.active.set(runId, ctx);
    const pre = this.closing ? "killed" : this.stopBeforeStart.get(runId);
    if (pre) {
      this.stopBeforeStart.delete(runId);
      this.halt(ctx, { outcome: pre, code: pre === "killed" ? "KILLED" : "CANCELLED" });
    }
    ctx.startup = this.timer(() => this.halt(ctx, { outcome: "expired", code: "TIMEOUT" }), this.startupMs);
    ctx.total = this.timer(() => this.halt(ctx, { outcome: "expired", code: "TIMEOUT" }), this.totalMs);
    return ctx;
  }

  private release(ctx: Ctx): void {
    if (ctx.startup) clearTimeout(ctx.startup);
    if (ctx.total) clearTimeout(ctx.total);
    this.active.delete(ctx.runId);
  }

  private timer(fn: () => void, ms: number): NodeJS.Timeout {
    const t = setTimeout(fn, ms);
    t.unref();
    return t;
  }

  // Access ends now: grant revoked, the agent aborted and killed, in-flight SDK calls abandoned.
  private halt(ctx: Ctx, h: Halt): void {
    if (ctx.halt) return;
    ctx.halt = h;
    this.deps.grants.revoke(ctx.runId);
    ctx.controller.abort();
    try {
      ctx.bridge?.abort();
      ctx.bridge?.kill();
    } catch {
      // not connected
    }
  }

  private race<T>(ctx: Ctx, p: Promise<T>): Promise<T> {
    p.catch(() => undefined);
    return Promise.race([p, ctx.aborted]);
  }

  private revisionOf(cell: string): number {
    return getDeployment(this.deps.db, cell)?.revision ?? 0;
  }

  private routeOf(providerId: string): RouteInfo | null {
    const r = this.deps.db
      .prepare("SELECT route_revision, region, local_only, context_window, max_output_tokens FROM achl_route WHERE scope = ? AND provider_id = ? ORDER BY route_revision DESC LIMIT 1")
      .get(SEED_SCOPE, providerId) as { route_revision: number; region: string | null; local_only: number; context_window: number | null; max_output_tokens: number | null } | undefined;
    if (!r) return null;
    const contextWindow = r.context_window ?? DEFAULT_CONTEXT_WINDOW;
    // A stored window below the default output cap would otherwise ask for more output than the window holds.
    const maxTokens = r.max_output_tokens ?? Math.min(DEFAULT_MAX_OUTPUT_TOKENS, contextWindow - 1);
    return { revision: String(r.route_revision), region: r.region, localOnly: r.local_only === 1, contextWindow, maxTokens };
  }

  private chargeOf(providerId: string, revision: string, u: Usage): number | null {
    return usdFor(this.deps.db, SEED_SCOPE, providerId, Number(revision), u);
  }

  // Package directory -> files to upload and catalog entries (the assignment's trust anchor).
  private loadPackage(digest: string, known?: CatalogEntry[]): PackageData {
    const { db, settings } = this.deps;
    const dir = join(settings.dataDir, "packages", digest);
    const mBytes = readFileSync(join(dir, "manifest.json"));
    if (sha256(mBytes) !== digest) throw new Error("package digest mismatch");
    const manifest = JSON.parse(mBytes.toString("utf8")) as PackageManifest;
    const files: [string, Buffer][] = readdirSync(dir, { recursive: true, withFileTypes: true })
      .filter((e) => e.isFile())
      .map((e): [string, Buffer] => {
        const abs = join(e.parentPath, e.name);
        return [abs.slice(dir.length + 1).replaceAll("\\", "/"), readFileSync(abs)];
      });
    let entries = known;
    if (!entries) {
      const ids = getRelease(db, digest)?.itemIds ?? [manifest.prompt, manifest.skill, ...(manifest.lesson ? [manifest.lesson] : [])];
      const get = db.prepare("SELECT kind, sha256, profile, language, triggers FROM achl_catalog_item WHERE scope = ? AND item_ref = ?");
      entries = ids.map((id): CatalogEntry => {
        const c = get.get(SEED_SCOPE, id) as { kind: CatalogEntry["kind"]; sha256: string; profile: string; language: string | null; triggers: string | null } | undefined;
        if (!c) throw new Error("package item unknown");
        const body = files.find(([p]) => p === `items/${c.sha256}.md`)?.[1];
        if (!body || sha256(body) !== c.sha256) throw new Error("package item missing");
        let triggers: string[] | undefined;
        try {
          const t: unknown = c.triggers ? JSON.parse(c.triggers) : undefined;
          if (Array.isArray(t) && t.every((x) => typeof x === "string")) triggers = t as string[];
        } catch {
          // seed keyword maps are not Rust triggers
        }
        return {
          id, kind: c.kind, path: `items/${c.sha256}.md`, bytes: body.length, sha256: c.sha256,
          ...(c.kind === "lesson" ? { profile: c.profile, ...(c.language ? { language: c.language } : {}), ...(triggers ? { triggers } : {}) } : {}),
        };
      });
    }
    return { digest, manifest, files, entries };
  }

  // sandbox -> grant -> provision -> bridge connect -> launch. Returns the live bridge and its single event iterator.
  private async boot(
    ctx: Ctx,
    s: {
      provider: { id: string; model: string };
      purpose: GrantPurpose;
      studyId?: string;
      routeRevision: string;
      mode: "achl" | "editor";
      deadline: number;
      session: boolean;
      files: (bearer: string) => { path: string; data: string | Buffer; mode: number }[];
      onSandbox?: (id: string) => void;
      beforeLaunch?: () => void;
    },
  ): Promise<{ bridge: Bridge; it: AsyncIterator<BridgeEvent> }> {
    const { store, grants, sandbox } = this.deps;
    ctx.createSent = true;
    if (s.session) store.setCreateRequestedAt(ctx.runId, this.clock());
    let created: { id: string };
    try {
      created = await sandbox.create(ctx.runId, ctx.controller.signal);
    } catch (err) {
      if (err instanceof AmbiguousCreateError) ctx.createAmbiguous = true;
      else if (s.session) store.setCreateRequestedAt(ctx.runId, null); // definitely not created
      throw new Fail("CAPACITY");
    }
    ctx.sandboxIds.push(created.id);
    if (s.session) store.setSandboxId(ctx.runId, created.id);
    s.onSandbox?.(created.id);
    if (ctx.halt) throw new Fail("HALTED");
    const bearer = grants.issue(ctx.runId, created.id, s.provider.id, s.provider.model, s.deadline, { purpose: s.purpose, studyId: s.studyId, achl: { routeRevision: s.routeRevision } });
    let material: RunSandbox;
    try {
      material = await this.race(ctx, sandbox.provisionAchl(created.id, { files: s.files(bearer), signal: ctx.controller.signal }));
    } catch {
      throw new Fail("CAPACITY");
    }
    s.beforeLaunch?.();
    const bridge = (this.deps.bridgeFactory ?? (() => new BridgeClient()))();
    ctx.bridge = bridge;
    try {
      await this.race(ctx, bridge.connect(material));
      await this.race(ctx, bridge.launch(s.mode, Math.floor(s.deadline / 1000)));
    } catch {
      throw new Fail("CAPACITY");
    }
    if (ctx.startup) clearTimeout(ctx.startup);
    ctx.startup = null;
    return { bridge, it: bridge.events()[Symbol.asyncIterator]() };
  }

  // Waits for agent_end. Trace collects [ACTION]/[OBSERVATION]/[ERROR] lines; onText gets the last assistant text.
  private async awaitEnd(ctx: Ctx, it: AsyncIterator<BridgeEvent>, trace: string[] | null, onText?: (t: string) => void, feed?: (e: BridgeEvent) => void): Promise<"end" | "exit" | "error"> {
    for (;;) {
      let r: IteratorResult<BridgeEvent>;
      try {
        r = await this.race(ctx, it.next());
      } catch {
        if (ctx.halt) throw new Fail("HALTED");
        return "error";
      }
      if (r.done) return "exit";
      const ev = r.value;
      feed?.(ev);
      if (ev.kind === "exit") return "exit";
      const e = ev.event as { type: string; [k: string]: any };
      if (trace) traceLine(trace, e);
      if (e.type === "message_end" && e.message?.role === "assistant" && Array.isArray(e.message.content)) {
        onText?.(e.message.content.filter((b: any) => b?.type === "text" && typeof b.text === "string").map((b: any) => b.text).join(""));
      }
      if (e.type === "turn_error") return "error";
      if (e.type === "agent_end") return "end";
    }
  }

  private async readState(ctx: Ctx, bridge: Bridge, runId: string): Promise<{ metrics: AchlMetrics | null; usage: Usage }> {
    let st: Awaited<ReturnType<Bridge["getState"]>> | null = null;
    try {
      st = await this.race(ctx, bridge.getState());
    } catch {
      if (ctx.halt) throw new Fail("HALTED");
    }
    const metered = this.deps.grants.usage(runId);
    const usage: Usage = metered.known ? metered : { input: st?.usage?.input ?? 0, output: st?.usage?.output ?? 0, known: st?.achlMetrics?.usageKnown === true };
    return { metrics: st?.achlMetrics ?? null, usage };
  }

  // Full workspace snapshot -> clean tar (relative safe names, files only, never "./").
  private async snapshot(ctx: Ctx, bridge: Bridge): Promise<{ files: Map<string, Buffer>; tar: Buffer }> {
    const snap = await this.race(ctx, bridge.snapshot("/workspace"));
    const files = readTar(snap.tar);
    return { files, tar: writeTar(files) };
  }

  // OW5 I-1: whatever the agent did under in/ (edits, deletions, extra files) never reaches the checker; the originals are re-staged.
  private restageInputs(plan: Plan, tar: Buffer): Buffer {
    if (!plan.session) return tar; // fixture runs carry root-path inputs; boundary checks must see what the agent added
    const files = readTar(tar);
    for (const k of [...files.keys()]) if (k === "in" || k.startsWith("in/")) files.delete(k);
    for (const i of plan.inputs) if (i.path.startsWith("in/")) files.set(i.path, i.data);
    return writeTar(files);
  }

  private async check(ctx: Ctx, plan: Plan, tar: Buffer): Promise<{ out: CheckerOutput | null; v: Verdict }> {
    let out: CheckerOutput | null = null;
    try {
      out = await this.race(ctx, this.deps.checker.run({ snapshotTar: this.restageInputs(plan, tar), template: plan.checkTemplate, requiredChecks: plan.requiredChecks }, ctx.controller.signal));
    } catch {
      if (ctx.halt) throw new Fail("HALTED");
    }
    return { out, v: evaluate(out ?? { schema: 1, checksVersion: "", results: [], limitations: [], scan: null }, plan.requiredChecks) };
  }

  /** One verified run: assignment, lease row, agent, checks, at most one repair, receipt, cleanup. Never throws. */
  private async solve(plan: Plan, ctx: Ctx, retryable = false): Promise<Solved> {
    const { db, grants } = this.deps;
    const started = this.clock();
    const { runId } = plan;
    const deadline = started + this.totalMs;
    const trace: string[] = [];
    const s: Solved = {
      outcome: "failed", code: "UNKNOWN", firstCode: null, halted: null, verdicts: [], limitations: [], scan: null, files: null,
      metrics: null, usage: { input: 0, output: 0, known: false }, repairs: 0, trajectory: "", releaseId: plan.release.digest,
      cleanup: { ok: true, reason: null },
    };

    // Recorded before dispatch (FR-REL-05), with the lease row the receipt fence reads.
    const bucket = cohortBucket(getDeployment(db, plan.cell)?.cohort_salt ?? "", runId);
    tx(db, () => {
      recordAssignment(db, { runId, cell: plan.cell, digest: plan.release.digest, arm: plan.release.arm, bucket, origin: plan.origin });
      db.prepare("INSERT INTO achl_run(scope, run_id, attempt, generation, epoch, lease_owner, lease_expires_at) VALUES (?, ?, 1, 1, 1, 'oneshot', ?)").run(SEED_SCOPE, runId, deadline);
    });
    const lease: Lease = {
      runId, attempt: 1, allocation: "pending", generation: 1, epoch: 1, policyRev: plan.pkg.manifest.policy, deploymentRev: String(plan.release.revision), templateId: plan.template.id,
    };
    const ledger = new EventLedger(lease);
    let seq = 0;
    const feed = (e: BridgeEvent): void => {
      seq += 1;
      ledger.accept({
        seq, generation: lease.generation, epoch: lease.epoch, policyRev: lease.policyRev, deploymentRev: lease.deploymentRev, allocation: lease.allocation,
        digest: sha256(`${e.kind}:${e.kind === "agent_event" ? e.event.type : "exit"}:${seq}`),
      });
    };

    let failure: string | null = null;
    let v1: { out: CheckerOutput | null; v: Verdict } | null = null;
    let snap1: { files: Map<string, Buffer>; tar: Buffer } | null = null;
    try {
      const m = plan.pkg.manifest;
      const asg = buildAssignment({
        binding: runId, expiresAt: Math.floor(deadline / 1000), packageDigest: plan.pkg.digest, entries: plan.pkg.entries,
        contract: {
          templateId: plan.template.id, family: plan.template.family, language: plan.template.language, constraints: plan.template.constraints,
          outputContract: plan.template.outputContract, requiredChecks: plan.requiredChecks, sourceHandles: plan.inputs.map((i) => i.path),
        },
        route: this.routeBinding(plan, m),
        allowedTools: [...m.active, ...m.deferred],
        limits: { maxTurns: m.limits.turns, maxRepairs: m.limits.repairs >= 1 ? 1 : 0, maxDelegates: 0, ...(m.limits.toolCalls === undefined ? {} : { maxToolCalls: m.limits.toolCalls }) },
        family: m.family, profile: m.profile, image: m.image, policy: m.policy,
      });
      plan.stage?.("provisioning");
      const live = await this.boot(ctx, {
        provider: plan.provider, purpose: plan.purpose, studyId: plan.studyId, routeRevision: plan.route.revision, mode: "achl", deadline, session: plan.session,
        files: (bearer) => [
          ...plan.pkg.files.map(([p, data]) => ({ path: `/achl/package/${p}`, data, mode: 444 })),
          { path: "/achl/assignment.json", data: asg, mode: 444 },
          { path: SECRET_ENV, data: JSON.stringify({ ACHL_GRANT: bearer }), mode: 600 },
          ...plan.inputs.map((i) => ({ path: `/workspace/${i.path}`, data: i.data, mode: 444 })),
        ],
        onSandbox: (id) => {
          lease.allocation = id;
          db.prepare("UPDATE achl_run SET sandbox_ids = ? WHERE scope = ? AND run_id = ? AND attempt = 1").run(JSON.stringify(ctx.sandboxIds), SEED_SCOPE, runId);
          if (plan.session && !ctx.halt) {
            this.deps.store.setStatus(runId, "running");
            this.deps.hub.notify(runId);
          }
        },
        // FR-REL-06: never launch a release that moved while the sandbox was being prepared.
        beforeLaunch: () => {
          if (plan.revisionStill && !plan.revisionStill()) throw new Fail("RELEASE_MOVED");
        },
      });
      const { bridge, it } = live;
      plan.stage?.("agent");
      await this.race(ctx, bridge.prompt(`${runId}:primary`, plan.message));
      const end = await this.awaitEnd(ctx, it, plan.trace ? trace : null, undefined, feed);
      if (end !== "end") throw new Fail(end === "error" ? "PROVIDER_ERROR" : "UNKNOWN");
      const st = await this.readState(ctx, bridge, runId);
      s.metrics = st.metrics;
      s.usage = st.usage;
      snap1 = await this.snapshot(ctx, bridge);

      plan.stage?.("checks");
      v1 = await this.check(ctx, plan, snap1.tar);
      let accepted = { out: v1.out, v: v1.v, files: snap1.files };
      const repairsLeft = m.limits.repairs >= 1 ? 1 : 0;
      if (v1.v.verdict === "fail" && !NOT_RECOVERABLE.has(v1.v.code) && repairsLeft > 0) {
        s.firstCode = v1.v.code;
        try {
          plan.stage?.("repair");
          s.repairs = 1;
          await this.race(ctx, bridge.prompt(`${runId}:repair:1`, `Fix these failed checks and nothing else: ${v1.v.findings.join("; ")}`));
          const end2 = await this.awaitEnd(ctx, it, plan.trace ? trace : null, undefined, feed);
          if (end2 === "end") {
            const st2 = await this.readState(ctx, bridge, runId);
            const snap2 = await this.snapshot(ctx, bridge);
            plan.stage?.("recheck");
            const v2 = await this.check(ctx, plan, snap2.tar); // every mandatory check again
            s.metrics = st2.metrics ?? s.metrics;
            s.usage = st2.usage;
            if (v2.v.verdict === "pass") accepted = { out: v2.out, v: v2.v, files: snap2.files }; // v2 only when it passes everything
          }
        } catch {
          if (ctx.halt) throw new Fail("HALTED");
          // a failed repair leaves v1 as the result
        }
      }
      s.files = accepted.files;
      s.verdicts = verdictsOf(accepted.out, plan.requiredChecks);
      s.limitations = accepted.out?.limitations ?? [];
      s.scan = accepted.out?.scan ?? null;
      if (accepted.v.verdict === "pass") {
        s.outcome = "verified";
        s.code = "OK";
      } else {
        s.outcome = "incomplete";
        s.code = accepted.v.code;
        s.firstCode = s.firstCode ?? (accepted.v.verdict === "fail" ? accepted.v.code : null);
      }
    } catch (e) {
      failure = e instanceof Fail ? e.code : "UNKNOWN";
    }

    if (ctx.halt) {
      s.halted = ctx.halt;
      s.outcome = ctx.halt.outcome;
      s.code = ctx.halt.code;
      s.files = null;
    } else if (failure !== null) {
      s.outcome = "failed";
      s.code = failure === "HALTED" ? "UNKNOWN" : failure;
    }
    if (s.usage.known === false) s.usage = grants.usage(runId);
    s.trajectory = trace.join("\n");

    // RELEASE_MOVED is infrastructure, not a learning signal: no receipt and no outbox row.
    const moved = s.code === "RELEASE_MOVED" && s.halted === null;
    try {
      if (!moved) commitReceipt(db, {
        lease, ledger, outcome: s.outcome, code: s.code, firstCode: s.firstCode, oneshot: true, cell: plan.cell,
        deletionConfirmed: false,
        killedBeforeUpload: s.halted !== null && s.halted.outcome !== "expired",
        projection: s.metrics || s.usage.known ? this.projection(s, started) : undefined,
      });
    } catch {
      // the user result does not depend on the receipt
    }
    const again = moved && retryable;
    try {
      if (!again) await plan.deliver?.(s);
    } catch {
      // delivery problems never block cleanup
    }
    grants.revoke(runId);
    if (plan.session && !again) {
      try {
        this.deps.store.setStatus(runId, "cleaning");
        this.deps.hub.notify(runId);
      } catch {
        // already finished
      }
    }
    s.cleanup = await this.cleanup(ctx);
    return s;
  }

  private projection(s: Solved, started: number): unknown {
    const m = s.metrics;
    return {
      schema: 1,
      turns: m?.turns ?? 0,
      toolCalls: m?.toolCalls ?? 0,
      inputTokens: s.usage.input,
      outputTokens: s.usage.output,
      usageKnown: s.usage.known,
      outcome: s.outcome,
      code: s.code,
      firstCode: s.firstCode,
      invalidCalls: m?.invalidCalls ?? 0,
      repairs: s.repairs,
      durationMs: Math.max(0, this.clock() - started),
    };
  }

  private routeBinding(plan: Plan, m: PackageManifest): RouteBinding {
    return {
      profileId: m.profile, // Rust: route.profile_id == manifest.profile (== cell profile)
      provider: plan.provider.id,
      modelId: plan.provider.model,
      reportedRevision: plan.route.revision,
      gatewayDeployment: "local",
      proxyUrl: this.deps.settings.proxyPublicUrl,
      protocolAdapter: "openai-completions",
      region: plan.route.region ?? "local",
      language: plan.template.language,
      policy: m.policy, // Rust: route.policy == manifest.policy (== ACHL_POLICY)
      contextWindow: plan.route.contextWindow, // achl_route.context_window, else DEFAULT_CONTEXT_WINDOW
      maxTokens: plan.route.maxTokens,
      localOnly: plan.route.localOnly,
      scopedGrantEnv: "ACHL_GRANT",
    };
  }

  // Destroys everything the run created and confirms absence; false keeps the slot until reconciled.
  private async cleanup(ctx: Ctx): Promise<{ ok: boolean; reason: CleanupReason | null }> {
    const { sandbox } = this.deps;
    try {
      ctx.bridge?.close();
    } catch {
      // already closed
    }
    if (!ctx.createSent) return { ok: true, reason: null };
    let found: string[];
    try {
      found = await sandbox.findByRun(ctx.runId);
    } catch {
      return { ok: false, reason: "opensandbox_unreachable" };
    }
    const ids = new Set([...ctx.sandboxIds, ...found]);
    try {
      for (const id of ids) await sandbox.destroy(id);
    } catch {
      return { ok: false, reason: "destroy_unconfirmed" };
    }
    // An unanswered create may still produce a sandbox: nothing found is not proof of absence.
    return ids.size === 0 && ctx.createAmbiguous ? { ok: false, reason: "ambiguous_create_wait" } : { ok: true, reason: null };
  }
}

const VERDICTS = ["pass", "fail", "unavailable"] as const;
function verdictsOf(out: CheckerOutput | null, required: string[]): RolloutResult["verdicts"] {
  return required.map((checkId) => {
    const r = out?.results.filter((x) => x.checkId === checkId);
    const v = r?.length === 1 ? r[0]!.verdict : "unavailable";
    return { checkId, verdict: VERDICTS.includes(v) ? v : "unavailable" };
  });
}

// Per-file scan state: the scanner's own entry for that file; no scan or no entry fails closed.
function scanOf(scan: ScanResult | null, path: string): { status: ScanStatus; findings: unknown } {
  if (!scan) return { status: "scan_failed", findings: null };
  const f = scan.files.find((x) => x.path === path);
  if (f) return { status: ((SCAN_STATUSES as readonly string[]).includes(f.status) ? f.status : "scan_failed") as ScanStatus, findings: f.findings };
  return { status: "scan_failed", findings: null }; // a file the scanner did not list is never clean
}

function traceLine(out: string[], e: { type: string; [k: string]: any }): void {
  const clip = (s: string): string => s.replace(/\s+/g, " ").slice(0, 500);
  if (e.type === "tool_execution_start") out.push(`[ACTION] ${String(e.toolName)} ${clip(JSON.stringify(e.args ?? {}))}`);
  else if (e.type === "tool_execution_end") {
    const text = Array.isArray(e.result?.content) ? e.result.content.map((b: any) => (typeof b?.text === "string" ? b.text : "")).join("") : "";
    out.push(`[${e.isError === true ? "ERROR" : "OBSERVATION"}] ${clip(text)}`);
  } else if (e.type === "turn_error") out.push(`[ERROR] ${clip(String(e.error ?? ""))}`);
}
