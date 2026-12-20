import type { DatabaseSync } from "node:sqlite";
import express, { Router, type NextFunction, type Request, type RequestHandler, type Response } from "express";
import type { Settings } from "../config.js";
import { ApiError, type ProviderStore } from "../store.js";
import { REASONS, VOTES, recordFeedback, type Reason, type Vote } from "./feedback.js";
import { CONVERSATION_ID, MAX_FILES_PER_RUN, MAX_FILE_BYTES, canDownload, extOf, getFile, readFileBytes, storeUpload } from "./files.js";
import type { UserRunInput } from "./oneshot.js";
import { loadTemplate, loadTemplates, suggest } from "./suggest.js";
import { nowMs } from "./db.js";
import { achlOn } from "./rollout.js";

export interface AchlRouteDeps {
  settings: Settings;
  store: ProviderStore;
  achl: { db: DatabaseSync; start: (input: UserRunInput) => Promise<void> } | null;
}

const USER_STATUSES = ["verified", "incomplete", "failed", "cancelled"] as const;

// UI-02 view model: never claims business or legal correctness from mechanical checks; unknown states read as incomplete.
export function renderUserResult(r: { status: string; findings: string[]; limitations: string[] }): {
  userStatus: (typeof USER_STATUSES)[number];
  findingsCount: number;
  hasLimitations: boolean;
  claimsLegalValidity: false;
} {
  const known = (USER_STATUSES as readonly string[]).includes(r.status);
  return {
    userStatus: known ? (r.status as (typeof USER_STATUSES)[number]) : "incomplete",
    findingsCount: r.findings.length,
    hasLimitations: r.limitations.length > 0,
    claimsLegalValidity: false,
  };
}

/** Raw body of at most 20 MiB for POST /api/achl/files only. An oversized body is the same 422 as any refused upload. */
export function rawUpload(): RequestHandler {
  const parse = express.raw({ limit: MAX_FILE_BYTES, type: () => true });
  return (req: Request, res: Response, next: NextFunction) =>
    parse(req, res, (err?: unknown) => {
      if (err && (err as { type?: string }).type === "entity.too.large") return next(new ApiError(422, "file_too_large"));
      next(err);
    });
}

const str = (v: unknown, max: number): string | null => (typeof v === "string" && v.length > 0 && v.length <= max ? v : null);

function header(req: Request, name: string): string | undefined {
  const v = req.headers[name];
  return typeof v === "string" && v !== "" ? v : undefined;
}

