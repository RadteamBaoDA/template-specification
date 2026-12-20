/**
 * Independent public artifact checks for SPEC-ACHL-001 T10.
 * Pure Node 24 ESM, zero external dependencies, no macros, no external traffic.
 * Local contract verification only — does not substitute for official graders.
 */

import { execFileSync } from "node:child_process";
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


// Trusted preload for code.tests (passed as a data: URL, never read from the snapshot). Freezes node:assert and
// node:test (and what hangs off them) before any snapshot module loads, so a snapshot cannot patch assert.equal etc.
const CODE_TESTS_PRELOAD = `
const seen = new Set();
const freeze = (o, depth) => {
  if ((typeof o !== "object" && typeof o !== "function") || o === null || seen.has(o) || depth > 3) return;
  seen.add(o);
  for (const k of Reflect.ownKeys(o)) {
    const d = Object.getOwnPropertyDescriptor(o, k);
    if (d && "value" in d) freeze(d.value, depth + 1);
  }
  Object.freeze(o);
};
for (const name of ["node:assert", "node:assert/strict", "node:test"]) freeze(process.getBuiltinModule(name), 0);
`;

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

function checkCodeTests(template, snapshotDir) {
  const testFile = safeResolve(snapshotDir, template.testFile ?? "");
  if (!testFile || !fs.existsSync(testFile)) {
    return { verdict: "fail", errorCode: "CODE_REGRESSION", detail: "public test file missing" };
  }
  // The test file lives in the snapshot the agent wrote, so it is only trusted when the template pins its digest;
  // an unpinned template fails closed (an agent could otherwise rewrite the tests to a no-op).
  if (typeof template.testFileSha256 !== "string" || !/^[0-9a-f]{64}$/i.test(template.testFileSha256.trim())) {
    return { verdict: "fail", errorCode: "CODE_REGRESSION", detail: "template pins no testFileSha256 (test file would be agent-controlled)" };
  }
  let actualHash;
  try {
    actualHash = sha256File(testFile);
  } catch (err) {
    return { verdict: "fail", errorCode: "CODE_REGRESSION", detail: err.message };
  }
  if (actualHash !== template.testFileSha256.trim().toLowerCase()) {
    return {
      verdict: "fail",
      errorCode: "CODE_REGRESSION",
      detail: "public test file digest mismatch (tampered test)",
    };
  }
  const minTests = Number.isInteger(template.minTests) && template.minTests > 0 ? template.minTests : 1;
  return runNodeTests(snapshotDir, [testFile], minTests);
}

