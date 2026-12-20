import { createHash } from "node:crypto";
import { mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import type { DatabaseSync } from "node:sqlite";
import type { PackageManifest } from "../../app/achl/packages.js";
import { SEED_SCOPE } from "../../app/achl/fixtures.js";
import { cellKey, createRelease, registerCell, type CellIdentity, type ReleaseDraft, type ReleaseRow } from "../../app/achl/releases.js";

export const sha = (s: string): string => createHash("sha256").update(s, "utf8").digest("hex");
export const itemText = (id: string): string => `text:${id}`;
export const digestOf = (m: unknown): string => sha(JSON.stringify(m));

export function addItem(db: DatabaseSync, id: string, kind: string, status = "approved"): void {
  db.prepare(
    "INSERT OR REPLACE INTO achl_catalog_item(scope, item_ref, kind, sha256, bytes, profile, language, triggers, status, origin_study) VALUES (?, ?, ?, ?, 1, 'any', 'en', '[]', ?, NULL)",
  ).run(SEED_SCOPE, id, kind, sha(itemText(id)), status);
}

export const OFFICE: CellIdentity = { scope: SEED_SCOPE, family: "workbuddy_office", templateRevision: 1, language: "en", profile: "production", image: "img", policy: "p" };
export const OFFICE_CELL = cellKey(OFFICE);
export function registerOffice(db: DatabaseSync): void {
  registerCell(db, OFFICE_CELL, OFFICE);
}

export const itemsOf = (ids: Array<[string, string]>) => ids.map(([id, kind]) => ({ id, kind, sha256: sha(itemText(id)) }));

/** Writes data/packages/<digest>/{manifest.json,items/<sha>.md} for the draft, then createRelease. */
export function create(db: DatabaseSync, dataDir: string, d: ReleaseDraft): ReleaseRow {
  const dir = join(dataDir, "packages", d.digest);
  mkdirSync(join(dir, "items"), { recursive: true });
  writeFileSync(join(dir, "manifest.json"), JSON.stringify(d.manifest));
  for (const i of d.items) writeFileSync(join(dir, "items", `${i.sha256}.md`), itemText(i.id));
  return createRelease(db, d, dataDir);
}

export function mkDraft(manifest: PackageManifest, ids: Array<[string, string]>, cell: string, parent: string | null = null): ReleaseDraft {
  return { digest: digestOf(manifest), parent, cell, manifest, itemIds: ids.map(([id]) => id), items: itemsOf(ids), riskClass: "R1" };
}
