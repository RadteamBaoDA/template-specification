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
import { fileURLToPath, pathToFileURL } from "node:url";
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
export const CODE_FRAME_MAX_BYTES = 1 << 20; // one frame in either direction; larger is a protocol fault
export const CODE_RELAY_MAX_BYTES = 16 << 20; // everything the code host may send in one run
export const CODE_REPORT_MAX_BYTES = 4 << 20; // reporter channel (fd 4)
export const CODE_TREE_MAX_BYTES = 64 << 20; // staged tree (sum of file sizes), per copy
export const CODE_HOST_HEAP_MB = 256;
const CODE_MAX_EXPORTS = 256; // per module
const CODE_MAX_DEPTH = 32; // nested call/callback levels across the channel
const CODE_MAX_HANDLES = 20000; // function/object handles each side may hand out (and proxies it may hold)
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

// Same 'node:' child bootstrap helpers: the three functions below are written to boot files with Function.prototype.toString
// (a boot file, not argv: Windows caps a command line at 32 KiB), so each must be self-contained (no module-scope references).

// Shared wire protocol (both hosts). One duplex channel (fd 3): 4-byte LE length + UTF-8 JSON frame, parsed with JSON.parse only.
//   { t:"q", id, op, ... }  request          { t:"r", id, ok, ... }  reply to the innermost open request
// Either side may send a request while it waits for a reply (callbacks, re-entrancy); replies must come in LIFO order.
// Values are tagged JSON: JSON scalars as themselves, everything else an array [tag, ...]:
//   u undefined | n NaN/Infinity/-Infinity/-0 | b bigint | d Date | R RegExp | t typed array/ArrayBuffer | e Error
//   a Array (["_"] = hole) | o / O object / null-prototype object | m Map | s Set | r back-reference (pre-order id)
//   f / x callable / object handle owned by the sender | h handle owned by the receiver (round trip)
// A protocol fault (unknown handle, out-of-order reply, malformed JSON, oversized frame, nesting beyond maxDepth) kills the channel.
function makePeer(o) {
  const { fs, fd, types, maxFrame, maxDepth, maxHandles, isTest, note } = o;
  const MAX_NODES = 200000;
  const nap = new Int32Array(new SharedArrayBuffer(4));
  class Proto extends Error {}
  class Unsup extends Error {}
  const readN = (n) => {
    const b = Buffer.alloc(n);
    let off = 0;
    while (off < n) {
      let k;
      try {
        k = fs.readSync(fd, b, off, n - off, null);
      } catch (e) {
        if (e.code === "EAGAIN") {
          Atomics.wait(nap, 0, 0, 1);
          continue;
        }
        throw new Proto("channel read failed");
      }
      if (k === 0) throw Object.assign(new Proto("channel closed"), { closed: true });
      off += k;
    }
    return b;
  };
  const writeAll = (b) => {
    let off = 0;
    while (off < b.length) {
      try {
        off += fs.writeSync(fd, b, off, b.length - off);
      } catch (e) {
        if (e.code === "EAGAIN") {
          Atomics.wait(nap, 0, 0, 1);
          continue;
        }
        throw new Proto("channel write failed");
      }
    }
  };
  const readFrame = () => {
    const n = readN(4).readUInt32LE(0);
    if (n === 0 || n > maxFrame) throw new Proto("bad frame length");
    const raw = readN(n);
    let f;
    try {
      f = JSON.parse(raw.toString("utf8"));
    } catch {
      throw new Proto("frame is not JSON");
    }
    if (!f || typeof f !== "object" || Array.isArray(f) || (f.t !== "q" && f.t !== "r") || !Number.isSafeInteger(f.id)) throw new Proto("malformed frame");
    return f;
  };
  const writeFrame = (f) => {
    const lv = o.live?.();
    if (lv) f.live = lv;
    const body = Buffer.from(JSON.stringify(f));
    if (body.length > maxFrame) throw new Unsup("message exceeds the frame limit");
    const h = Buffer.alloc(4);
    h.writeUInt32LE(body.length);
    writeAll(Buffer.concat([h, body]));
  };

  // ---- errors -----------------------------------------------------------------------------------------------------
  const errInfo = (e) => {
    try {
      const c = e?.code;
      return { name: String(e?.name ?? "Error"), message: String(e?.message ?? e).slice(0, 4096), code: typeof c === "string" || typeof c === "number" ? c : undefined };
    } catch {
      return { name: "Error", message: "unprintable error" };
    }
  };
  const ERRS = { Error, TypeError, RangeError, SyntaxError, ReferenceError, EvalError, URIError };
  const rebuild = (info) => {
    const i = info && typeof info === "object" ? info : {};
    const known = typeof i.name === "string" && Object.hasOwn(ERRS, i.name);
    const e = new (known ? ERRS[i.name] : Error)(typeof i.message === "string" ? i.message.slice(0, 4096) : "error");
    if (!known && typeof i.name === "string") {
      try {
        Object.defineProperty(e, "name", { value: i.name.slice(0, 100), configurable: true, writable: true });
      } catch {}
    }
    if (typeof i.code === "string" || typeof i.code === "number") e.code = i.code;
    return e;
  };

  // ---- handles ----------------------------------------------------------------------------------------------------
  const own = new Map(); // id -> object/function this side owns and the peer may use
  const ownIds = new WeakMap();
  const stubs = new Map(); // key -> Proxy standing for a peer-owned handle
  const stubIds = new WeakMap(); // Proxy -> peer's id (sent back as ["h", id])
  let hseq = 0;
  const handle = (v, kind) => {
    let id = ownIds.get(v);
    if (id === undefined) {
      if (isTest && kind === "x") {
        const p = Object.getPrototypeOf(v);
        if (p !== Object.prototype && p !== null) throw new Unsup("an instance of a class cannot be passed to the code under test");
      }
      if (own.size >= maxHandles) throw new Unsup("too many handles");
      id = ++hseq;
      own.set(id, v);
      ownIds.set(v, id);
    }
    return [kind, id];
  };

  // ---- value codec ------------------------------------------------------------------------------------------------
  const TYPED = { Int8Array, Uint8Array, Uint8ClampedArray, Int16Array, Uint16Array, Int32Array, Uint32Array, Float32Array, Float64Array, BigInt64Array, BigUint64Array, Buffer };
  const encode = (root) => {
    const ids = new Map();
    let nodes = 0;
    const go = (v, d) => {
      if (d > 100) throw new Unsup("value nested too deeply");
      if (++nodes > MAX_NODES) throw new Unsup("value too large");
      if ((typeof v === "object" && v !== null) || typeof v === "function") {
        const sid = stubIds.get(v);
        if (sid !== undefined) return ["h", sid];
      }
      switch (typeof v) {
        case "undefined":
          return ["u"];
        case "boolean":
        case "string":
          return v;
        case "number":
          return Object.is(v, -0) ? ["n", "-0"] : Number.isFinite(v) ? v : ["n", String(v)];
        case "bigint":
          return ["b", v.toString()];
        case "symbol":
          throw new Unsup("symbol value");
        case "function":
          if (types.isProxy(v)) throw new Unsup("Proxy object");
          return handle(v, "f");
      }
      if (v === null) return null;
      if (types.isProxy(v)) throw new Unsup("Proxy object");
      if (ids.has(v)) return ["r", ids.get(v)];
      if (types.isDate(v)) {
        const t = v.getTime();
        return ["d", Number.isFinite(t) ? t : null];
      }
      if (types.isRegExp(v)) return ["R", v.source, v.flags];
      if (types.isNativeError(v)) {
        const i = errInfo(v);
        return ["e", i.name, i.message, i.code ?? null];
      }
      if (types.isArrayBuffer(v)) return ["t", "ArrayBuffer", Buffer.from(v).toString("base64")];
      if (types.isTypedArray(v)) {
        const name = Buffer.isBuffer(v) ? "Buffer" : v[Symbol.toStringTag];
        if (Object.hasOwn(TYPED, name)) return ["t", name, Buffer.from(v.buffer, v.byteOffset, v.byteLength).toString("base64")];
      }
      const proto = Object.getPrototypeOf(v);
      if (Array.isArray(v) && proto === Array.prototype) {
        if (v.length > MAX_NODES) throw new Unsup("value too large");
        ids.set(v, ids.size);
        const out = ["a"];
        for (let i = 0; i < v.length; i++) out.push(i in v ? go(v[i], d + 1) : ["_"]);
        return out;
      }
      if (types.isMap(v) && proto === Map.prototype) {
        ids.set(v, ids.size);
        const out = ["m"];
        for (const [k, x] of v) out.push(go(k, d + 1), go(x, d + 1));
        return out;
      }
      if (types.isSet(v) && proto === Set.prototype) {
        ids.set(v, ids.size);
        const out = ["s"];
        for (const x of v) out.push(go(x, d + 1));
        return out;
      }
      if (proto === Object.prototype || proto === null) {
        const keys = Object.keys(v);
        let data = true;
        for (const k of Object.getOwnPropertyNames(v)) { // incl. non-enumerable: a class prototype is all methods
          const ds = Object.getOwnPropertyDescriptor(v, k);
          if (!("value" in ds) || typeof ds.value === "function") {
            data = false;
            break;
          }
        }
        if (data) {
          ids.set(v, ids.size);
          const out = [proto === null ? "O" : "o"];
          for (const k of keys) out.push(k, go(v[k], d + 1));
          return out;
        }
      }
      return handle(v, "x"); // class instances, objects with methods/accessors, subclasses, boxed values: stay with their owner
    };
    return go(root, 0);
  };

  const takeTmpl = (t, ok, used) => {
    if (t === undefined || t === null || typeof t !== "object" || used.has(t) || stubIds.has(t) || !ok(t)) return undefined;
    used.add(t);
    return t;
  };
  // tmpl (optional): originals to update in place (arguments the callee mutated); same-shaped containers are refilled.
  const decode = (root, tmpl, selfId) => {
    const refs = [];
    const used = new Set();
    let nodes = 0;
    const str = (x, max) => {
      if (typeof x !== "string" || x.length > max) throw new Proto("bad value");
      return x;
    };
    const hid = (x) => {
      if (!Number.isSafeInteger(x) || x < 1) throw new Proto("bad handle id");
      return x;
    };
    const go = (e, d, t) => {
      if (d > 100 || ++nodes > MAX_NODES) throw new Proto("value too deep or too large");
      if (e === null || typeof e === "boolean" || typeof e === "string") return e;
      if (typeof e === "number") {
        if (!Number.isFinite(e)) throw new Proto("bad number");
        return e;
      }
      if (!Array.isArray(e) || typeof e[0] !== "string") throw new Proto("bad value");
      switch (e[0]) {
        case "u":
          return undefined;
        case "n": {
          const s = str(e[1], 10);
          if (s === "NaN") return NaN;
          if (s === "Infinity") return Infinity;
          if (s === "-Infinity") return -Infinity;
          if (s === "-0") return -0;
          throw new Proto("bad number tag");
        }
        case "b":
          if (typeof e[1] !== "string" || !/^-?\d{1,5000}$/.test(e[1])) throw new Proto("bad bigint");
          return BigInt(e[1]);
        case "d": {
          if (e[1] !== null && typeof e[1] !== "number") throw new Proto("bad date");
          const ms = e[1] === null ? NaN : e[1];
          const td = takeTmpl(t, types.isDate, used);
          if (td) {
            td.setTime(ms);
            return td;
          }
          return new Date(ms);
        }
        case "R": {
          const src = str(e[1], 10000);
          const fl = str(e[2], 8);
          if (!/^[dgimsuvy]*$/.test(fl)) throw new Proto("bad regexp flags");
          try {
            return new RegExp(src, fl);
          } catch {
            throw new Proto("bad regexp");
          }
        }
        case "t": {
          const name = str(e[1], 20);
          const raw = Buffer.from(str(e[2], maxFrame), "base64");
          if (name === "ArrayBuffer") return raw.buffer.slice(raw.byteOffset, raw.byteOffset + raw.byteLength);
          if (!Object.hasOwn(TYPED, name)) throw new Proto("bad typed array");
          if (name === "Buffer") return raw;
          const C = TYPED[name];
          if (raw.byteLength % C.BYTES_PER_ELEMENT !== 0) throw new Proto("bad typed array length");
          const arr = new C(raw.buffer.slice(raw.byteOffset, raw.byteOffset + raw.byteLength));
          const tt = takeTmpl(t, (x) => types.isTypedArray(x) && x.constructor === C && x.length === arr.length, used);
          if (tt) {
            tt.set(arr);
            return tt;
          }
          return arr;
        }
        case "e":
          return rebuild({ name: e[1], message: e[2], code: e[3] === null ? undefined : e[3] });
        case "a": {
          const tt = takeTmpl(t, (x) => Array.isArray(x) && Object.getPrototypeOf(x) === Array.prototype, used);
          const old = tt ? tt.slice() : null;
          if (tt) tt.length = 0;
          const arr = tt ?? [];
          refs.push(arr);
          for (let i = 1; i < e.length; i++) {
            const it = e[i];
            if (Array.isArray(it) && it[0] === "_" && it.length === 1) continue;
            arr[i - 1] = go(it, d + 1, old?.[i - 1]);
          }
          arr.length = e.length - 1;
          return arr;
        }
        case "o":
        case "O": {
          if (e.length % 2 !== 1) throw new Proto("bad object");
          const plain = (x) => !Array.isArray(x) && (Object.getPrototypeOf(x) === Object.prototype || Object.getPrototypeOf(x) === null);
          const tt = takeTmpl(t, plain, used);
          const old = tt ? new Map(Object.keys(tt).map((k) => [k, tt[k]])) : null;
          if (tt) for (const k of Object.keys(tt)) delete tt[k];
          const obj = tt ?? (e[0] === "O" ? Object.create(null) : {});
          refs.push(obj);
          for (let i = 1; i < e.length; i += 2) {
            const k = str(e[i], 100000);
            Object.defineProperty(obj, k, { value: go(e[i + 1], d + 1, old?.get(k)), enumerable: true, writable: true, configurable: true });
          }
          return obj;
        }
        case "m": {
          if (e.length % 2 !== 1) throw new Proto("bad map");
          const tt = takeTmpl(t, types.isMap, used);
          const old = tt ? new Map(tt) : null;
          if (tt) tt.clear();
          const m = tt ?? new Map();
          refs.push(m);
          for (let i = 1; i < e.length; i += 2) {
            const k = go(e[i], d + 1, undefined);
            m.set(k, go(e[i + 1], d + 1, old && (typeof k !== "object" || k === null) ? old.get(k) : undefined));
          }
          return m;
        }
        case "s": {
          const tt = takeTmpl(t, types.isSet, used);
          if (tt) tt.clear();
          const s = tt ?? new Set();
          refs.push(s);
          for (let i = 1; i < e.length; i++) s.add(go(e[i], d + 1, undefined));
          return s;
        }
        case "r":
          if (!Number.isSafeInteger(e[1]) || e[1] < 0 || e[1] >= refs.length) throw new Proto("bad back-reference");
          return refs[e[1]];
        case "f":
        case "x":
          return stubFor(hid(e[1]), e[0], d === 0 ? selfId : undefined);
        case "h": {
          const v = own.get(hid(e[1]));
          if (v === undefined) throw new Proto("unknown handle");
          return v;
        }
        default:
          throw new Proto("unknown tag");
      }
    };
    try {
      return go(root, 0, tmpl);
    } catch (e) {
      if (e instanceof Proto || e instanceof Unsup) throw e;
      throw new Proto("value could not be decoded"); // any other fault on peer-supplied data is a protocol fault, never a stray exception
    }
  };

  // ---- remote handles (Proxy) ---------------------------------------------------------------------------------------
  let dead = null;
  const guard = (fn) => {
    if (dead) throw new Error(`achl: code host unavailable (${dead})`);
    try {
      return fn();
    } catch (e) {
      if (e instanceof Proto) {
        dead = e.message.slice(0, 100);
        o.onProto?.(e);
        throw new Error(`achl: code host unavailable (${dead})`);
      }
      if (e instanceof Unsup) {
        note?.(e.message);
        throw new TypeError(`achl: ${e.message}`);
      }
      throw e;
    }
  };
  const remote = (op, fields, argsOrig) => {
    const r = request(op, fields);
    if (typeof r.unsupported === "string") throw new Unsup(r.unsupported.slice(0, 200));
    if (r.ok !== true && r.ok !== false) throw new Proto("malformed reply");
    if (r.args !== undefined) {
      if (!argsOrig) throw new Proto("unexpected argument update");
      try {
        decode(r.args, argsOrig);
      } catch (e) {
        if (e instanceof Proto) throw e;
        throw new Unsup("a mutated argument cannot be copied back");
      }
    }
    return r;
  };
  const result = (r) => {
    if (!r.ok) {
      const e = rebuild(r.error);
      if (r.async === true) return Promise.reject(e);
      throw e;
    }
    return r.async === true ? Promise.resolve(decode(r.v)) : decode(r.v);
  };
  const stubFor = (id, kind, selfId) => {
    const key = `${kind}${id}:${kind === "f" ? (selfId ?? "") : ""}`;
    let p = stubs.get(key);
    if (p) return p;
    if (stubs.size >= maxHandles) throw new Proto("too many remote handles");
    const prop = (op, k) => (typeof k === "string" ? remote(op, { h: id, k }) : undefined);
    // a bound function has no own `prototype`, so the empty target never conflicts with a trap result
    p = new Proxy(kind === "f" ? function () {}.bind(null) : {}, {
      get: (_t, k) =>
        guard(() => {
          const r = prop("get", k);
          return r === undefined ? undefined : r.ok ? decode(r.v, undefined, id) : result(r);
        }),
      set: (_t, k, v) =>
        guard(() => {
          if (typeof k !== "string") return false;
          const r = remote("set", { h: id, k, v: encode(v) });
          return r.ok ? r.v === true : result(r);
        }),
      has: (_t, k) =>
        guard(() => {
          const r = prop("has", k);
          return r !== undefined && r.ok === true && r.v === true;
        }),
      deleteProperty: (_t, k) =>
        guard(() => {
          const r = prop("del", k);
          return r !== undefined && r.ok === true && r.v === true;
        }),
      ownKeys: () =>
        guard(() => {
          const r = remote("keys", { h: id });
          if (!r.ok) return result(r);
          if (!Array.isArray(r.keys) || r.keys.length > MAX_NODES || r.keys.some((k) => typeof k !== "string")) throw new Proto("bad key list");
          return r.keys;
        }),
      getOwnPropertyDescriptor: (_t, k) =>
        guard(() => {
          const r = prop("desc", k);
          if (r === undefined || !r.ok || !r.d || typeof r.d !== "object") return undefined;
          return { value: decode(r.d.v, undefined, id), writable: true, enumerable: r.d.e === true, configurable: true };
        }),
      getPrototypeOf: () =>
        guard(() => {
          const r = remote("proto", { h: id });
          return r.ok && r.v ? decode(r.v) : null;
        }),
      setPrototypeOf: () => false,
      defineProperty: () => false,
      apply: (_t, _this, args) => guard(() => result(remote("call", { h: id, ...(selfId !== undefined ? { self: selfId } : {}), args: encode(args) }, args))),
      construct: (_t, args) =>
        guard(() => {
          const v = result(remote("new", { h: id, args: encode(args) }, args));
          if (v === null || (typeof v !== "object" && typeof v !== "function")) throw new TypeError("achl: constructor did not return an object");
          return v;
        }),
    });
    stubs.set(key, p);
    stubIds.set(p, id);
    return p;
  };

  // ---- serving the peer's requests --------------------------------------------------------------------------------
  const fail = (e, async) => {
    if (isTest && e && typeof e === "object" && e.code === "ERR_ASSERTION") note?.("an assertion failed inside a callback of the test");
    return { ok: false, async, error: errInfo(e) };
  };
  const snap = (args) => {
    try {
      const e = encode(args);
      return [e, JSON.stringify(e)];
    } catch {
      return [null, null];
    }
  };
  const target = (h) => {
    const v = own.get(h);
    if (v === undefined) throw new Proto("unknown handle");
    return v;
  };
  const serve = (f, nested) => {
    const op = f.op;
    if (op === "describe") {
      if (!o.describe) throw new Proto("unexpected op");
      return o.describe(f, nested);
    }
    const obj = target(f.h);
    if (op === "call" || op === "new") {
      if (typeof obj !== "function" || (isTest && op === "new")) throw new Proto("op not allowed on this handle");
      const self = f.self === undefined ? undefined : target(f.self);
      const args = f.args === undefined ? [] : decode(f.args);
      if (!Array.isArray(args)) throw new Proto("bad arguments");
      const before = snap(args)[1];
      const done = (v, async) => {
        const r = { ok: true, async };
        try {
          r.v = encode(v);
          if (before !== null) {
            const [ea, sa] = snap(args);
            if (sa === null) throw new Unsup("a mutated argument has an unsupported shape");
            if (sa !== before) r.args = ea;
          }
        } catch (e) {
          if (!(e instanceof Unsup)) throw e;
          if (isTest) note?.(e.message);
          return { ok: false, async, unsupported: e.message };
        }
        return r;
      };
      let v;
      try {
        v = op === "call" ? Reflect.apply(obj, self, args) : Reflect.construct(obj, args);
      } catch (e) {
        return fail(e, false);
      }
      if (v && typeof v.then === "function") {
        if (nested) throw new Unsup("a promise crossed a synchronous callback boundary (callbacks must be synchronous)");
        return Promise.resolve(v).then((x) => done(x, true), (e) => fail(e, true));
      }
      return done(v, false);
    }
    // property access: the code host exposes everything; the test host only own properties of the plain objects it passed
    if (typeof f.k !== "string" && op !== "keys" && op !== "proto") throw new Proto("bad key");
    if (isTest && (typeof obj !== "object" || op === "set" || op === "del" || op === "proto")) throw new Proto("op not allowed on this handle");
    try {
      switch (op) {
        case "get":
          return { ok: true, v: isTest && !Object.hasOwn(obj, f.k) ? ["u"] : encode(Reflect.get(obj, f.k)) };
        case "has":
          return { ok: true, v: isTest ? Object.hasOwn(obj, f.k) : Reflect.has(obj, f.k) };
        case "desc": {
          const d = Reflect.getOwnPropertyDescriptor(obj, f.k);
          return { ok: true, d: d ? { e: d.enumerable === true, v: encode("value" in d ? d.value : Reflect.get(obj, f.k)) } : null };
        }
        case "keys":
          return { ok: true, keys: Reflect.ownKeys(obj).filter((k) => typeof k === "string").slice(0, MAX_NODES) };
        case "set":
          return { ok: true, v: Reflect.set(obj, f.k, decode(f.v)) };
        case "del":
          return { ok: true, v: Reflect.deleteProperty(obj, f.k) };
        case "proto": {
          const p = Reflect.getPrototypeOf(obj);
          return { ok: true, v: p === null ? null : handle(p, typeof p === "function" ? "f" : "x") };
        }
      }
    } catch (e) {
      if (e instanceof Proto || e instanceof Unsup) throw e;
      return fail(e, false);
    }
    throw new Proto("unknown op");
  };
  const serveSafe = (f, nested) => {
    try {
      return serve(f, nested);
    } catch (e) {
      if (!(e instanceof Unsup)) throw e;
      if (isTest) note?.(e.message);
      return { ok: false, async: false, unsupported: e.message };
    }
  };
  const sendReply = (id, r) => {
    try {
      writeFrame({ ...r, t: "r", id });
    } catch (e) {
      if (!(e instanceof Unsup)) throw e;
      if (isTest) note?.(e.message);
      writeFrame({ t: "r", id, ok: false, async: false, unsupported: e.message });
    }
  };

  let seq = 0;
  let serving = 0;
  const waiting = [];
  // Send a request and block until its reply, servicing whatever the peer asks in between (callbacks, re-entrant calls).
  const request = (op, fields) => {
    if (waiting.length + serving >= maxDepth) throw new Proto("call nesting too deep");
    if (!isTest && waiting.length === 0 && serving === 0) throw new Unsup("callback invoked outside a call");
    const id = ++seq;
    writeFrame({ ...fields, t: "q", id, op });
    waiting.push(id);
    try {
      for (;;) {
        const f = readFrame();
        if (f.live !== undefined) o.applyLive?.(f.live);
        if (f.t === "r") {
          if (f.id !== waiting[waiting.length - 1]) throw new Proto("reply out of order");
          return f;
        }
        serving++;
        try {
          sendReply(f.id, serveSafe(f, true));
        } finally {
          serving--;
        }
      }
    } finally {
      waiting.pop();
    }
  };
  // Code host: serve requests forever (the only place a request may be answered asynchronously).
  const run = async () => {
    for (;;) {
      const f = readFrame();
      if (f.live !== undefined) o.applyLive?.(f.live);
      if (f.t !== "q") throw new Proto("unexpected reply");
      serving++;
      try {
        let r = serveSafe(f, false);
        if (r && typeof r.then === "function") r = await r;
        sendReply(f.id, r);
      } finally {
        serving--;
      }
    }
  };
  return { encode, decode, guard, remote, rebuild, errInfo, run, Proto, Unsup };
}

