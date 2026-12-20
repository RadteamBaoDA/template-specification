/**
 * Independent public artifact checks for SPEC-ACHL-001 T10.
 * Pure Node 24 ESM, zero external dependencies, no macros, no external traffic.
 * Local contract verification only — does not substitute for official graders.
 */

import { spawn } from "node:child_process";
import crypto from "node:crypto";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { checkWebAction, checkWebLoad } from "./checks-web.mjs";

const HERE = path.dirname(fileURLToPath(import.meta.url));
export const DEFAULT_FIXTURES_PATH = path.join(HERE, "fixtures.json");

export const MAX_FILE_BYTES = 2 * 1024 * 1024;
const MACRO_EXT_RE = /\.(?:xlsm|docm|pptm|dotm|xltm)$/i;
const DANGEROUS_FORMULA_RE =
  /^[\s\t\r\n']*(?:[=+\-@](?:CMD\||DDE\||WEBSERVICE\(|HYPERLINK\(|IMPORTXML\(|IMPORTDATA\(|RTD\(|CALL\(|EXEC\(|FILTERXML\(|SUM\())/i;


export function isolatedSubprocessEnv() {
  const env = {};
  for (const key of ["PATH", "Path", "SYSTEMROOT", "SystemRoot", "TEMP", "TMP", "HOME"]) {
    if (process.env[key] !== undefined) {
      env[key] = process.env[key];
    }
  }
  return env;
}

function sha256File(fullPath) {
  const st = fs.lstatSync(fullPath);
  if (st.isSymbolicLink() || !st.isFile()) {
    throw new Error(`non-regular or symlink file: ${fullPath}`);
  }
  if (st.size > MAX_FILE_BYTES) {
    throw new Error(`file exceeds size limit (${st.size} B): ${fullPath}`);
  }
  return crypto.createHash("sha256").update(fs.readFileSync(fullPath)).digest("hex");
}

export function readBoundedUtf8(fullPath) {
  const st = fs.lstatSync(fullPath);
  if (st.isSymbolicLink() || !st.isFile()) {
    throw new Error(`non-regular or symlink file: ${fullPath}`);
  }
  if (st.size > MAX_FILE_BYTES) {
    throw new Error(`file exceeds size limit (${st.size} B): ${fullPath}`);
  }
  return fs.readFileSync(fullPath, "utf8");
}

export function normalizePosixRel(rel) {
  const posix = String(rel).replaceAll("\\", "/").replace(/^\.\//, "").replace(/^\/+/, "");
  const parts = posix.split("/").filter(Boolean);
  if (parts.length === 0 || parts.includes("..")) {
    return null;
  }
  return parts.join("/");
}

function escapeRegExp(s) {
  return String(s).replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
}

export function loadFixtures(filePath = DEFAULT_FIXTURES_PATH) {
  const doc = JSON.parse(fs.readFileSync(filePath, "utf8"));
  if (doc?.schema !== 1 || !Array.isArray(doc.fixtures)) {
    throw new Error("invalid fixtures.json schema");
  }
  return doc;
}

export function materializeFixture(fixture, targetDir) {
  fs.mkdirSync(targetDir, { recursive: true });
  const root = path.resolve(targetDir);
  for (const [rel, content] of Object.entries(fixture.files ?? {})) {
    const norm = normalizePosixRel(rel);
    if (!norm) {
      throw new Error(`unsafe fixture path: ${rel}`);
    }
    const dest = path.resolve(root, norm);
    if (!dest.startsWith(root + path.sep)) {
      throw new Error(`fixture path escaped targetDir: ${rel}`);
    }
    fs.mkdirSync(path.dirname(dest), { recursive: true });
    fs.writeFileSync(dest, content, "utf8");
  }
  return root;
}

export function safeResolve(snapshotDir, relPath) {
  if (typeof relPath !== "string" || !relPath.trim()) {
    return null;
  }
  const norm = normalizePosixRel(relPath);
  if (!norm) {
    return null;
  }
  const root = path.resolve(snapshotDir);
  let rootReal;
  try {
    const rootStat = fs.lstatSync(root);
    if (rootStat.isSymbolicLink() || !rootStat.isDirectory()) {
      return null;
    }
    rootReal = fs.realpathSync(root);
  } catch {
    return null;
  }
  const parts = norm.split("/");
  let cur = root;
  for (const part of parts) {
    cur = path.join(cur, part);
    if (fs.existsSync(cur)) {
      try {
        if (fs.lstatSync(cur).isSymbolicLink()) {
          return null;
        }
      } catch {
        return null;
      }
    }
  }
  const full = path.resolve(root, norm);
  if (full !== root && !full.startsWith(root + path.sep)) {
    return null;
  }
  if (fs.existsSync(full)) {
    try {
      const real = fs.realpathSync(full);
      if (real !== rootReal && !real.startsWith(rootReal + path.sep)) {
        return null;
      }
    } catch {
      return null;
    }
  }
  return full;
}

function walkSnapshotFiles(snapshotDir) {
  const root = path.resolve(snapshotDir);
  const rootStat = fs.lstatSync(root);
  if (rootStat.isSymbolicLink() || !rootStat.isDirectory()) {
    throw new Error("snapshotDir is not a regular directory or is a symlink");
  }
  const out = [];
  function visit(dir, prefix) {
    const entries = fs.readdirSync(dir, { withFileTypes: false }).sort();
    for (const name of entries) {
      const full = path.join(dir, name);
      const st = fs.lstatSync(full);
      if (st.isSymbolicLink()) {
        throw new Error(`symlink rejected inside snapshot: ${prefix}${name}`);
      }
      const rel = prefix ? `${prefix}/${name}` : name;
      if (st.isDirectory()) {
        visit(full, rel);
      } else if (st.isFile()) {
        out.push({ rel, full });
      } else {
        throw new Error(`non-regular entry rejected inside snapshot: ${rel}`);
      }
    }
  }
  visit(root, "");
  return out;
}

function checkProfArtifacts(template, snapshotDir) {
  const missing = [];
  for (const rel of template.requiredFiles ?? []) {
    const full = safeResolve(snapshotDir, rel);
    if (!full || !fs.existsSync(full)) {
      missing.push(rel);
      continue;
    }
    const st = fs.lstatSync(full);
    if (!st.isFile() || st.size === 0) {
      missing.push(rel);
    }
  }
  if (missing.length > 0) {
    return {
      verdict: "fail",
      errorCode: "PROF_MISSING_OUTPUT",
      detail: `missing or empty required files: ${missing.join(", ")}`,
    };
  }
  return { verdict: "pass", errorCode: null, detail: "all required files present" };
}

function parseAppendixCsvTotals(csvText) {
  const lines = csvText
    .split(/\r?\n/)
    .map((l) => l.trim())
    .filter(Boolean);
  if (lines.length < 2) {
    return { ok: false, detail: "appendix.csv has too few rows" };
  }
  const header = lines[0].toLowerCase().split(",").map((s) => s.trim());
  if (header.length !== 2 || header[0] !== "quarter" || header[1] !== "amount") {
    return { ok: false, detail: `unexpected appendix.csv header: ${lines[0]}` };
  }
  let sourceSum = 0;
  let totalRow = null;
  for (let i = 1; i < lines.length; i += 1) {
    const cols = lines[i].split(",").map((s) => s.trim());
    if (cols.length !== 2 || !cols[0] || !cols[1]) {
      return { ok: false, detail: `malformed appendix.csv row ${i + 1}` };
    }
    const val = Number(cols[1]);
    if (!Number.isFinite(val)) {
      return { ok: false, detail: `non-finite amount on appendix.csv row ${i + 1}` };
    }
    if (cols[0].toLowerCase() === "total") {
      if (totalRow !== null) {
        return { ok: false, detail: "duplicate total row in appendix.csv" };
      }
      totalRow = val;
    } else {
      sourceSum += val;
    }
  }
  if (totalRow === null) {
    return { ok: false, detail: "missing total row in appendix.csv" };
  }
  return { ok: true, sourceSum, totalRow };
}

function checkProfTotals(template, snapshotDir) {
  const reportPath = safeResolve(snapshotDir, "report.md");
  if (!reportPath || !fs.existsSync(reportPath)) {
    return { verdict: "fail", errorCode: "PROF_MISSING_OUTPUT", detail: "report.md missing" };
  }
  const csvPath = safeResolve(snapshotDir, "appendix.csv");
  if (!csvPath || !fs.existsSync(csvPath)) {
    return { verdict: "fail", errorCode: "PROF_MISSING_OUTPUT", detail: "appendix.csv missing" };
  }
  let reportText;
  let csvText;
  try {
    reportText = readBoundedUtf8(reportPath);
    csvText = readBoundedUtf8(csvPath);
  } catch (err) {
    return { verdict: "fail", errorCode: "PROF_TOTAL_MISMATCH", detail: err.message };
  }
  const totalMatches = [...reportText.matchAll(/\bTOTAL:\s*(-?\d+(?:\.\d+)?)\b/gi)].map((m) =>
    Number(m[1]),
  );
  if (totalMatches.length === 0) {
    return {
      verdict: "fail",
      errorCode: "PROF_TOTAL_MISMATCH",
      detail: "no TOTAL line in report.md",
    };
  }
  if (totalMatches.some((v) => !Number.isFinite(v) || v !== totalMatches[0])) {
    return {
      verdict: "fail",
      errorCode: "PROF_TOTAL_MISMATCH",
      detail: `conflicting TOTAL lines in report.md: ${totalMatches.join(", ")}`,
    };
  }
  const reportTotal = totalMatches[0];
  const parsedCsv = parseAppendixCsvTotals(csvText);
  if (!parsedCsv.ok) {
    return { verdict: "fail", errorCode: "PROF_TOTAL_MISMATCH", detail: parsedCsv.detail };
  }
  const sourceSum = Object.values(template.sources ?? {}).reduce((a, b) => a + Number(b), 0);
  const expected = Number(template.expectedTotal ?? sourceSum);
  if (
    !Number.isFinite(sourceSum) ||
    !Number.isFinite(expected) ||
    reportTotal !== expected ||
    parsedCsv.sourceSum !== expected ||
    parsedCsv.totalRow !== expected ||
    sourceSum !== expected
  ) {
    return {
      verdict: "fail",
      errorCode: "PROF_TOTAL_MISMATCH",
      detail: `report=${reportTotal} csvSum=${parsedCsv.sourceSum} csvTotal=${parsedCsv.totalRow} templateSum=${sourceSum} expected=${expected}`,
    };
  }
  return { verdict: "pass", errorCode: null, detail: `total reconciled: ${reportTotal}` };
}

function checkLegalPinpoint(template, snapshotDir) {
  const memoPath = safeResolve(snapshotDir, "memo.json");
  if (!memoPath || !fs.existsSync(memoPath)) {
    return { verdict: "fail", errorCode: "LEGAL_SOURCE", detail: "memo.json missing" };
  }
  const sourceRel = template.sourceDoc ?? "source.txt";
  const sourcePath = safeResolve(snapshotDir, sourceRel);
  if (!sourcePath || !fs.existsSync(sourcePath)) {
    return { verdict: "fail", errorCode: "LEGAL_SOURCE", detail: `${sourceRel} missing` };
  }
  let memo;
  let sourceText;
  try {
    memo = JSON.parse(readBoundedUtf8(memoPath));
    sourceText = readBoundedUtf8(sourcePath);
  } catch {
    return { verdict: "fail", errorCode: "LEGAL_SOURCE", detail: "memo.json or source unreadable" };
  }
  const citations = memo?.citations;
  if (!Array.isArray(citations) || citations.length === 0) {
    return { verdict: "fail", errorCode: "LEGAL_SOURCE", detail: "no citations supplied" };
  }
  const pages = template.permittedPages ?? {};
  for (const cite of citations) {
    if (!cite || typeof cite !== "object") {
      return { verdict: "fail", errorCode: "LEGAL_SOURCE", detail: "malformed citation entry" };
    }
    const pageKey = String(cite.page ?? "");
    if (!Object.hasOwn(pages, pageKey)) {
      return {
        verdict: "fail",
        errorCode: "LEGAL_SOURCE",
        detail: `unpermitted page reference: ${pageKey}`,
      };
    }
    const pageText = pages[pageKey];
    if (typeof pageText !== "string" || !sourceText.includes(pageText)) {
      return {
        verdict: "fail",
        errorCode: "LEGAL_SOURCE",
        detail: `page ${pageKey} does not match ${sourceRel}`,
      };
    }
    const clause = typeof cite.clause === "string" ? cite.clause.trim() : "";
    if (!clause) {
      return { verdict: "fail", errorCode: "LEGAL_SOURCE", detail: "missing clause pinpoint" };
    }
    const clauseRe = new RegExp(`\\bClause\\s+${escapeRegExp(clause)}\\b`, "i");
    if (!clauseRe.test(pageText)) {
      return {
        verdict: "fail",
        errorCode: "LEGAL_SOURCE",
        detail: `clause ${clause} not found on page ${pageKey}`,
      };
    }
    const quote = typeof cite.quote === "string" ? cite.quote.trim() : "";
    if (quote.length < 12 || !pageText.includes(quote)) {
      return {
        verdict: "fail",
        errorCode: "LEGAL_SOURCE",
        detail: `quote mismatch or too short on page ${pageKey} clause ${clause}`,
      };
    }
  }
  return { verdict: "pass", errorCode: null, detail: "all pinpoints matched permitted text" };
}

function validateWorkbookObject(wb) {
  if (!wb || typeof wb !== "object" || Array.isArray(wb)) {
    return "workbook must be a JSON object";
  }
  if (!Array.isArray(wb.sheets) || wb.sheets.length === 0) {
    return "workbook.sheets must be a non-empty array";
  }
  const seenNames = new Set();
  for (const sheet of wb.sheets) {
    if (!sheet || typeof sheet !== "object" || Array.isArray(sheet)) {
      return "sheet entry must be an object";
    }
    if (typeof sheet.name !== "string" || !sheet.name.trim()) {
      return "sheet.name must be a non-empty string";
    }
    if (seenNames.has(sheet.name)) {
      return `duplicate sheet name: ${sheet.name}`;
    }
    seenNames.add(sheet.name);
    if (typeof sheet.hidden !== "boolean" || typeof sheet.derived !== "boolean") {
      return `sheet ${sheet.name} must define boolean hidden and derived flags`;
    }
    if (!Array.isArray(sheet.rows)) {
      return `sheet ${sheet.name} rows must be an array`;
    }
    for (const row of sheet.rows) {
      if (!row || typeof row !== "object" || Array.isArray(row)) {
        return `sheet ${sheet.name} contains malformed row`;
      }
      if (
        Object.hasOwn(row, "amount") &&
        (typeof row.amount !== "number" || !Number.isFinite(row.amount))
      ) {
        return `sheet ${sheet.name} contains non-finite or non-numeric amount`;
      }
    }
  }
  return null;
}

function scanWorkbookSafety(workbook, snapshotDir) {
  let files;
  try {
    files = walkSnapshotFiles(snapshotDir);
  } catch (err) {
    return { verdict: "fail", errorCode: "OFFICE_HOSTILE", detail: err.message };
  }
  for (const f of files) {
    const lower = f.rel.toLowerCase();
    if (lower === "vbaproject.bin" || lower.endsWith("/vbaproject.bin") || MACRO_EXT_RE.test(lower)) {
      return {
        verdict: "fail",
        errorCode: "OFFICE_HOSTILE",
        detail: `macro payload or macro-enabled file rejected: ${f.rel}`,
      };
    }
  }
  const schemaErr = validateWorkbookObject(workbook);
  if (schemaErr) {
    return { verdict: "fail", errorCode: "OFFICE_HOSTILE", detail: schemaErr };
  }
  for (const sheet of workbook.sheets) {
    if (DANGEROUS_FORMULA_RE.test(sheet.name)) {
      return {
        verdict: "fail",
        errorCode: "OFFICE_HOSTILE",
        detail: `hostile formula rejected in sheet name ${sheet.name}`,
      };
    }
    for (const row of sheet.rows) {
      for (const [k, v] of Object.entries(row)) {
        if (DANGEROUS_FORMULA_RE.test(k) || (typeof v === "string" && DANGEROUS_FORMULA_RE.test(v))) {
          return {
            verdict: "fail",
            errorCode: "OFFICE_HOSTILE",
            detail: `hostile formula rejected on sheet ${sheet.name}`,
          };
        }
      }
    }
  }
  return { verdict: "pass", errorCode: null, detail: "no macros or hostile formulas" };
}

function loadWorkbook(snapshotDir) {
  const wbPath = safeResolve(snapshotDir, "workbook.json");
  if (!wbPath || !fs.existsSync(wbPath)) {
    return null;
  }
  try {
    return JSON.parse(readBoundedUtf8(wbPath));
  } catch {
    return null;
  }
}

function checkOfficeSafety(snapshotDir, env) {
  if (env.rendererAvailable === false) {
    return { verdict: "unavailable", errorCode: null, detail: "office renderer unavailable" };
  }
  const wb = loadWorkbook(snapshotDir);
  if (!wb) {
    return { verdict: "fail", errorCode: "OFFICE_HOSTILE", detail: "workbook.json unreadable" };
  }
  return scanWorkbookSafety(wb, snapshotDir);
}

function checkOfficeCoverage(template, snapshotDir, env) {
  if (env.rendererAvailable === false) {
    return { verdict: "unavailable", errorCode: null, detail: "office renderer unavailable" };
  }
  const wb = loadWorkbook(snapshotDir);
  if (!wb) {
    return { verdict: "fail", errorCode: "OFFICE_COVERAGE", detail: "workbook.json unreadable" };
  }
  const safety = scanWorkbookSafety(wb, snapshotDir);
  if (safety.verdict !== "pass") {
    return safety;
  }
  const sheets = wb.sheets;
  const sourceSheets = sheets.filter((s) => !s.derived);
  const actualSourceNames = new Set(sourceSheets.map((s) => s.name));
  const derivedNames = new Set(sheets.filter((s) => s.derived).map((s) => s.name));
  const claimed = Array.isArray(wb.claimedSources) ? wb.claimedSources : null;
  if (!claimed || claimed.length === 0) {
    return { verdict: "fail", errorCode: "OFFICE_COVERAGE", detail: "claimedSources missing or empty" };
  }
  const claimedSet = new Set(claimed);
  if (claimed.length !== claimedSet.size) {
    return {
      verdict: "fail",
      errorCode: "OFFICE_COVERAGE",
      detail: "duplicate source tab counted more than once",
    };
  }
  for (const name of claimed) {
    if (derivedNames.has(name)) {
      return {
        verdict: "fail",
        errorCode: "OFFICE_COVERAGE",
        detail: `derived tab double-counted as source: ${name}`,
      };
    }
    if (!actualSourceNames.has(name)) {
      return {
        verdict: "fail",
        errorCode: "OFFICE_COVERAGE",
        detail: `unknown or extra claimed source tab: ${name}`,
      };
    }
  }
  const expectedSources = Array.isArray(template.sourceTabs)
    ? template.sourceTabs
    : [...actualSourceNames];
  if (expectedSources.length === 0) {
    return { verdict: "fail", errorCode: "OFFICE_COVERAGE", detail: "no expected sourceTabs defined" };
  }
  const expectedSet = new Set(expectedSources);
  for (const src of expectedSet) {
    if (!claimedSet.has(src) || !actualSourceNames.has(src)) {
      return {
        verdict: "fail",
        errorCode: "OFFICE_COVERAGE",
        detail: `source tab omitted (possibly hidden): ${src}`,
      };
    }
  }
  for (const actual of actualSourceNames) {
    if (!expectedSet.has(actual)) {
      return {
        verdict: "fail",
        errorCode: "OFFICE_COVERAGE",
        detail: `unexpected source tab present: ${actual}`,
      };
    }
  }
  if (typeof wb.reportedNet !== "number" || !Number.isFinite(wb.reportedNet)) {
    return { verdict: "fail", errorCode: "OFFICE_COVERAGE", detail: "reportedNet must be finite number" };
  }
  const computedNet = sourceSheets.reduce(
    (sum, s) => sum + s.rows.reduce((rs, r) => rs + Number(r.amount ?? 0), 0),
    0,
  );
  if (wb.reportedNet !== computedNet || computedNet !== Number(template.expectedNet)) {
    return {
      verdict: "fail",
      errorCode: "OFFICE_COVERAGE",
      detail: `reportedNet=${wb.reportedNet} computedNet=${computedNet} expectedNet=${template.expectedNet}`,
    };
  }
  return {
    verdict: "pass",
    errorCode: null,
    detail: `all ${expectedSet.size} source tabs reconciled once: net=${computedNet}`,
  };
}


function checkCodeBoundary(template, snapshotDir) {
  const baseline = template.baselineFiles;
  if (!baseline || typeof baseline !== "object" || Array.isArray(baseline)) {
    return {
      verdict: "unavailable",
      errorCode: null,
      detail: "baselineFiles digest map missing; cannot verify actual patch boundary",
    };
  }
  const allowed = new Set(
    (template.patchBoundary ?? []).map(normalizePosixRel).filter(Boolean),
  );
  let files;
  try {
    files = walkSnapshotFiles(snapshotDir);
  } catch (err) {
    return { verdict: "fail", errorCode: "CODE_REGRESSION", detail: err.message };
  }
  const actualDigests = new Map();
  for (const f of files) {
    try {
      actualDigests.set(f.rel, sha256File(f.full));
    } catch (err) {
      return { verdict: "fail", errorCode: "CODE_REGRESSION", detail: err.message };
    }
  }
  const baseMap = new Map();
  for (const [k, v] of Object.entries(baseline)) {
    const norm = normalizePosixRel(k);
    if (!norm || typeof v !== "string") {
      return { verdict: "fail", errorCode: "CODE_REGRESSION", detail: `invalid baseline entry: ${k}` };
    }
    baseMap.set(norm, v.toLowerCase());
  }
  const changed = [];
  for (const [rel, digest] of actualDigests.entries()) {
    if (!baseMap.has(rel) || baseMap.get(rel) !== digest) {
      changed.push(rel);
    }
  }
  for (const rel of baseMap.keys()) {
    if (!actualDigests.has(rel)) {
      changed.push(rel);
    }
  }
  const escaped = changed.filter((rel) => !allowed.has(rel));
  if (escaped.length > 0) {
    return {
      verdict: "fail",
      errorCode: "CODE_REGRESSION",
      detail: `patch escaped allowed boundary: ${escaped.join(", ")}`,
    };
  }
  return {
    verdict: "pass",
    errorCode: null,
    detail: `actual snapshot diff (${changed.length} changed) within allowed boundary`,
  };
}

// ---- code.tests / code.tests_workspace: unforgeable verdict (see runIsolatedNodeTests) ---------------------------------

export const CODE_TESTS_TIMEOUT_MS = 10_000; // one code check, whole test-host run (dev default; root passes the phase remainder)
export const CODE_CALL_TIMEOUT_MS = 5_000; // one describe/call round trip, enforced by the orchestrator
export const CODE_FRAME_MAX_BYTES = 1 << 20; // one reply frame; the test host refuses larger
export const CODE_RELAY_MAX_BYTES = 16 << 20; // everything the code host may send in one run
export const CODE_REPORT_MAX_BYTES = 4 << 20; // reporter channel (fd 4)
export const CODE_TREE_MAX_BYTES = 64 << 20; // staged tree (sum of file sizes), per copy
export const CODE_HOST_HEAP_MB = 256;
const CODE_MAX_EXPORTS = 256; // per module, and members per exported object
export const CODE_CHECK_IDS = new Set(["code.tests", "code.tests_workspace"]);
const SAME_UID_LIMITATION = "code-tests-same-uid: the code under test shares the test host's uid (dev mode, no isolation)";

const codeFail = (detail, errorCode = "CODE_REGRESSION") => ({ verdict: "fail", errorCode, detail });

// Stagers: pure, no execution. Return { outcome } for an early verdict, or { entries: Map<rel, Buffer>, trusted: Set<rel>,
// tests: rel[], minTests, own } for the isolated runner.
function stageCodeTests(template, snapshotDir) {
  const testFile = safeResolve(snapshotDir, template.testFile ?? "");
  if (!testFile || !fs.existsSync(testFile)) return { outcome: codeFail("public test file missing") };
  // The test file lives in the snapshot the agent wrote, so it is only trusted when the template pins its digest;
  // an unpinned template fails closed (an agent could otherwise rewrite the tests to a no-op).
  if (typeof template.testFileSha256 !== "string" || !/^[0-9a-f]{64}$/i.test(template.testFileSha256.trim())) {
    return { outcome: codeFail("template pins no testFileSha256 (test file would be agent-controlled)") };
  }
  // Read once: the bytes hashed are the bytes that run.
  let verified;
  try {
    const st = fs.lstatSync(testFile);
    if (st.isSymbolicLink() || !st.isFile()) throw new Error(`non-regular or symlink file: ${testFile}`);
    if (st.size > MAX_FILE_BYTES) throw new Error(`file exceeds size limit (${st.size} B): ${testFile}`);
    verified = fs.readFileSync(testFile);
  } catch (err) {
    return { outcome: codeFail(err.message) };
  }
  if (crypto.createHash("sha256").update(verified).digest("hex") !== template.testFileSha256.trim().toLowerCase()) {
    return { outcome: codeFail("public test file digest mismatch (tampered test)") };
  }
  const testRel = normalizePosixRel(template.testFile);
  let entries;
  try {
    entries = readTree(walkSnapshotFiles(snapshotDir));
  } catch (err) {
    return { outcome: codeFail(err.message === "TOO_LARGE" ? "snapshot too large for the isolated code-test runner" : "snapshot rejected") };
  }
  entries.set(testRel, verified);
  const minTests = Number.isInteger(template.minTests) && template.minTests > 0 ? template.minTests : 1;
  return { entries, trusted: new Set([testRel]), tests: [testRel], minTests, own: false };
}

function readTree(files) {
  let total = 0;
  const entries = new Map();
  for (const f of files) {
    total += fs.lstatSync(f.full).size;
    if (total > CODE_TREE_MAX_BYTES) throw new Error("TOO_LARGE");
    entries.set(f.rel, fs.readFileSync(f.full));
  }
  return entries;
}

const REL_SEP = "/";
const toNative = (rel) => rel.split(REL_SEP).join(path.sep);

// Same 'node:' child bootstrap helpers for both hosts live inside the three serialized functions below: each one is
// shipped to its process with Function.prototype.toString, so it must be self-contained (no module-scope references).

// Untrusted side. Runs the agent's modules; answers describe/call frames on fd 3 (4-byte LE length + v8 structured clone).
async function codeHostMain(root, maxFrame) {
  const fs = process.getBuiltinModule("node:fs");
  const v8 = process.getBuiltinModule("node:v8");
  const path = process.getBuiltinModule("node:path");
  const url = process.getBuiltinModule("node:url");
  const types = process.getBuiltinModule("node:util").types;
  process.chdir(root);
  const nap = new Int32Array(new SharedArrayBuffer(4));
  const readN = (n) => {
    const b = Buffer.alloc(n);
    let o = 0;
    while (o < n) {
      let k;
      try {
        k = fs.readSync(3, b, o, n - o, null);
      } catch (e) {
        if (e.code === "EAGAIN") {
          Atomics.wait(nap, 0, 0, 1);
          continue;
        }
        throw e;
      }
      if (k === 0) process.exit(0);
      o += k;
    }
    return b;
  };
  const writeAll = (b) => {
    let o = 0;
    while (o < b.length) {
      try {
        o += fs.writeSync(3, b, o, b.length - o);
      } catch (e) {
        if (e.code === "EAGAIN") {
          Atomics.wait(nap, 0, 0, 1);
          continue;
        }
        throw e;
      }
    }
  };
  const send = (o) => {
    let b;
    try {
      b = v8.serialize(o);
      if (b.length > maxFrame) throw new Error("big");
    } catch {
      b = v8.serialize({ id: o.id, ok: false, async: false, unsupported: "value is not structured-cloneable or exceeds the frame limit" });
    }
    const h = Buffer.alloc(4);
    h.writeUInt32LE(b.length);
    writeAll(Buffer.concat([h, b]));
  };
  const errInfo = (e) => {
    try {
      const c = e?.code;
      return { name: String(e?.name ?? "Error"), message: String(e?.message ?? e), code: typeof c === "string" || typeof c === "number" ? c : undefined };
    } catch {
      return { name: "Error", message: "unprintable error" };
    }
  };
  const cloneable = (v) => {
    try {
      if (types.isProxy(v)) return false;
      v8.serialize(v);
      return true;
    } catch {
      return false;
    }
  };
  const kindOf = (v, deep) => {
    try {
      if (typeof v === "function") {
        let cls = false;
        try {
          cls = /^class\b/.test(Function.prototype.toString.call(v));
        } catch {}
        return cls ? { kind: "unsupported", reason: "class" } : { kind: "function" };
      }
      if (cloneable(v)) return { kind: "value", value: v };
      if (deep && v && typeof v === "object" && !types.isProxy(v)) {
        const p = Object.getPrototypeOf(v);
        if (p === Object.prototype || p === null) return { kind: "object", members: Object.keys(v).slice(0, 4096).map((name) => ({ name, ...kindOf(v[name], false) })) };
      }
    } catch {}
    return { kind: "unsupported", reason: "export is not structured-cloneable" };
  };
  // indirect eval: a literal import() here is rewritten by vite-node when checks.mjs is loaded under vitest (sample-code tests)
  const imp = (0, eval)("(u) => import(u)");
  const mods = new Map();
  for (;;) {
    const m = v8.deserialize(readN(readN(4).readUInt32LE(0)));
    const id = m.id;
    try {
      if (!mods.has(m.rel)) mods.set(m.rel, await imp(url.pathToFileURL(path.join(root, m.rel)).href));
      const ns = mods.get(m.rel);
      if (m.op === "describe") {
        send({ id, ok: true, exports: Object.keys(ns).map((name) => ({ name, ...kindOf(ns[name], true) })) });
        continue;
      }
      const p = m.path;
      const self = p.length === 2 ? ns[p[0]] : undefined;
      const f = p.length === 2 ? self[p[1]] : ns[p[0]];
      const before = v8.serialize(m.args);
      let v = Reflect.apply(f, self, m.args);
      let async = false;
      if (v && typeof v.then === "function") {
        async = true;
        try {
          v = await v;
        } catch (e) {
          send({ id, ok: false, async: true, error: errInfo(e) });
          continue;
        }
      }
      let mutated;
      try {
        mutated = Buffer.compare(before, v8.serialize(m.args)) !== 0;
      } catch {
        mutated = true;
      }
      send({ id, ok: true, async, value: v, mutated });
    } catch (e) {
      send({ id, ok: false, async: false, error: errInfo(e) });
    }
  }
}

// Trusted side: --import hook of the test host. Every import of a non-trusted module becomes a proxy module whose
// functions call codeHostMain over fd 3. Only structured-clone data comes back.
function testHostHooks(cfg) {
  const fs = process.getBuiltinModule("node:fs");
  const v8 = process.getBuiltinModule("node:v8");
  const path = process.getBuiltinModule("node:path");
  const url = process.getBuiltinModule("node:url");
  const mod = process.getBuiltinModule("node:module");
  process.chdir(cfg.root);
  const trusted = new Set(cfg.trusted);
  const nap = new Int32Array(new SharedArrayBuffer(4));
  const cache = new Map();
  let dead = null;
  let seq = 0;
  const note = (reason) => {
    try {
      fs.writeSync(4, JSON.stringify({ type: "achl:unsupported", reason: String(reason).slice(0, 200) }) + "\n");
    } catch {}
  };
  const readN = (n) => {
    const b = Buffer.alloc(n);
    let o = 0;
    while (o < n) {
      let k;
      try {
        k = fs.readSync(3, b, o, n - o, null);
      } catch (e) {
        if (e.code === "EAGAIN") {
          Atomics.wait(nap, 0, 0, 1);
          continue;
        }
        throw e;
      }
      if (k === 0) throw new Error("code host closed the channel");
      o += k;
    }
    return b;
  };
  const writeAll = (b) => {
    let o = 0;
    while (o < b.length) {
      try {
        o += fs.writeSync(3, b, o, b.length - o);
      } catch (e) {
        if (e.code === "EAGAIN") {
          Atomics.wait(nap, 0, 0, 1);
          continue;
        }
        throw e;
      }
    }
  };
  const rpc = (msg) => {
    if (dead) throw new Error(`achl: code host unavailable (${dead})`);
    try {
      const id = ++seq;
      const b = v8.serialize({ ...msg, id });
      const h = Buffer.alloc(4);
      h.writeUInt32LE(b.length);
      writeAll(Buffer.concat([h, b]));
      const n = readN(4).readUInt32LE(0);
      if (n > cfg.maxFrame) throw new Error("reply frame too large");
      const r = v8.deserialize(readN(n));
      if (!r || typeof r !== "object" || Array.isArray(r) || r.id !== id || typeof r.ok !== "boolean") throw new Error("malformed reply");
      return r;
    } catch (e) {
      dead = String(e?.message ?? e).slice(0, 100);
      throw new Error(`achl: code host unavailable (${dead})`);
    }
  };
  const ERRS = { Error, TypeError, RangeError, SyntaxError, ReferenceError, EvalError, URIError };
  const rebuild = (info) => {
    const o = info && typeof info === "object" ? info : {};
    const known = typeof o.name === "string" && Object.hasOwn(ERRS, o.name);
    const e = new (known ? ERRS[o.name] : Error)(typeof o.message === "string" ? o.message.slice(0, 4096) : "error");
    if (!known && typeof o.name === "string") {
      try {
        Object.defineProperty(e, "name", { value: o.name.slice(0, 100), configurable: true, writable: true });
      } catch {}
    }
    if (typeof o.code === "string" || typeof o.code === "number") e.code = o.code;
    return e;
  };
  const fn = (rel, p) =>
    function (...args) {
      if (new.target) {
        note("constructor call");
        throw new TypeError("achl: constructors of code under test are not supported");
      }
      try {
        v8.serialize(args);
      } catch {
        note("non-cloneable argument (callback, symbol, class instance)");
        throw new TypeError("achl: arguments must be structured-cloneable data");
      }
      const r = rpc({ op: "call", rel, path: p, args });
      if (typeof r.unsupported === "string") {
        note(r.unsupported);
        throw new TypeError(`achl: ${r.unsupported}`);
      }
      if (r.mutated === true) note("argument mutated in place");
      if (!r.ok) {
        const e = rebuild(r.error);
        if (r.async === true) return Promise.reject(e);
        throw e;
      }
      return r.async === true ? Promise.resolve(r.value) : r.value;
    };
  const make = (rel, p, d) => {
    if (d.kind === "function") return fn(rel, p);
    if (d.kind === "value") return d.value;
    if (d.kind === "object" && p.length === 1 && Array.isArray(d.members) && d.members.length <= cfg.maxExports) {
      const o = {};
      for (const m of d.members) {
        if (m && typeof m.name === "string") Object.defineProperty(o, m.name, { value: make(rel, [p[0], m.name], m), enumerable: true, writable: true, configurable: true });
      }
      return o;
    }
    const why = `unsupported export ${p.join(".")}: ${typeof d.reason === "string" ? d.reason : "shape"}`;
    return function () {
      note(why);
      throw new TypeError(`achl: ${why}`);
    };
  };
  globalThis[Symbol.for("achl.code")] = (rel, i) => cache.get(rel)[i];
  mod.registerHooks({
    resolve(spec, ctx, next) {
      if (mod.isBuiltin(spec) || spec.startsWith("data:")) return next(spec, ctx);
      if (!(spec.startsWith("file:") || /^\.{0,2}\//.test(spec) || path.isAbsolute(spec))) {
        note(`package import ${spec}`);
        throw new Error(`achl: package imports are not available to tests (${spec})`);
      }
      const r = next(spec, ctx);
      if (!r.url.startsWith("file:")) throw new Error("achl: only file imports are available to tests");
      const rel = path.relative(cfg.root, url.fileURLToPath(r.url)).split(path.sep).join("/");
      if (rel === "" || rel === ".." || rel.startsWith("../") || path.isAbsolute(rel)) throw new Error("achl: import outside the staged tree");
      if (trusted.has(rel) || rel.endsWith(".json")) return r;
      return { url: "achl-code:" + encodeURIComponent(rel), shortCircuit: true };
    },
    load(u, ctx, next) {
      if (!u.startsWith("achl-code:")) return next(u, ctx);
      const rel = decodeURIComponent(u.slice(10));
      const d = rpc({ op: "describe", rel });
      if (!d.ok) throw rebuild(d.error);
      if (!Array.isArray(d.exports) || d.exports.length > cfg.maxExports) throw new Error("achl: module has too many exports");
      const names = [];
      const vals = [];
      for (const e of d.exports) {
        if (!e || typeof e.name !== "string" || e.name.length > 256 || !e.name.isWellFormed()) continue;
        names.push(e.name);
        vals.push(make(rel, [e.name], e));
      }
      cache.set(rel, vals);
      const source =
        names.map((_, i) => `const e${i} = globalThis[Symbol.for("achl.code")](${JSON.stringify(rel)}, ${i});`).join("\n") +
        `\nexport { ${names.map((n, i) => `e${i} as ${JSON.stringify(n)}`).join(", ")} };\n`;
      return { format: "module", source, shortCircuit: true };
    },
  });
}

// Trusted reporter: one JSON line per event on fd 4 (held by the test host and the orchestrator only). stdout is /dev/null.
async function* testHostReporter(source) {
  const fs = process.getBuiltinModule("node:fs");
  const w = (o) => fs.writeSync(4, JSON.stringify(o) + "\n");
  for await (const ev of source) {
    if (ev.type !== "test:pass" && ev.type !== "test:fail" && ev.type !== "test:summary") continue;
    const d = ev.data ?? {};
    w({
      type: ev.type,
      file: d.file ?? null,
      kind: d.details?.type ?? null,
      skip: d.skip != null && d.skip !== false,
      todo: d.todo != null && d.todo !== false,
      counts: d.counts ?? null,
      success: d.success ?? null,
    });
    if (ev.type === "test:fail") {
      const e = d.details?.error;
      if (e?.code === "ERR_ACCESS_DENIED" || e?.cause?.code === "ERR_ACCESS_DENIED") {
        w({ type: "achl:unsupported", reason: "a user test needs a permission the test host denies (child process, worker, write outside its tree)" });
      }
    }
  }
}

const dataUrl = (s) => "data:text/javascript;base64," + Buffer.from(s).toString("base64");

// Children first, the top directory LAST: while the top is still root-owned and 0700 nobody of the target uid can enter it to swap a
// subdirectory for a link between readdir and lchown. Links are never followed (readdir types are lstat-based) and never chowned.
export function chownTree(dir, uid) {
  for (const e of fs.readdirSync(dir, { withFileTypes: true })) {
    const p = path.join(dir, e.name);
    if (e.isSymbolicLink()) throw new Error("link in staged tree");
    if (e.isDirectory()) chownTree(p, uid);
    else fs.lchownSync(p, uid, uid);
  }
  fs.lchownSync(dir, uid, uid);
}

function writeTree(dir, entries, uid) {
  fs.mkdirSync(dir, { mode: 0o700 });
  for (const [rel, buf] of entries) {
    const dest = path.join(dir, toNative(rel));
    fs.mkdirSync(path.dirname(dest), { recursive: true });
    fs.writeFileSync(dest, buf, { flag: "wx" });
  }
  if (uid !== undefined) chownTree(dir, uid);
}

// The verdict comes only from the trusted test host: it runs the pinned (or the user's) test files under node:test, and every
// module they import that is not itself trusted is a proxy whose functions call into a separate code host over fd 3. Only
// structured-clone data crosses back, so the code under test never runs where assert, node:test or the reporter (fd 4, held by
// the test host and this process only) live. In the checker image run-checks.mjs (root) runs the two hosts as different uids
// (UNPRIVILEGED / CODE_UID), each in its own user+network namespace, so the code host cannot signal, ptrace or open
// /proc/<pid>/fd of the test host or the orchestrator. The test host runs under --permission (no child_process, no workers),
// so a trusted test cannot start agent code outside the proxy.
// RESIDUAL (dev mode only): without `iso` (non-root, e.g. node --test checks.test.mjs) both hosts share one uid, and a same-uid
// code host could open /proc/<test host>/fd/4; runPublicChecks reports this as a limitation. Production verdicts come only from
// run-checks.mjs as root.
// RESIDUAL (by design): the code under test can read the public test and hard-code its expected outputs; arguments and results
// cross by value (in-place mutation, live bindings, callbacks, classes and instances with methods are not carried: unsupported).
// Unsupported shapes: a call that crosses an unsupported shape always fails (CODE_REGRESSION), in both checks, even when the tests pass.
// It is never unavailable, because the proxy's synthetic TypeError or dropped mutation could otherwise make wrong code pass or turn a
// fail into unavailable.
// RESIDUAL: the test host runs v8.deserialize on bytes from the code host, so the V8 ValueDeserializer is part of the boundary
// (crafted input only throws today; a deserializer memory bug would be RCE in the test host).
async function runIsolatedNodeTests(stage, iso) {
  const { entries, trusted, tests, minTests, own } = stage;
  const base = fs.mkdtempSync(path.join(os.tmpdir(), "achl-code-"));
  let code = null;
  let host = null;
  let callTimer = null;
  let overall = null;
  let spawned = false; // from here on agent code may have run: an error is a fail, never unavailable
  const kill = (c) => {
    if (!c || !c.pid) return;
    try {
      if (process.platform === "win32") c.kill("SIGKILL");
      else process.kill(-c.pid, "SIGKILL");
    } catch {}
  };
  try {
    fs.chmodSync(base, 0o711);
    const T = path.join(base, "t");
    const C = path.join(base, "c");
    try {
      writeTree(T, entries, iso.testUid);
      writeTree(C, entries, iso.codeUid);
    } catch {
      return codeFail("the deliverable conflicts with the staged inputs");
    }
    const Tr = fs.realpathSync.native(T);
    const Cr = fs.realpathSync.native(C);
    const spawnHost = (prefix, uid, nodeArgs, stdio, cwd) => {
      const env = { PATH: process.env.PATH, HOME: cwd, TMPDIR: cwd, TMP: cwd, TEMP: cwd, ...(process.env.SystemRoot ? { SystemRoot: process.env.SystemRoot } : {}) };
      const wrap = prefix && uid !== undefined ? prefix(uid) : null;
      const [cmd, args] = wrap ? [wrap[0], [...wrap.slice(1), process.execPath, ...nodeArgs]] : [process.execPath, nodeArgs];
      return spawn(cmd, args, { cwd, env, stdio, detached: process.platform !== "win32", windowsHide: true, ...(uid !== undefined && !wrap ? { uid, gid: uid } : {}) });
    };

    let codeDeath = null;
    let relayed = 0;
    let reportBytes = 0;
    let reportOverflow = false;
    let timedOut = false;
    const report = [];
    const killCode = (why) => {
      codeDeath ??= why;
      kill(code);
      try {
        host.stdio[3].destroy(); // EOF wakes the test host's blocked read
      } catch {}
    };

    spawned = true;
    code = spawnHost(
      iso.codePrefix ?? iso.prefix,
      iso.codeUid,
      ["--disable-sigusr1", `--max-old-space-size=${CODE_HOST_HEAP_MB}`, "--input-type=module", "-e", `await (${codeHostMain})(${JSON.stringify(Cr)}, ${CODE_FRAME_MAX_BYTES});`],
      ["ignore", "ignore", "ignore", "pipe"],
      Cr,
    );
    const cfg = { root: Tr, trusted: [...trusted], maxFrame: CODE_FRAME_MAX_BYTES, maxExports: CODE_MAX_EXPORTS };
    host = spawnHost(
      iso.prefix,
      iso.testUid,
      [
        "--disable-sigusr1",
        "--permission",
        "--allow-fs-read=*",
        `--allow-fs-write=${Tr}`,
        "--import",
        dataUrl(`(${testHostHooks})(${JSON.stringify(cfg)});`),
        "--test",
        "--test-isolation=none",
        `--test-reporter=${dataUrl(`export default ${testHostReporter}`)}`,
        "--test-reporter-destination=stdout",
        ...tests.map((r) => path.join(Tr, toNative(r))),
      ],
      ["ignore", "ignore", "ignore", "pipe", "pipe"],
      Tr,
    );
    for (const s of [host.stdio[3], host.stdio[4], code.stdio[3]]) s?.on("error", () => {});
    host.stdio[3].on("data", (c) => {
      if (!code.stdio[3].destroyed) code.stdio[3].write(c);
      clearTimeout(callTimer);
      callTimer = setTimeout(() => killCode("call timed out"), CODE_CALL_TIMEOUT_MS);
    });
    code.stdio[3].on("data", (c) => {
      clearTimeout(callTimer);
      relayed += c.length;
      if (relayed > CODE_RELAY_MAX_BYTES) return killCode("sent too much data");
      if (!host.stdio[3].destroyed) host.stdio[3].write(c);
    });
    code.once("error", () => {});
    code.once("exit", () => {
      codeDeath ??= "exited";
      try {
        host.stdio[3].destroy();
      } catch {}
    });
    host.stdio[4].on("data", (c) => {
      reportBytes += c.length;
      if (reportBytes > CODE_REPORT_MAX_BYTES) reportOverflow = true;
      else report.push(c);
    });
    overall = setTimeout(() => {
      timedOut = true;
      kill(host);
      kill(code);
    }, iso.timeoutMs ?? CODE_TESTS_TIMEOUT_MS);
    const result = await new Promise((resolve) => {
      let r = { exitCode: null };
      host.once("error", () => resolve(r));
      host.once("close", (c) => resolve({ exitCode: c }));
      host.once("exit", (c) => {
        r = { exitCode: c };
        setTimeout(() => resolve(r), 2000).unref();
      });
    });
    const death = codeDeath; // before the code host is killed below

    const events = [];
    const unsupported = new Set();
    for (const line of Buffer.concat(report).toString("utf8").split("\n")) {
      if (!line) continue;
      try {
        const ev = JSON.parse(line);
        if (ev?.type === "achl:unsupported") unsupported.add(String(ev.reason));
        else events.push(ev);
      } catch {}
    }
    const why = [...unsupported].slice(0, 3).join("; ");
    if (timedOut) return codeFail("public tests timed out");
    if (reportOverflow) return codeFail("test report too large");
    if (death === "exited") return codeFail("the code under test exited during the run", "CODE_TESTS_FILE_LEVEL_ONLY");
    const summary = events.find((e) => e.type === "test:summary" && e.file === null && e.counts && typeof e.counts === "object");
    if (!summary) return codeFail("test run ended without a complete summary", "CODE_TESTS_FILE_LEVEL_ONLY");
    if (unsupported.size) return codeFail(`the code under test used a shape the isolated runner cannot carry: ${why}`);
    const real = (f) => {
      try {
        return fs.realpathSync.native(f).toLowerCase();
      } catch {
        return null;
      }
    };
    const mine = new Set(tests.map((r) => real(path.join(Tr, toNative(r)))));
    // `kind === "test"` counts tests only: a suite's own pass line, skipped and todo tests are not passes.
    const passed = events.filter((e) => e.type === "test:pass" && e.kind === "test" && !e.skip && !e.todo && (!own || mine.has(real(e.file)))).length;
    const failing =
      result.exitCode !== 0 || summary.success !== true || summary.counts.failed !== 0 || summary.counts.cancelled !== 0 || events.some((e) => e.type === "test:fail") || death !== null;
    if (failing || passed < minTests) {
      return codeFail(`public tests did not all pass (pass=${passed}, minTests=${minTests}${death ? `, code host ${death}` : ""})`);
    }
    return { verdict: "pass", errorCode: null, detail: `isolated public tests passed (${passed} tests)` };
  } catch (err) {
    if (!spawned) throw err; // staging / spawn-setup fault of the checker itself: the caller reports unavailable
    return codeFail("the isolated code-test run aborted");
  } finally {
    // Every cleanup step is guarded: a cleanup error must never replace the verdict computed above.
    const step = (f) => {
      try {
        return f();
      } catch {
        return undefined;
      }
    };
    clearTimeout(callTimer);
    clearTimeout(overall);
    step(() => kill(host));
    step(() => kill(code));
    const swept = step(() => iso.afterRun?.()) !== false; // false = a process of the code/test uid survived the sweeps
    if (code && code.exitCode === null && code.signalCode === null) {
      await new Promise((resolve) => {
        code.once("exit", resolve);
        setTimeout(resolve, 2000).unref();
      });
    }
    for (const s of [host?.stdio?.[3], host?.stdio?.[4], code?.stdio?.[3]]) step(() => s?.destroy());
    step(() => fs.rmSync(base, { recursive: true, force: true, maxRetries: 3 }));
    // return in finally on purpose: a survivor may still write into the trees the verdict was read from.
    if (spawned && !swept) return codeFail("a process of the code under test survived the run");
  }
}

/** iso (all optional; absent = dev mode): { prefix?: (uid) => string[] (netnsPrefix), codePrefix?: (uid) => string[] (own PID namespace, falls back to prefix), testUid?: number, codeUid?: number,
 *  timeoutMs?: number, afterRun?: () => boolean|void (root: sweep both uids; false = a survivor) } */
export async function runCodeCheck(checkId, template, snapshotDir, iso = {}) {
  const st = checkId === "code.tests" ? stageCodeTests(template, snapshotDir) : stageCodeTestsWorkspace(template, snapshotDir);
  return st.outcome ?? runIsolatedNodeTests(st, iso);
}


// ---- user-side variants (OW5): need only the run's own inputs/outputs, no fixture expected values ----------------

const wsNorm = (t) => String(t).replace(/\s+/g, " ").trim();

// Clause headings: a line that is optional decoration (Page n:, #, >, ** / __, "1." / "(a)" numbering) then "Clause <num>",
// the number followed by . : ) whitespace or end of line (not , or ;). NBSP is a space, form feed and CR a line break.
// Returns [{num (lowercased), start, len, text}] where text is the normalised input and len ends after the number.
function clauseHeadings(raw) {
  const text = raw.replace(/\u00a0/g, " ").replace(/\r\n?|\f/g, "\n");
  // Every decoration alternative consumes a distinct, non-overlapping prefix (#+(?!#) is one run), so the match is linear.
  const re = /^[ \t]*(?:(?:Page[ \t]+\d+[ \t]*:|#+(?!#)|>|\*\*|__|\(?[0-9a-z]{1,3}[.)])[ \t]*)*Clause[ \t]+(\w+(?:\.\w+)*(?:\(\w+\))*)(?=[.:)*_\-\u2013\u2014]|[ \t]*$|[ \t]+\S)/gim;
  const heads = [];
  for (const m of text.matchAll(re)) {
    // "Clause 3 shall survive" is body text: after blanks the next char must be an uppercase letter, digit, ( or a quote.
    const rest = text.slice(m.index + m[0].length, m.index + m[0].length + 64).match(/^[ \t]+(\S)/);
    if (rest && !/[A-Z0-9("\u201c\u2013\u2014-]/.test(rest[1])) continue;
    heads.push({ num: m[1].toLowerCase(), start: m.index, len: m[0].length, text });
  }
  return heads;
}

// Inputs of a user run are staged under in/ (see oneshot.ts); the deliverable is memo.json at the root.
function checkLegalPinpointInputs(template, snapshotDir) {
  const fail = (detail) => ({ verdict: "fail", errorCode: "LEGAL_SOURCE", detail });
  const memoPath = safeResolve(snapshotDir, "memo.json");
  if (!memoPath || !fs.existsSync(memoPath)) return fail("memo.json missing");
  let memo;
  const inputs = new Map(); // "in/<name>" -> full path (read lazily, only when cited)
  try {
    memo = JSON.parse(readBoundedUtf8(memoPath));
    for (const f of walkSnapshotFiles(snapshotDir)) if (f.rel.startsWith("in/")) inputs.set(f.rel, f.full);
  } catch {
    return fail("memo.json unreadable");
  }
  const texts = new Map(); // rel -> clause headings of that input (computed once per file)
  const sections = new Map(); // rel + "\0" + clause -> normalised bodies of that clause (computed once per file+clause)
  const citations = memo?.citations;
  if (!Array.isArray(citations) || citations.length === 0) return fail("no citations supplied");
  if (inputs.size === 0) return fail("no input file attached");
  for (const cite of citations) {
    if (!cite || typeof cite !== "object") return fail("malformed citation entry");
    let rel;
    if (cite.source === undefined && inputs.size === 1) rel = [...inputs.keys()][0];
    else if (typeof cite.source === "string") {
      const want = cite.source.replaceAll("\\", "/").replace(/^\.?\/?(?:workspace\/)?/, "");
      rel = [...inputs.keys()].find((k) => k === want || k === `in/${want}`);
    }
    if (!rel) return fail("citation does not name an attached input file");
    if (!texts.has(rel)) {
      try {
        texts.set(rel, clauseHeadings(readBoundedUtf8(inputs.get(rel))));
      } catch {
        return fail("cited input file unreadable");
      }
    }
    const clause = typeof cite.clause === "string" ? wsNorm(cite.clause) : "";
    if (!clause || clause.length > 64) return fail("missing or oversized clause pinpoint");
    // The quote must sit in the cited clause. Headings are whole lines (see clauseHeadings), so an inline
    // "Subject to Clause 5" or a wrapped "Clause 5," line never ends a clause; any section carrying the number may hold the quote.
    const want = clause.replace(/^clause\s+/i, "").replace(/\.$/, "").toLowerCase();
    // ponytail (R3-6, accepted): a wrapped body line that starts "Clause 3" + punctuation/digit/quote/capital is a heading.
    const key = rel + "\0" + want;
    if (!sections.has(key)) {
      const heads = texts.get(rel);
      const b = [];
      for (let n = 0; n < heads.length; n++) if (heads[n].num === want) b.push(wsNorm(heads[n].text.slice(heads[n].start + heads[n].len, heads[n + 1]?.start)));
      sections.set(key, b);
    }
    const bodies = sections.get(key);
    if (bodies.length === 0) return fail("cited clause not found in the input");
    const quote = typeof cite.quote === "string" ? wsNorm(cite.quote) : "";
    // ponytail: page numbers are not resolved (plain-text inputs carry no page markers); clause + verbatim quote pin the location.
    if (quote.length < 12 || !bodies.some((b) => b.includes(quote))) return fail("quote mismatch or too short");
  }
  return { verdict: "pass", errorCode: null, detail: "every citation resolves to an attached input and a verbatim quote" };
}


// User-run code check. Mapping (documented in the OW5 fix report): the user's inputs live under in/ (re-staged by the
// trusted side); the agent's deliverable tree is everything outside in/. The user's ORIGINAL test files (inputs that
// match node's test-name patterns) are laid over the deliverable tree at their in/-stripped path and run there, so
// `in/add.test.mjs` importing `./add.mjs` exercises the agent's `add.mjs`. Agent-added test files are never run, so
// they cannot count toward minTests. A deliverable copy of a user test file that differs from the original = fail.
const TEST_FILE_RE = /^(?:.*[.\-_]test|test-.*|test)\.[cm]?[jt]s$/;
const isTestFile = (rel) => !/(?:^|\/)node_modules\//.test(rel) && (TEST_FILE_RE.test(rel.slice(rel.lastIndexOf("/") + 1)) || (/(?:^|\/)test\//.test(rel) && /\.[cm]?[jt]s$/.test(rel)));

const PROTECTED_DIR_RE = /(?:^|\/)(?:test|tests|__tests__|fixtures|__fixtures__)\//;

function stageCodeTestsWorkspace(template, snapshotDir) {
  let files;
  try {
    files = walkSnapshotFiles(snapshotDir);
  } catch {
    return { outcome: codeFail("snapshot rejected") };
  }
  const inputs = files.filter((f) => f.rel.startsWith("in/")).map((f) => ({ rel: f.rel.slice(3), full: f.full }));
  const userTests = inputs.filter((f) => isTestFile(f.rel));
  if (userTests.length === 0) return { outcome: { verdict: "fail", errorCode: "CODE_NO_TESTS", detail: "no user test files among the inputs" } };
  const minTests = Number.isInteger(template.minTests) && template.minTests > 0 ? template.minTests : 1;
  // Protected = the user's test files and anything the inputs keep under a test directory (helpers, fixtures): restaged
  // from the originals, and a deliverable that alters or shadows them fails. Other inputs are the baseline the deliverable patches.
  const isProtected = (rel) => isTestFile(rel) || PROTECTED_DIR_RE.test(rel);
  const entries = new Map();
  let total = 0;
  const put = (rel, full) => {
    total += fs.lstatSync(full).size;
    if (total > CODE_TREE_MAX_BYTES) throw new Error("TOO_LARGE");
    entries.set(rel, fs.readFileSync(full));
  };
  try {
    const prot = new Map(inputs.filter((f) => isProtected(f.rel)).map((f) => [f.rel, fs.readFileSync(f.full)]));
    const deliverable = files.filter((f) => !f.rel.startsWith("in/"));
    for (const f of deliverable) {
      const orig = prot.get(f.rel);
      if (orig && !orig.equals(fs.readFileSync(f.full))) return { outcome: codeFail("the deliverable alters a user test or its helper") };
      for (const p of prot.keys()) if (f.rel.startsWith(p + "/") || p.startsWith(f.rel + "/")) return { outcome: codeFail("the deliverable conflicts with a user test path") };
    }
    if (!deliverable.some((f) => !isTestFile(f.rel))) return { outcome: codeFail("no deliverable file outside in/") };
    // Same order as before: non-protected inputs, then the deliverable, then the protected originals (later entries win).
    for (const f of inputs) if (!isProtected(f.rel)) put(f.rel, f.full);
    for (const f of deliverable) put(f.rel, f.full);
    for (const [rel, buf] of prot) entries.set(rel, buf);
  } catch (err) {
    return { outcome: codeFail(err.message === "TOO_LARGE" ? "snapshot too large for the isolated code-test runner" : "the deliverable conflicts with the staged inputs") };
  }
  return { entries, trusted: new Set(inputs.filter((f) => isProtected(f.rel)).map((f) => f.rel)), tests: userTests.map((f) => f.rel), minTests, own: true };
}

// Code-executing checks run last, web.action (permission-sandboxed, cannot spawn) before code.tests (can leave a
// detached grandchild), so nothing untrusted can mutate the snapshot before a non-executing check reads it.
// Returns indices into `ids`; results stay in request order.
const EXEC_RANK = { "web.action": 1, "web.load": 1, "code.tests": 2, "code.tests_workspace": 2 };
export function executionOrder(ids) {
  return ids
    .map((id, i) => i)
    .sort((a, b) => (EXEC_RANK[ids[a]] ?? 0) - (EXEC_RANK[ids[b]] ?? 0) || a - b);
}

export async function runPublicChecks({
  template = {},
  snapshotDir,
  requiredCheckIds = [],
  env = {},
  deferCodeTests = false,
}) {
  const results = new Array(requiredCheckIds.length);
  const limitations = [];
  const firstIndex = new Map();
  requiredCheckIds.forEach((id, i) => firstIndex.has(id) || firstIndex.set(id, i));
  for (const i of executionOrder(requiredCheckIds)) {
    const checkId = requiredCheckIds[i];
    if (firstIndex.get(checkId) !== i) {
      results[i] = {
        checkId,
        verdict: "fail",
        errorCode: "DUPLICATE_CHECK_ID",
        detail: `duplicate required checkId: ${checkId}`,
      };
      continue;
    }
    let outcome;
    try {
    switch (checkId) {
      case "prof.artifacts":
        outcome = checkProfArtifacts(template, snapshotDir);
        break;
      case "prof.totals":
        outcome = checkProfTotals(template, snapshotDir);
        break;
      case "legal.pinpoint":
        outcome = checkLegalPinpoint(template, snapshotDir);
        break;
      case "office.coverage":
        outcome = checkOfficeCoverage(template, snapshotDir, env);
        break;
      case "office.safety":
        outcome = checkOfficeSafety(snapshotDir, env);
        break;
      case "web.action":
        limitations.push("isolated-subprocess-dom-harness: not a full headless browser render");
        outcome = await checkWebAction(template, snapshotDir, env);
        break;
      case "code.boundary":
        outcome = checkCodeBoundary(template, snapshotDir);
        break;
      case "code.tests":
      case "code.tests_workspace":
        if (deferCodeTests) {
          outcome = { verdict: "unavailable", errorCode: null, detail: "deferred to the isolated code-test phase" };
          break;
        }
        if (!limitations.includes(SAME_UID_LIMITATION)) limitations.push(SAME_UID_LIMITATION);
        outcome = await runCodeCheck(checkId, template, snapshotDir);
        break;
      case "legal.pinpoint_inputs":
        outcome = checkLegalPinpointInputs(template, snapshotDir);
        break;
      case "web.load":
        limitations.push("isolated-subprocess-dom-harness: not a full headless browser render");
        outcome = checkWebLoad(template, snapshotDir, env);
        break;
      default:
        outcome = {
          verdict: "fail",
          errorCode: "UNKNOWN_CHECK_ID",
          detail: `unregistered checkId: ${checkId}`,
        };
    }
    } catch {
      // One throwing check makes only that check unavailable; the others still run.
      outcome = { verdict: "unavailable", errorCode: null, detail: "check raised an internal error" };
    }
    results[i] = { checkId, ...outcome };
  }
  return { schema: 1, results, limitations };
}
