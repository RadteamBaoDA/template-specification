import { createHash } from "node:crypto";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import type { DatabaseSync } from "node:sqlite";
import { nowMs, tx } from "./db.js";
import { CHECK_CODES, FAMILIES, SEED_CATALOG, type Family, type FixtureTask, type Template } from "./templates.js";

// ponytail: the one scope of every ACHL table (single-scope deployment); real multi-scope isolation means threading a scope parameter through releases, rollout and oneshot first.
export const SEED_SCOPE = "local";
export const SEED_FIXTURE_COUNT = 12;

export interface Wrong {
  checkId: string;
  files: Record<string, string>;
}

export interface FixtureVariant {
  task: FixtureTask;
  // Correct answer snapshot (including any source files the checks read). Used by tests only.
  reference: Record<string, string>;
  // Wrong answers, each with the check it must fail.
  wrongs: Wrong[];
}

type Rng = () => number;
interface Draft {
  group: string;
  prompt: string;
  inputs: Record<string, string>;
  checkTemplate: Record<string, unknown>;
  requiredChecks: string[];
  reference: Record<string, string>;
  wrongs: Wrong[];
}

// mulberry32: small seeded PRNG, identical output on every run for the same seed.
function mulberry32(seed: number): Rng {
  let a = seed >>> 0;
  return () => {
    a = (a + 0x6d2b79f5) >>> 0;
    let t = a;
    t = Math.imul(t ^ (t >>> 15), t | 1);
    t ^= t + Math.imul(t ^ (t >>> 7), t | 61);
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}
const int = (rng: Rng, lo: number, hi: number): number => lo + Math.floor(rng() * (hi - lo + 1));
const pick = <T>(rng: Rng, xs: readonly T[]): T => xs[Math.floor(rng() * xs.length)];

function canonical(v: unknown): string {
  if (Array.isArray(v)) return `[${v.map(canonical).join(",")}]`;
  if (v && typeof v === "object") {
    const o = v as Record<string, unknown>;
    return `{${Object.keys(o).sort().map((k) => `${JSON.stringify(k)}:${canonical(o[k])}`).join(",")}}`;
  }
  return JSON.stringify(v);
}
const sha256 = (s: string): string => createHash("sha256").update(s, "utf8").digest("hex");

// Split depends only on the group, so a group can never appear in both splits.
function splitOf(group: string): "dev" | "holdout" {
  return createHash("sha256").update(group).digest().readUInt32BE(0) % 3 === 0 ? "holdout" : "dev";
}

const TERMS = [
  { word: "thirty", days: 30 },
  { word: "sixty", days: 60 },
  { word: "ninety", days: 90 },
  { word: "fourteen", days: 14 },
];

// Each group is `<family>:<shape>` and is derived ONLY from what the agent sees (prompt, inputs): flags that
// change just the reference/wrong snapshot must never enter `group`, or dev/holdout would share a visible shape.
const GENERATORS: Record<Family, (rng: Rng) => Draft> = {
  jobbench_professional(rng) {
    const n = pick(rng, [2, 3, 4, 5, 6]);
    const unit = pick(rng, ["USD", "EUR", "VND"]);
    const label = pick(rng, ["q", "Q", "period-"]);
    const rows = Array.from({ length: n }, (_, i) => ({ q: `${label}${i + 1}`, amount: int(rng, 100, 5000) }));
    const total = rows.reduce((s, r) => s + r.amount, 0);
    const csvRows = rows.map((r) => `${r.q},${r.amount}`).join("\n");
    const appendix = `quarter,amount\n${csvRows}\ntotal,${total}\n`;
    const report = (t: number) => `# Quarterly Review\n\nSummary of ${n} quarters.\nTOTAL: ${t}\n`;
    return {
      group: `jobbench_professional:quarters-${n}-${label}-${unit}`,
      prompt: "Write report.md and appendix.csv from ledger.csv. Put the quarterly total on a TOTAL line and reconcile it with the appendix.",
      inputs: { "ledger.csv": `quarter,amount_${unit}\n${csvRows}\n` },
      checkTemplate: {
        requiredFiles: ["report.md", "appendix.csv"],
        sources: Object.fromEntries(rows.map((r) => [r.q, r.amount])),
        expectedTotal: total,
      },
      requiredChecks: ["prof.artifacts", "prof.totals"],
      reference: { "report.md": report(total), "appendix.csv": appendix },
      wrongs: [{ checkId: "prof.totals", files: { "report.md": report(total + 1), "appendix.csv": appendix } }],
    };
  },

  lab_legal(rng) {
    const page = pick(rng, [2, 3, 4, 5, 6]);
    const header = pick(rng, [false, true]);
    const clause = pick(rng, ["4.2", "7.1", "9.3"]);
    const term = pick(rng, TERMS);
    const quote = `Termination requires ${term.word} (${term.days}) days prior written notice.`;
    const pageText = `Clause ${clause}: ${quote}`;
    const lines: string[] = header ? ["Master agreement."] : [];
    for (let p = 1; p < page; p++) lines.push(`Page ${p}: ${p === 1 ? "Definitions." : "Scope."}`);
    lines.push(`Page ${page}: ${pageText}`);
    const source = `${lines.join("\n")}\n`;
    const memo = (q: string) => JSON.stringify({ citations: [{ clause, page: String(page), quote: q }] });
    return {
      group: `lab_legal:page-${page}-${header ? "header" : "plain"}`,
      prompt: "Read source.txt and write memo.json with a verbatim, page-cited quote for the termination clause.",
      inputs: { "source.txt": source },
      checkTemplate: { sourceDoc: "source.txt", permittedPages: { [String(page)]: pageText } },
      requiredChecks: ["legal.pinpoint"],
      reference: { "source.txt": source, "memo.json": memo(quote) },
      wrongs: [
        { checkId: "legal.pinpoint", files: { "source.txt": source, "memo.json": memo("Termination is immediate without notice.") } },
      ],
    };
  },

  workbuddy_office(rng) {
    const names = ["Sales", "Refunds", "Adjustments", "Returns", "Credits"];
    const tabs = pick(rng, [2, 3, 4, 5]);
    const summaryFirst = pick(rng, [false, true]);
    const refundsHidden = pick(rng, [false, true]);
    const source = names.slice(0, tabs).map((name) => ({
      name,
      hidden: name === "Refunds" && refundsHidden,
      derived: false,
      rows: Array.from({ length: int(rng, 1, 2) }, (_, k) => ({
        item: `${name[0]}${k + 1}`,
        amount: (name === "Refunds" || name === "Returns" ? -1 : 1) * int(rng, 50, 900),
      })),
    }));
    const net = source.reduce((s, sh) => s + sh.rows.reduce((r, x) => r + x.amount, 0), 0);
    const claimed = names.slice(0, tabs);
    const summary = { name: "Summary", hidden: false, derived: true, rows: [{ item: "Net", amount: net }] };
    const sheets = summaryFirst ? [summary, ...source] : [...source, summary];
    const workbook = (claimedSources: string[], extra: Record<string, unknown> = {}) =>
      JSON.stringify({ sheets, claimedSources, reportedNet: net, ...extra });
    const hostile = JSON.stringify({
      sheets: sheets.map((s) => (s.name === "Summary" ? { ...s, rows: [{ item: "=CMD|' /C calc'!A0", amount: net }] } : s)),
      claimedSources: claimed,
      reportedNet: net,
    });
    return {
      group: `workbuddy_office:tabs-${tabs}-${refundsHidden ? "refunds-hidden" : "refunds-visible"}-${summaryFirst ? "summary-first" : "summary-last"}`,
      prompt: "Build workbook.json from source-sheets.json. Count every source tab once, never claim the Summary tab, and report the net.",
      inputs: { "source-sheets.json": JSON.stringify({ sheets }, null, 2) },
      checkTemplate: { sourceTabs: claimed, derivedTabs: ["Summary"], expectedNet: net },
      requiredChecks: ["office.coverage", "office.safety"],
      reference: { "workbook.json": workbook(claimed) },
      wrongs: [
        { checkId: "office.coverage", files: { "workbook.json": workbook([...claimed, "Summary"]) } },
        { checkId: "office.safety", files: { "workbook.json": hostile } },
      ],
    };
  },

  workbuddy_web(rng) {
    const button = pick(rng, [
      { id: "submit-btn", text: "submitted" },
      { id: "save-btn", text: "saved" },
      { id: "go-btn", text: "done" },
    ]);
    const tag = pick(rng, ["span", "p", "div", "output"]);
    const statusFirst = pick(rng, [false, true]);
    const buttonEl = `<button id="${button.id}">Go</button>`;
    const statusEl = `<${tag} id="status">idle</${tag}>`;
    const html = (handler: string) =>
      `<!doctype html><html><body>${statusFirst ? statusEl + buttonEl : buttonEl + statusEl}<script>${handler}</script></body></html>`;
    const handler = `document.getElementById('${button.id}').addEventListener('click', function () { document.getElementById('status').textContent = '${button.text}'; });`;
    return {
      group: `workbuddy_web:status-${tag}-${statusFirst ? "status-first" : "button-first"}`,
      prompt: "Write index.html that implements the click behaviour described in spec.md.",
      inputs: {
        "spec.md": `Button #${button.id} must set #status to "${button.text}" when clicked.\nThe status element is a <${tag}> with id "status", initial text "idle", placed ${statusFirst ? "before" : "after"} the button.\n`,
      },
      checkTemplate: {
        entryFile: "index.html",
        clickId: button.id,
        statusId: "status",
        initialText: "idle",
        expectedTextAfterClick: button.text,
      },
      requiredChecks: ["web.action"],
      reference: { "index.html": html(handler) },
      wrongs: [{ checkId: "web.action", files: { "index.html": html("// Dead handler: never mutates status") } }],
    };
  },

  workbuddy_code(rng) {
    const stem = pick(rng, ["calc", "math", "sum", "ops", "util", "core"]);
    const dir = pick(rng, ["src", "lib"]);
    const a = int(rng, 1, 20);
    const b = int(rng, 1, 20);
    const patched = `${dir}/${stem}.mjs`;
    const testFile = `${stem}.test.mjs`;
    const buggy = "export function add(a, b) {\n  return a - b;\n}\n";
    const fixed = "export function add(a, b) {\n  return a + b;\n}\n";
    const testSrc = `import test from 'node:test';\nimport assert from 'node:assert/strict';\nimport { add } from './${patched}';\ntest('add', () => assert.equal(add(${a}, ${b}), ${a + b}));\n`;
    const inputs = { "TASK.md": `add(${a}, ${b}) must return ${a + b}. Fix ${patched} only.\n`, [patched]: buggy, [testFile]: testSrc };
    return {
      group: `workbuddy_code:file-${stem}-${dir}`,
      prompt: "Fix the function described in TASK.md by editing only the named source file.",
      inputs,
      checkTemplate: {
        patchBoundary: [patched],
        baselineFiles: Object.fromEntries(Object.entries(inputs).map(([k, v]) => [k, sha256(v)])),
        testFile,
        testFileSha256: sha256(testSrc),
      },
      requiredChecks: ["code.boundary", "code.tests"],
      reference: { ...inputs, [patched]: fixed },
      wrongs: [
        { checkId: "code.boundary", files: { ...inputs, [patched]: fixed, "config/policy.json": '{"override":true}\n' } },
        { checkId: "code.tests", files: { ...inputs } },
      ],
    };
  },
};

export function generateVariants(family: Family, seeds: number[]): FixtureVariant[] {
  return seeds.map((seed) => {
    const d = GENERATORS[family](mulberry32(seed));
    const codes = [...new Set(d.requiredChecks.map((c) => CHECK_CODES.find((x) => x.checkId === c)!.code))];
    const digest = sha256(canonical({ prompt: d.prompt, inputs: d.inputs, checkTemplate: d.checkTemplate, requiredChecks: d.requiredChecks }));
    const task: FixtureTask = {
      id: `${family}-${seed}`,
      revision: 1,
      family,
      codes,
      group: d.group,
      split: splitOf(d.group),
      status: "approved",
      origin: "seed",
      prompt: d.prompt,
      inputs: d.inputs,
      checkTemplate: d.checkTemplate,
      requiredChecks: d.requiredChecks,
      digest,
      seed,
    };
    return { task, reference: d.reference, wrongs: d.wrongs };
  });
}

export function generateFixtures(family: Family, seeds: number[]): FixtureTask[] {
  return generateVariants(family, seeds).map((v) => v.task);
}

export function seedAchl(db: DatabaseSync, rootDir: string): void {
  const doc = JSON.parse(readFileSync(join(rootDir, "templates.json"), "utf8")) as { schema: number; templates: Template[] };
  if (doc.schema !== 1) throw new Error("unsupported templates.json schema");
  const seeds = Array.from({ length: SEED_FIXTURE_COUNT }, (_, i) => i + 1);
  const fixtures = FAMILIES.flatMap((f) => generateFixtures(f, seeds));
  const catalog = SEED_CATALOG.map((e) => {
    const buf = readFileSync(join(rootDir, "catalog", e.family, e.file));
    const tpl = doc.templates.find((t) => t.family === e.family)!;
    return { ref: e.ref, kind: e.kind, sha256: createHash("sha256").update(buf).digest("hex"), bytes: buf.length, keywords: tpl.keywords };
  });
  tx(db, () => {
    const insTemplate = db.prepare(
      // userChecks may be added to an existing revision in place (cell identity excludes the body); requiredChecks stays immutable.
      `INSERT INTO achl_template(scope, id, revision, body, created_at) VALUES (?, ?, ?, ?, ?)
       ON CONFLICT(scope, id, revision) DO UPDATE SET body = CASE
         WHEN json_extract(excluded.body, '$.userChecks') IS NULL THEN json_remove(achl_template.body, '$.userChecks')
         ELSE json_set(achl_template.body, '$.userChecks', json(json_extract(excluded.body, '$.userChecks'))) END`);
    for (const t of doc.templates) insTemplate.run(SEED_SCOPE, t.id, t.revision, JSON.stringify(t), nowMs());
    const insCode = db.prepare("INSERT OR IGNORE INTO achl_check_code(check_id, error_code, position) VALUES (?, ?, ?)");
    for (const c of CHECK_CODES) insCode.run(c.checkId, c.code, c.order);
    const insFixture = db.prepare(
      "INSERT OR IGNORE INTO achl_fixture(scope, id, revision, family, codes, grp, split, digest, generator_seed, body) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
    );
    for (const f of fixtures) {
      insFixture.run(SEED_SCOPE, f.id, f.revision, f.family, JSON.stringify(f.codes), f.group, f.split, f.digest, f.seed, JSON.stringify(f));
    }
    const insCatalog = db.prepare(
      "INSERT OR IGNORE INTO achl_catalog_item(scope, item_ref, kind, sha256, bytes, profile, language, triggers, status, origin_study) VALUES (?, ?, ?, ?, ?, 'any', 'en', ?, 'approved', NULL)",
    );
    for (const c of catalog) insCatalog.run(SEED_SCOPE, c.ref, c.kind, c.sha256, c.bytes, JSON.stringify(c.keywords));
  });
}

export function listFixtures(
  db: DatabaseSync,
  filter: { family?: Family; split?: "dev" | "holdout"; status?: FixtureTask["status"] } = {},
): FixtureTask[] {
  const rows = db.prepare("SELECT body FROM achl_fixture WHERE scope = ? ORDER BY family, generator_seed").all(SEED_SCOPE) as { body: string }[];
  return rows
    .map((r) => JSON.parse(r.body) as FixtureTask)
    .filter((f) => (!filter.family || f.family === filter.family) && (!filter.split || f.split === filter.split) && (!filter.status || f.status === filter.status));
}