// Untrusted side. Runs the agent's modules and answers describe/call/get/... requests on fd 3. Callbacks it receives are
// proxies whose calls go back to the test host. Everything it sends is tagged JSON (see makePeer).
async function codeHostMain(cfg, makePeer) {
  const fs = process.getBuiltinModule("node:fs");
  const path = process.getBuiltinModule("node:path");
  const url = process.getBuiltinModule("node:url");
  const types = process.getBuiltinModule("node:util").types;
  process.chdir(cfg.root);
  // indirect eval: a literal import() here is rewritten by vite-node when checks.mjs is loaded under vitest (sample-code tests)
  const imp = (0, eval)("(u) => import(u)");
  const mods = new Map(); // rel -> { ns, names, sent: Map<name, json> }
  let peer;
  // Live bindings: every outgoing frame carries the module exports whose encoded value changed since the last frame.
  // ponytail: re-encodes every export of every loaded module per frame; fine for test-sized exports, track getters if it ever shows up in a profile.
  const live = () => {
    let out;
    for (const [rel, m] of mods) {
      for (const name of m.names) {
        let e;
        let s;
        try {
          e = peer.encode(m.ns[name]);
          s = JSON.stringify(e);
          if (s.length > 262144) continue; // too large to re-send per frame: not tracked (its describe-time value stays)
        } catch (err) {
          e = ["!", String(err?.message ?? err).slice(0, 100)];
          s = JSON.stringify(e);
        }
        if (m.sent.get(name) !== s) {
          m.sent.set(name, s);
          (out ??= []).push([rel, name, e]);
        }
      }
    }
    return out;
  };
  const finish = (m) => ({
    ok: true,
    exports: m.names.map((name) => {
      try {
        const e = peer.encode(m.ns[name]);
        m.sent.set(name, JSON.stringify(e));
        return { n: name, v: e };
      } catch (err) {
        m.sent.set(name, JSON.stringify(["!", String(err?.message ?? "export is not supported").slice(0, 100)]));
        return { n: name, u: String(err?.message ?? "export is not supported").slice(0, 100) };
      }
    }),
  });
  const describe = (f, nested) => {
    if (typeof f.rel !== "string") throw new peer.Proto("bad describe");
    if (mods.has(f.rel)) return finish(mods.get(f.rel));
    if (nested) throw new peer.Unsup("a module was first imported inside a callback");
    return imp(url.pathToFileURL(path.join(cfg.root, f.rel)).href).then(
      (ns) => {
        const m = { ns, names: Object.keys(ns), sent: new Map() };
        mods.set(f.rel, m);
        return finish(m);
      },
      (e) => ({ ok: false, async: false, error: peer.errInfo(e) }),
    );
  };
  peer = makePeer({
    fs,
    fd: 3,
    types,
    maxFrame: cfg.maxFrame,
    maxDepth: cfg.maxDepth,
    maxHandles: cfg.maxHandles,
    isTest: false,
    live,
    describe,
    onProto: (e) => process.exit(e.closed ? 0 : 2),
  });
  try {
    await peer.run();
  } catch (e) {
    process.exit(e?.closed ? 0 : 2);
  }
}

