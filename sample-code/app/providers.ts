import { Router, type NextFunction, type Request, type Response } from "express";
import type { Settings } from "./config.js";
import { ApiError, type ProviderPatch, type ProviderStore } from "./store.js";

// Validation errors name the field only, never the submitted value.
function invalid(field: string): never {
  throw new ApiError(422, `invalid_${field}`);
}

function requireText(value: unknown, field: string): string {
  if (typeof value !== "string" || value.trim().length === 0) invalid(field);
  return value.trim();
}

function requireUrl(value: unknown, settings: Settings): string {
  if (typeof value !== "string") invalid("baseUrl");
  let url: URL;
  try {
    url = new URL(value);
  } catch {
    invalid("baseUrl");
  }
  if (url.username || url.password || url.search || url.hash) invalid("baseUrl");
  const exactAllowed = url.protocol === "https:" && settings.allowedBaseUrls.includes(value);
  const trustedLocal = settings.trustedLocalUrls.includes(value);
  if (!exactAllowed && !trustedLocal) invalid("baseUrl");
  return value;
}

function optionalKey(value: unknown): string | null | undefined {
  if (value === undefined || value === null) return value;
  if (typeof value !== "string" || value.length === 0) invalid("apiKey");
  return value;
}

function asBody(req: Request): Record<string, unknown> {
  const body: unknown = req.body;
  if (typeof body !== "object" || body === null || Array.isArray(body)) invalid("body");
  return body as Record<string, unknown>;
}

export function providerRouter(store: ProviderStore, settings: Settings): Router {
  const router = Router();

  router.get("/", (_req, res) => {
    res.json(store.listPublic());
  });

  router.post("/", (req, res) => {
    const body = asBody(req);
    const created = store.create({
      name: requireText(body.name, "name"),
      baseUrl: requireUrl(body.baseUrl, settings),
      model: requireText(body.model, "model"),
      apiKey: optionalKey(body.apiKey) ?? null,
    });
    res.status(201).json(created);
  });

  router.patch("/:id", (req, res) => {
    const body = asBody(req);
    const patch: ProviderPatch = {};
    if (body.name !== undefined) patch.name = requireText(body.name, "name");
    if (body.model !== undefined) patch.model = requireText(body.model, "model");
    if (body.baseUrl !== undefined) patch.baseUrl = requireUrl(body.baseUrl, settings);
    if ("apiKey" in body) patch.apiKey = optionalKey(body.apiKey);
    res.json(store.update(String(req.params.id), patch));
  });

  router.delete("/:id", (req, res) => {
    store.delete(String(req.params.id));
    res.status(204).end();
  });

  return router;
}

export function errorHandler(err: unknown, _req: Request, res: Response, next: NextFunction): void {
  if (res.headersSent) return next(err);
  if (err instanceof ApiError) {
    res.status(err.status).json({ error: err.code });
    return;
  }
  if (typeof err === "object" && err !== null && (err as { type?: string }).type === "entity.parse.failed") {
    res.status(422).json({ error: "invalid_json" });
    return;
  }
  res.status(500).json({ error: "internal_error" });
}