export function achlRouter(deps: AchlRouteDeps): Router {
  const { settings, store } = deps;
  const router = Router();
  // `readable`: existing receipts and outputs stay readable under the emergency switch (only the boot-time absence of ACHL blocks them).
  const need = (readable = false): { db: DatabaseSync; start: (i: UserRunInput) => Promise<void> } => {
    if (!deps.achl || (!readable && !achlOn(deps.achl.db, settings))) throw new ApiError(503, "achl_disabled");
    return deps.achl;
  };

  router.get("/templates", (_req, res) => {
    const { db } = need();
    res.json(loadTemplates(db).map((t) => ({ id: t.id, revision: t.revision, family: t.family, language: t.language, permittedSources: t.permittedSources, outputContract: t.outputContract })));
  });

  router.post("/suggest", (req, res) => {
    const { db } = need();
    const b = (req.body ?? {}) as { message?: unknown; fileTypes?: unknown };
    if (typeof b.message !== "string" || b.message.length > 20_000) throw new ApiError(422, "invalid_message");
    if (!Array.isArray(b.fileTypes) || b.fileTypes.length > 100 || !b.fileTypes.every((t) => typeof t === "string" && t.length <= 20)) throw new ApiError(422, "invalid_fileTypes");
    const templateId = suggest(loadTemplates(db), b.message, b.fileTypes as string[]);
    res.json(templateId === null ? {} : { templateId });
  });

  router.post("/files", (req, res) => {
    const { db } = need();
    const bytes = Buffer.isBuffer(req.body) ? req.body : Buffer.alloc(0);
    let name = header(req, "x-file-name");
    if (name === undefined) throw new ApiError(422, "invalid_name");
    try {
      name = decodeURIComponent(name);
    } catch {
      // the raw header value is used as sent
    }
    const conversationId = header(req, "x-conversation-id");
    if (conversationId !== undefined && !CONVERSATION_ID.test(conversationId)) throw new ApiError(422, "invalid_conversationId");
    const row = storeUpload(db, settings.dataDir, { name, bytes, templateId: header(req, "x-template-id"), conversationId });
    res.status(201).json({ id: row.id, scanStatus: row.scanStatus });
  });

  // Download. Refusals carry a code only, never anything about findings.
  router.get("/files/:id", (req, res) => {
    const { db } = need(true);
    const f = getFile(db, String(req.params.id));
    if (!f || f.expiresAt <= nowMs()) throw new ApiError(404, "not_found");
    // A file belongs to its conversation: the caller names the same one, or the file has none and the caller names none.
    if ((header(req, "x-conversation-id") ?? null) !== f.conversationId) throw new ApiError(404, "not_found");
    if (!canDownload(f, { confirmedPii: req.query.confirmPii === "1" })) {
      if (f.scanStatus === "pending") throw new ApiError(409, "scan_pending");
      if (f.scanStatus === "pii_warn") throw new ApiError(409, "pii_confirmation_required");
      throw new ApiError(403, "scan_blocked");
    }
    let bytes: Buffer;
    try {
      bytes = readFileBytes(settings.dataDir, f);
    } catch {
      throw new ApiError(404, "not_found");
    }
    res.set({ "Content-Type": "application/octet-stream", "Content-Disposition": `attachment; filename="${f.name}"`, "X-Content-Type-Options": "nosniff" });
    res.send(bytes);
  });

  router.post("/runs", (req, res) => {
    const { db, start } = need();
    const b = (req.body ?? {}) as Record<string, unknown>;
    const conversationId = str(b.conversationId, 200);
    const templateId = str(b.templateId, 200);
    const providerId = str(b.providerId, 200);
    if (!conversationId || !CONVERSATION_ID.test(conversationId)) throw new ApiError(422, "invalid_conversationId");
    if (!templateId) throw new ApiError(422, "invalid_templateId");
    if (!providerId) throw new ApiError(422, "invalid_providerId");
    if (b.origin !== undefined && b.origin !== "synthetic_traffic") throw new ApiError(422, "invalid_origin");
    const params = (b.params ?? {}) as Record<string, unknown>;
    if (typeof params !== "object" || params === null || Array.isArray(params) || Object.keys(params).length > 20) throw new ApiError(422, "invalid_params");
    for (const [k, v] of Object.entries(params)) {
      if (!/^[\w.-]{1,40}$/.test(k) || typeof v !== "string" || v.length > 4000) throw new ApiError(422, "invalid_params");
    }
    const fileIds = b.fileIds ?? [];
    if (!Array.isArray(fileIds) || !fileIds.every((i) => typeof i === "string")) throw new ApiError(422, "invalid_fileIds");
    if (fileIds.length > MAX_FILES_PER_RUN) throw new ApiError(422, "too_many_files");
    const template = loadTemplate(db, templateId);
    if (!template) throw new ApiError(422, "invalid_templateId");
    const allowed = new Set(template.permittedSources.map((s) => s.replace(/^\./, "").toLowerCase()));
    for (const id of fileIds as string[]) {
      const f = getFile(db, id);
      if (!f || f.role !== "input" || f.expiresAt <= nowMs() || f.conversationId !== conversationId) throw new ApiError(422, "invalid_fileIds");
      if (!allowed.has(extOf(f.name))) throw new ApiError(422, "file_type_not_permitted");
    }
    // 409 slot_busy comes from the user slot only; learning work never takes it.
    const sessionId = store.reserveSession(providerId, `Verified run: ${template.id}`);
    try {
      store.setAchlRun(sessionId, sessionId);
    } catch (e) {
      store.finish(sessionId, { outcome: "failed", cleanup: "done", errorCode: "start_failed" });
      throw e;
    }
    void start({ sessionId, templateId, params: params as Record<string, string>, fileIds: fileIds as string[], providerId, conversationId, ...(b.origin ? { origin: "synthetic_traffic" as const } : {}) }).catch(() => undefined);
    res.status(202).json({ id: sessionId });
  });

  router.post("/runs/:id/feedback", (req, res) => {
    const { db } = need();
    const b = (req.body ?? {}) as { vote?: unknown; reason?: unknown };
    if (typeof b.vote !== "string" || !VOTES.includes(b.vote)) throw new ApiError(422, "invalid_vote");
    if (b.reason !== undefined && b.reason !== null && (typeof b.reason !== "string" || !REASONS.includes(b.reason))) throw new ApiError(422, "invalid_reason");
    recordFeedback(db, String(req.params.id), b.vote as Vote, (b.reason ?? null) as Reason | null);
    res.status(204).end();
  });

  return router;
}