// Trusted side: --import hook of the test host. Every import of a non-trusted module becomes a synthetic module whose exports
// are proxies/values decoded from the code host over fd 3. Only JSON crosses (JSON.parse + a tagged decoder), never a V8
// deserializer, and the code host can reach nothing but functions and plain objects the test itself passed.
function testHostHooks(cfg, makePeer) {
  const fs = process.getBuiltinModule("node:fs");
  const path = process.getBuiltinModule("node:path");
  const url = process.getBuiltinModule("node:url");
  const mod = process.getBuiltinModule("node:module");
  const types = process.getBuiltinModule("node:util").types;
  process.chdir(cfg.root);
  const trusted = new Set(cfg.trusted);
  const cache = new Map(); // rel -> { vals, setters, index }
  const note = (reason) => {
    try {
      fs.writeSync(4, JSON.stringify({ type: "achl:unsupported", reason: String(reason).slice(0, 200) }) + "\n");
    } catch {}
  };
  let peer;
  const applyLive = (lv) => {
    if (!Array.isArray(lv) || lv.length > 100000) throw new peer.Proto("bad live update");
    for (const u of lv) {
      if (!Array.isArray(u) || typeof u[0] !== "string" || typeof u[1] !== "string") throw new peer.Proto("bad live update");
      const ent = cache.get(u[0]);
      const i = ent?.index.get(u[1]);
      if (i === undefined) continue;
      if (Array.isArray(u[2]) && u[2][0] === "!") {
        note(`export ${u[1]} of ${u[0]} became unsupported: ${String(u[2][1]).slice(0, 80)}`);
        continue;
      }
      const v = peer.decode(u[2]);
      ent.vals[i] = v; // a module not evaluated yet reads this
      ent.setters[i]?.(v);
    }
  };
  peer = makePeer({
    fs,
    fd: 3,
    types,
    maxFrame: cfg.maxFrame,
    maxDepth: cfg.maxDepth,
    maxHandles: cfg.maxHandles,
    isTest: true,
    note,
    applyLive,
    onProto: (e) => note(`code host channel fault: ${e.message}`),
  });
  const poison = (why) =>
    function () {
      note(why);
      throw new TypeError(`achl: ${why}`);
    };
  globalThis[Symbol.for("achl.code")] = {
    v: (rel, i) => cache.get(rel).vals[i],
    s: (rel, setters) => {
      cache.get(rel).setters = setters;
    },
  };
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
      const ent = { vals: [], setters: [], index: new Map() };
      const names = [];
      peer.guard(() => {
        const d = peer.remote("describe", { rel });
        if (!d.ok) throw peer.rebuild(d.error);
        if (!Array.isArray(d.exports) || d.exports.length > cfg.maxExports) throw new peer.Unsup("module has too many exports");
        cache.set(rel, ent);
        for (const e of d.exports) {
          if (!e || typeof e.n !== "string" || e.n.length > 256 || !e.n.isWellFormed() || ent.index.has(e.n)) continue;
          ent.index.set(e.n, names.length);
          names.push(e.n);
          ent.vals.push(typeof e.u === "string" ? poison(`unsupported export ${e.n}: ${e.u}`) : peer.decode(e.v));
        }
      });
      const source =
        `const G = globalThis[Symbol.for("achl.code")];\n` +
        names.map((_, i) => `let e${i} = G.v(${JSON.stringify(rel)}, ${i});`).join("\n") +
        `\nG.s(${JSON.stringify(rel)}, [${names.map((_, i) => `(v) => { e${i} = v; }`).join(", ")}]);\n` +
        `export { ${names.map((n, i) => `e${i} as ${JSON.stringify(n)}`).join(", ")} };\n`;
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

// The host sources go to boot files (a Windows command line caps at 32 KiB); the files stay owned by the orchestrator under a
// 0755 directory inside the 0711 run directory, so neither host's uid can rewrite them.
function writeBoot(base, name, source) {
  const dir = path.join(base, "boot");
  fs.mkdirSync(dir, { recursive: true, mode: 0o755 });
  const file = path.join(dir, name);
  fs.writeFileSync(file, source, { flag: "wx", mode: 0o644 });
  return file;
}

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
// What crosses (makePeer): tagged JSON only, parsed with JSON.parse and a bounded tagged decoder (no V8 deserializer). Values
// (incl. Map/Set/Date/BigInt/-0/cycles) go by value; functions and objects with methods, class instances and classes stay with their
// owner and the other side gets a Proxy handle (get/set/call/new RPC, per-run ids, unknown ids are a protocol fault). A function
// the test passes becomes a synchronous callback in the code host; arguments the callee mutated are copied back into the test's
// originals; module exports are refreshed on every frame, so `export let` bindings are live.
// The code host can reach only functions and own properties of plain objects the test itself passed (never a prototype, never
// `constructor`), so it cannot get the test host to evaluate anything. An AssertionError thrown inside a test callback is a fail
// even if the code under test swallows it.
// Unsupported shapes: a call that crosses an unsupported shape always fails (CODE_REGRESSION), in both checks, even when the tests pass.
// It is never unavailable, because a synthetic TypeError could otherwise make wrong code pass or turn a fail into unavailable.
// Still unsupported: Proxy objects, symbols, a callback that returns a promise, a callback invoked after its call returned, a
// class instance passed *to* the code under test, instances of subclasses of Map/Set/Array by value (they stay handles).
// RESIDUAL (by design): the code under test can read the public test and hard-code its expected outputs.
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

    const cfg = { root: Tr, trusted: [...trusted], maxFrame: CODE_FRAME_MAX_BYTES, maxExports: CODE_MAX_EXPORTS, maxDepth: CODE_MAX_DEPTH, maxHandles: CODE_MAX_HANDLES };
    const codeBoot = writeBoot(base, "code-host.mjs", `await (${codeHostMain})(${JSON.stringify({ ...cfg, root: Cr })}, ${makePeer});\n`);
    const testBoot = writeBoot(base, "test-host.mjs", `(${testHostHooks})(${JSON.stringify(cfg)}, ${makePeer});\n`);

    spawned = true;
    code = spawnHost(
      iso.codePrefix ?? iso.prefix,
      iso.codeUid,
      ["--disable-sigusr1", `--max-old-space-size=${CODE_HOST_HEAP_MB}`, codeBoot],
      ["ignore", "ignore", "ignore", "pipe"],
      Cr,
    );
    host = spawnHost(
      iso.prefix,
      iso.testUid,
      [
        "--disable-sigusr1",
        "--permission",
        "--allow-fs-read=*",
        `--allow-fs-write=${Tr}`,
        "--import",
        pathToFileURL(testBoot).href,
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
        outcome = await checkWebLoad(template, snapshotDir, env);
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