// Shared node --test runner (hardened: see the comments below). `files` = explicit test files relative to snapshotDir.
function runNodeTests(snapshotDir, files, minTests, countFiles) {
  const outDir = fs.mkdtempSync(path.join(os.tmpdir(), "achl-tap-"));
  const tapFile = path.join(outDir, "report.tap");
  const xmlFile = path.join(outDir, "report.xml");
  try {
    // --test-isolation=none: the snapshot runs inside the runner process. An early process.exit that happens before
    // the reporter writes its summary leaves no summary => fail. The trusted preload (not from the snapshot) freezes
    // node:assert and node:test before any snapshot module loads. The verdict is read only from the reporter
    // destination file, never from stdout (which snapshot code can write to freely).
    // RESIDUAL (author's call, accepted): the reporter destination file is writable by snapshot code, so code that
    // writes a passing TAP summary there and then calls process.exit (or sets exitCode from an exit handler) still
    // gets a pass. Code in the same process can also always game in-process assertions. The layers only stop
    // accidental or naive early exits; this check is a public smoke gate, not tamper-proof; no promotion decision
    // may rest on code.tests alone.
    const preload = "data:text/javascript;base64," + Buffer.from(CODE_TESTS_PRELOAD).toString("base64");
    try {
      execFileSync(
        process.execPath,
        ["--import", preload, "--test", "--test-isolation=none", "--test-reporter=tap", `--test-reporter-destination=${tapFile}`, ...(countFiles ? ["--test-reporter=junit", `--test-reporter-destination=${xmlFile}`] : []), ...files],
        {
          cwd: snapshotDir,
          env: isolatedSubprocessEnv(),
          shell: false,
          timeout: 5000,
          maxBuffer: 1024 * 1024,
          encoding: "utf8",
          stdio: ["ignore", "ignore", "ignore"],
        },
      );
    } catch {
      return { verdict: "fail", errorCode: "CODE_REGRESSION", detail: "public test failed" };
    }
    let tap = "";
    try {
      tap = fs.readFileSync(tapFile, "utf8");
    } catch {}
    let failed = 0;
    const summary = {};
    for (const line of tap.split(/\r?\n/)) {
      const sm = /^# (tests|pass|fail|cancelled|skipped|todo) (\d+)$/.exec(line);
      if (sm) summary[sm[1]] = Number(sm[2]);
      const t = /^\s*(not )?ok \d+ - (.*)$/.exec(line);
      if (!t) continue;
      if (t[1]) failed++;
    }
    for (const k of ["tests", "pass", "fail", "cancelled", "skipped", "todo"]) {
      if (summary[k] === undefined) {
        return {
          verdict: "fail",
          errorCode: "CODE_TESTS_FILE_LEVEL_ONLY",
          detail: "test run ended without a complete reporter summary (process exited early)",
        };
      }
    }
    // `# pass` counts tests only: a suite's own "ok" line, skipped and todo tests are not passes.
    let passed = summary.pass;
    if (countFiles) {
      // Only tests whose source file is one of the user's test files count (a module the test imports may register more).
      let xml = "";
      try {
        xml = stripXmlComments(fs.readFileSync(xmlFile, "utf8")); // diagnostics could carry a forged <testcase/>
      } catch {}
      const mine = new Set(countFiles.map((f) => fs.realpathSync.native(path.join(snapshotDir, f)).toLowerCase()));
      passed = countOwnPassed(xml, mine);
    }
    const failing = failed !== 0 || summary.fail !== 0 || summary.cancelled !== 0;
    if (!failing && passed === null) return { verdict: "unavailable", errorCode: null, detail: "junit reporter carries no per-test file (Node < 24)" };
    if (failing || passed < minTests) {
      return {
        verdict: "fail",
        errorCode: "CODE_REGRESSION",
        detail: `public tests did not all pass (pass=${passed}, fail=${failed}, minTests=${minTests})`,
      };
    }
    return { verdict: "pass", errorCode: null, detail: `isolated public tests passed (${passed} subtests)` };
  } finally {
    fs.rmSync(outDir, { recursive: true, force: true });
  }
}

// ---- user-side variants (OW5): need only the run's own inputs/outputs, no fixture expected values ----------------

// Linear comment strip (a lazy /<!--[\s\S]*?-->/ rescans to the end for every unterminated "<!--").
function stripXmlComments(x) {
  let o = "";
  let p = 0;
  for (;;) {
    const a = x.indexOf("<!--", p);
    if (a < 0) return o + x.slice(p);
    const e = x.indexOf("-->", a + 4);
    o += x.slice(p, a);
    if (e < 0) return o;
    p = e + 3;
  }
}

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

