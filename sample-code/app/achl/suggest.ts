import type { DatabaseSync } from "node:sqlite";
import { SEED_SCOPE } from "./fixtures.js";
import { LANGUAGES, type Template } from "./templates.js";

const norm = (s: string): string => s.normalize("NFC").toLowerCase();
const extOf = (e: string): string => norm(e).replace(/^\./, "");

// Latest revision of every template (scope `local`).
export function loadTemplates(db: DatabaseSync): Template[] {
  const rows = db.prepare("SELECT id, revision, body FROM achl_template WHERE scope = ? ORDER BY id, revision").all(SEED_SCOPE) as { id: string; revision: number; body: string }[];
  const latest = new Map<string, Template>();
  for (const r of rows) latest.set(r.id, JSON.parse(r.body) as Template);
  return [...latest.values()];
}

export function loadTemplate(db: DatabaseSync, id: string): Template | undefined {
  return loadTemplates(db).find((t) => t.id === id);
}

// Deterministic, no model call: distinct keywords found in the message plus file extensions the template accepts.
// A template wins only with a score strictly above every other one.
export function suggest(templates: Template[], message: string, fileExts: string[]): string | null {
  const text = norm(message);
  const exts = new Set(fileExts.map(extOf));
  let best: { id: string; score: number } | null = null;
  let tie = false;
  for (const t of templates) {
    const words = new Set(LANGUAGES.flatMap((l) => t.keywords[l] ?? []).map(norm));
    let score = [...words].filter((w) => w !== "" && text.includes(w)).length;
    score += t.permittedSources.filter((s) => exts.has(extOf(s))).length;
    if (best === null || score > best.score) {
      best = { id: t.id, score };
      tie = false;
    } else if (score === best.score) tie = true;
  }
  return best !== null && best.score > 0 && !tie ? best.id : null;
}
