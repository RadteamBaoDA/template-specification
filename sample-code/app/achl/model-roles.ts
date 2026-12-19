import type { DatabaseSync } from "node:sqlite";
import { ApiError } from "../store.js";
import { SEED_SCOPE } from "./fixtures.js";

export type ModelRole = "editor" | "selector";

export function setRole(db: DatabaseSync, role: ModelRole, providerId: string, scope = SEED_SCOPE): void {
  if (!db.prepare("SELECT 1 FROM providers WHERE id = ?").get(providerId)) throw new ApiError(404, "provider_not_found");
  db.prepare("INSERT INTO achl_model_role(scope, role, provider_id) VALUES (?, ?, ?) ON CONFLICT(scope, role) DO UPDATE SET provider_id = excluded.provider_id").run(scope, role, providerId);
}

export function roleProvider(db: DatabaseSync, role: ModelRole, scope = SEED_SCOPE): string | null {
  const row = db.prepare("SELECT provider_id FROM achl_model_role WHERE scope = ? AND role = ?").get(scope, role) as { provider_id: string } | undefined;
  return row?.provider_id ?? null;
}