function checkCodeTestsWorkspace(template, snapshotDir) {
  const fail = (detail) => ({ verdict: "fail", errorCode: "CODE_REGRESSION", detail });
  let files;
  try {
    files = walkSnapshotFiles(snapshotDir);
  } catch {
    return fail("snapshot rejected");
  }
  const inputs = files.filter((f) => f.rel.startsWith("in/")).map((f) => ({ rel: f.rel.slice(3), full: f.full }));
  const userTests = inputs.filter((f) => isTestFile(f.rel));
  if (userTests.length === 0) return { verdict: "fail", errorCode: "CODE_NO_TESTS", detail: "no user test files among the inputs" };
  const minTests = Number.isInteger(template.minTests) && template.minTests > 0 ? template.minTests : 1;
  // Protected = the user's test files and anything the inputs keep under a test directory (helpers, fixtures): restaged
  // from the originals, and a deliverable that alters or shadows them fails. Other inputs are the baseline the deliverable patches.
  const isProtected = (rel) => isTestFile(rel) || PROTECTED_DIR_RE.test(rel);
  const work = fs.mkdtempSync(path.join(os.tmpdir(), "achl-ws-"));
  try {
    const put = (rel, buf) => {
      const dest = path.join(work, ...rel.split("/"));
      fs.mkdirSync(path.dirname(dest), { recursive: true });
      fs.writeFileSync(dest, buf);
    };
    try {
      const prot = new Map(inputs.filter((f) => isProtected(f.rel)).map((f) => [f.rel, fs.readFileSync(f.full)]));
      const deliverable = files.filter((f) => !f.rel.startsWith("in/"));
      for (const f of deliverable) {
        const orig = prot.get(f.rel);
        if (orig && !orig.equals(fs.readFileSync(f.full))) return fail("the deliverable alters a user test or its helper");
        for (const p of prot.keys()) if (f.rel.startsWith(p + "/") || p.startsWith(f.rel + "/")) return fail("the deliverable conflicts with a user test path");
      }
      if (!deliverable.some((f) => !isTestFile(f.rel))) return fail("no deliverable file outside in/");
      for (const f of inputs) if (!isProtected(f.rel)) put(f.rel, fs.readFileSync(f.full));
      for (const f of deliverable) put(f.rel, fs.readFileSync(f.full));
      for (const [rel, buf] of prot) put(rel, buf);
    } catch {
      return fail("the deliverable conflicts with the staged inputs");
    }
    const rels = userTests.map((f) => f.rel);
    return runNodeTests(work, rels.map((r) => "./" + r), minTests, rels);
  } finally {
    fs.rmSync(work, { recursive: true, force: true });
  }
}


// Code-executing checks run last, web.action (permission-sandboxed, cannot spawn) before code.tests (can leave a
// detached grandchild), so nothing untrusted can mutate the snapshot before a non-executing check reads it.
// Returns indices into `ids`; results stay in request order.
const EXEC_RANK = { "web.action": 1, "web.load": 1, "code.tests": 2, "code.tests_workspace": 2 };
// Passed self-closing testcases whose file is in `mine`; null when the junit has testcases but none carries `file=`
// (Node < 24 emits none), i.e. the count is unavailable rather than 0.
export function countOwnPassed(xml, mine) {
  if (/<testcase\b/.test(xml) && !/\sfile="/.test(xml)) return null;
  let passed = 0;
  // Attributes parsed as name="value" pairs: node's reporter leaves ">" unescaped inside values (e.g. 'a => b').
  // Self-closing only: a failed or skipped test carries a child element.
  for (const m of xml.matchAll(/<testcase\b((?:\s+[\w:.-]+="[^"]*")*)\s*\/>/g)) {
    const raw = /\sfile="([^"]*)"/.exec(m[1]);
    if (!raw) continue;
    // exact inverse of node's attribute escape (& first on the way in, so &amp; is decoded before &quot; on the way out)
    const file = raw[1].replaceAll("&lt;", "<").replaceAll("&gt;", ">").replaceAll("&amp;", "&").replaceAll("&quot;", '"').replaceAll("&apos;", "'");
    if (mine.has(file.toLowerCase())) passed++;
  }
  return passed;
}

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
        outcome = checkCodeTests(template, snapshotDir);
        break;
      case "legal.pinpoint_inputs":
        outcome = checkLegalPinpointInputs(template, snapshotDir);
        break;
      case "web.load":
        limitations.push("isolated-subprocess-dom-harness: not a full headless browser render");
        outcome = checkWebLoad(template, snapshotDir, env);
        break;
      case "code.tests_workspace":
        outcome = checkCodeTestsWorkspace(template, snapshotDir);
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
