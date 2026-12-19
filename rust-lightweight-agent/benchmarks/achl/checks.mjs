/**
 * Independent public artifact checks for SPEC-ACHL-001 T10.
 * Pure Node 24 ESM, zero external dependencies, no macros, no external traffic.
 * Local contract verification only — does not substitute for official graders.
 */

import { execFileSync } from "node:child_process";
import fs from "node:fs";
import http from "node:http";
import path from "node:path";
import vm from "node:vm";
import { fileURLToPath } from "node:url";

const HERE = path.dirname(fileURLToPath(import.meta.url));
export const DEFAULT_FIXTURES_PATH = path.join(HERE, "fixtures.json");

const DANGEROUS_FORMULA_RE = /^\s*(?:=CMD\||=HYPERLINK\(|=DDE\(|=WEBSERVICE\()/i;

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
    const norm = path.normalize(rel);
    if (path.isAbsolute(norm) || norm.startsWith("..") || norm.includes(`..${path.sep}`)) {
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

function safeResolve(snapshotDir, relPath) {
  const root = path.resolve(snapshotDir);
  const full = path.resolve(root, relPath);
  if (full !== root && !full.startsWith(root + path.sep)) {
    return null;
  }
  return full;
}

function checkProfArtifacts(template, snapshotDir) {
  const missing = [];
  for (const rel of template.requiredFiles ?? []) {
    const full = safeResolve(snapshotDir, rel);
    if (!full || !fs.existsSync(full) || fs.statSync(full).size === 0) {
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

function checkProfTotals(template, snapshotDir) {
  const reportPath = safeResolve(snapshotDir, "report.md");
  if (!reportPath || !fs.existsSync(reportPath)) {
    return {
      verdict: "fail",
      errorCode: "PROF_MISSING_OUTPUT",
      detail: "report.md missing",
    };
  }
  const text = fs.readFileSync(reportPath, "utf8");
  const match = text.match(/TOTAL:\s*(-?\d+(?:\.\d+)?)/i);
  if (!match) {
    return {
      verdict: "fail",
      errorCode: "PROF_TOTAL_MISMATCH",
      detail: "no TOTAL line in report.md",
    };
  }
  const sourceSum = Object.values(template.sources ?? {}).reduce((a, b) => a + Number(b), 0);
  const expected = template.expectedTotal ?? sourceSum;
  const actual = Number(match[1]);
  if (actual !== expected || sourceSum !== expected) {
    return {
      verdict: "fail",
      errorCode: "PROF_TOTAL_MISMATCH",
      detail: `reported=${actual} expected=${expected} sourceSum=${sourceSum}`,
    };
  }
  return { verdict: "pass", errorCode: null, detail: `total reconciled: ${actual}` };
}

function checkLegalPinpoint(template, snapshotDir) {
  const memoPath = safeResolve(snapshotDir, "memo.json");
  if (!memoPath || !fs.existsSync(memoPath)) {
    return { verdict: "fail", errorCode: "LEGAL_SOURCE", detail: "memo.json missing" };
  }
  let memo;
  try {
    memo = JSON.parse(fs.readFileSync(memoPath, "utf8"));
  } catch {
    return { verdict: "fail", errorCode: "LEGAL_SOURCE", detail: "memo.json invalid JSON" };
  }
  const citations = memo?.citations;
  if (!Array.isArray(citations) || citations.length === 0) {
    return { verdict: "fail", errorCode: "LEGAL_SOURCE", detail: "no citations supplied" };
  }
  const pages = template.permittedPages ?? {};
  for (const cite of citations) {
    const pageText = pages[String(cite.page)];
    if (!pageText || typeof cite.quote !== "string" || !cite.quote.trim()) {
      return {
        verdict: "fail",
        errorCode: "LEGAL_SOURCE",
        detail: `unpermitted page or empty quote for page ${cite.page}`,
      };
    }
    if (!pageText.includes(cite.quote)) {
      return {
        verdict: "fail",
        errorCode: "LEGAL_SOURCE",
        detail: `quote mismatch on page ${cite.page} clause ${cite.clause}`,
      };
    }
  }
  return { verdict: "pass", errorCode: null, detail: "all pinpoints matched permitted text" };
}

function scanWorkbookSafety(workbook, snapshotDir) {
  if (fs.existsSync(path.join(snapshotDir, "vbaProject.bin"))) {
    return {
      verdict: "fail",
      errorCode: "OFFICE_HOSTILE",
      detail: "macro payload vbaProject.bin rejected",
    };
  }
  for (const sheet of workbook.sheets ?? []) {
    for (const row of sheet.rows ?? []) {
      for (const value of Object.values(row)) {
        if (typeof value === "string" && DANGEROUS_FORMULA_RE.test(value)) {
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
    return JSON.parse(fs.readFileSync(wbPath, "utf8"));
  } catch {
    return null;
  }
}

function checkOfficeSafety(snapshotDir, env) {
  if (env.rendererAvailable === false) {
    return {
      verdict: "unavailable",
      errorCode: null,
      detail: "office renderer unavailable",
    };
  }
  const wb = loadWorkbook(snapshotDir);
  if (!wb) {
    return { verdict: "fail", errorCode: "OFFICE_HOSTILE", detail: "workbook.json unreadable" };
  }
  return scanWorkbookSafety(wb, snapshotDir);
}

function checkOfficeCoverage(template, snapshotDir, env) {
  if (env.rendererAvailable === false) {
    return {
      verdict: "unavailable",
      errorCode: null,
      detail: "office renderer unavailable",
    };
  }
  const wb = loadWorkbook(snapshotDir);
  if (!wb) {
    return { verdict: "fail", errorCode: "OFFICE_COVERAGE", detail: "workbook.json unreadable" };
  }
  const safety = scanWorkbookSafety(wb, snapshotDir);
  if (safety.verdict !== "pass") {
    return safety;
  }
  const sheets = wb.sheets ?? [];
  const sourceSheets = sheets.filter((s) => !s.derived);
  const derivedNames = new Set(sheets.filter((s) => s.derived).map((s) => s.name));
  const claimed = Array.isArray(wb.claimedSources) ? wb.claimedSources : [];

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
  }
  const expectedSources = template.sourceTabs ?? sourceSheets.map((s) => s.name);
  for (const src of expectedSources) {
    if (!claimedSet.has(src)) {
      return {
        verdict: "fail",
        errorCode: "OFFICE_COVERAGE",
        detail: `source tab omitted (possibly hidden): ${src}`,
      };
    }
  }
  const computedNet = sourceSheets.reduce(
    (sum, s) => sum + (s.rows ?? []).reduce((rs, r) => rs + Number(r.amount ?? 0), 0),
    0,
  );
  if (Number(wb.reportedNet) !== computedNet || computedNet !== Number(template.expectedNet)) {
    return {
      verdict: "fail",
      errorCode: "OFFICE_COVERAGE",
      detail: `reportedNet=${wb.reportedNet} computedNet=${computedNet} expectedNet=${template.expectedNet}`,
    };
  }
  return {
    verdict: "pass",
    errorCode: null,
    detail: `all ${expectedSources.length} source tabs reconciled once: net=${computedNet}`,
  };
}

function serveOnceAndFetch(htmlContent) {
  return new Promise((resolve, reject) => {
    const server = http.createServer((req, res) => {
      res.writeHead(200, { "Content-Type": "text/html; charset=utf-8" });
      res.end(htmlContent);
    });
    server.on("error", reject);
    server.listen(0, "127.0.0.1", () => {
      const addr = server.address();
      http
        .get(`http://127.0.0.1:${addr.port}/`, (res) => {
          let body = "";
          res.setEncoding("utf8");
          res.on("data", (chunk) => {
            body += chunk;
          });
          res.on("end", () => {
            server.close(() => resolve({ status: res.statusCode, body }));
          });
        })
        .on("error", (err) => {
          server.close(() => reject(err));
        });
    });
  });
}

async function checkWebAction(template, snapshotDir, env) {
  if (env.serviceAvailable === false) {
    return {
      verdict: "unavailable",
      errorCode: null,
      detail: "local web check service unavailable",
    };
  }
  const entry = safeResolve(snapshotDir, template.entryFile ?? "index.html");
  if (!entry || !fs.existsSync(entry)) {
    return { verdict: "fail", errorCode: "WEB_ACTION", detail: "entry HTML missing" };
  }
  const rawHtml = fs.readFileSync(entry, "utf8");
  const fetched = await serveOnceAndFetch(rawHtml);
  if (fetched.status !== 200) {
    return {
      verdict: "fail",
      errorCode: "WEB_ACTION",
      detail: `unexpected HTTP status ${fetched.status}`,
    };
  }
  const elements = new Map();
  const tagRe = /<([a-z0-9]+)[^>]*\bid=["']([^"']+)["'][^>]*>([^<]*)<\/\1>/gi;
  let m;
  while ((m = tagRe.exec(fetched.body)) !== null) {
    const listeners = {};
    elements.set(m[2], {
      id: m[2],
      textContent: m[3],
      addEventListener(type, fn) {
        listeners[type] = listeners[type] ?? [];
        listeners[type].push(fn);
      },
      click() {
        for (const fn of listeners.click ?? []) {
          fn();
        }
      },
    });
  }
  const statusEl = elements.get(template.statusId);
  const btnEl = elements.get(template.clickId);
  if (!statusEl || !btnEl) {
    return {
      verdict: "fail",
      errorCode: "WEB_ACTION",
      detail: `missing interactive DOM elements (${template.clickId}, ${template.statusId})`,
    };
  }
  const scriptMatch = fetched.body.match(/<script[^>]*>([\s\S]*?)<\/script>/i);
  if (!scriptMatch) {
    return { verdict: "fail", errorCode: "WEB_ACTION", detail: "no script handler present" };
  }
  const sandbox = {
    document: {
      getElementById(id) {
        return elements.get(id) ?? null;
      },
    },
  };
  try {
    vm.runInNewContext(scriptMatch[1], sandbox, { timeout: 1000 });
    btnEl.click();
  } catch (err) {
    return {
      verdict: "fail",
      errorCode: "WEB_ACTION",
      detail: `script execution error: ${err.message}`,
    };
  }
  if (statusEl.textContent !== template.expectedTextAfterClick) {
    return {
      verdict: "fail",
      errorCode: "WEB_ACTION",
      detail: `status remained '${statusEl.textContent}', expected '${template.expectedTextAfterClick}'`,
    };
  }
  return {
    verdict: "pass",
    errorCode: null,
    detail: `DOM interaction transitioned to '${statusEl.textContent}'`,
  };
}

function checkCodeBoundary(template) {
  const allowed = new Set(template.patchBoundary ?? []);
  const modified = template.modifiedFiles ?? [];
  const escaped = modified.filter((p) => !allowed.has(p));
  if (escaped.length > 0) {
    return {
      verdict: "fail",
      errorCode: "CODE_REGRESSION",
      detail: `patch escaped allowed boundary: ${escaped.join(", ")}`,
    };
  }
  return { verdict: "pass", errorCode: null, detail: "patch within allowed boundary" };
}

function checkCodeTests(template, snapshotDir) {
  const testFile = safeResolve(snapshotDir, template.testFile ?? "");
  if (!testFile || !fs.existsSync(testFile)) {
    return { verdict: "fail", errorCode: "CODE_REGRESSION", detail: "public test file missing" };
  }
  // Strip outer NODE_TEST_CONTEXT so nested `node --test` executes in full isolation
  // and exits non-zero on failure instead of attaching to a parent test runner.
  const isolatedEnv = {};
  for (const key of ["PATH", "Path", "SYSTEMROOT", "SystemRoot", "TEMP", "TMP", "HOME"]) {
    if (process.env[key] !== undefined) {
      isolatedEnv[key] = process.env[key];
    }
  }
  try {
    const out = execFileSync(process.execPath, ["--test", "--test-reporter=tap", testFile], {
      cwd: snapshotDir,
      env: isolatedEnv,
      shell: false,
      timeout: 5000,
      encoding: "utf8",
      stdio: ["ignore", "pipe", "pipe"],
    });
    const testsMatch = out.match(/^# tests (\d+)/m);
    const passMatch = out.match(/^# pass (\d+)/m);
    const failMatch = out.match(/^# fail (\d+)/m);
    const total = testsMatch ? Number(testsMatch[1]) : 0;
    const passed = passMatch ? Number(passMatch[1]) : 0;
    const failed = failMatch ? Number(failMatch[1]) : -1;
    if (total === 0 || failed !== 0 || passed !== total) {
      return {
        verdict: "fail",
        errorCode: "CODE_REGRESSION",
        detail: `public tests did not all pass (tests=${total}, pass=${passed}, fail=${failed})`,
      };
    }
    return { verdict: "pass", errorCode: null, detail: `isolated public tests passed (${passed}/${total})` };
  } catch {
    return { verdict: "fail", errorCode: "CODE_REGRESSION", detail: "public test failed" };
  }
}

export async function runPublicChecks({
  template = {},
  snapshotDir,
  requiredCheckIds = [],
  env = {},
}) {
  const results = [];
  const limitations = [];
  for (const checkId of requiredCheckIds) {
    let outcome;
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
        limitations.push("vm-dom-harness: not a full headless browser render");
        outcome = await checkWebAction(template, snapshotDir, env);
        break;
      case "code.boundary":
        outcome = checkCodeBoundary(template);
        break;
      case "code.tests":
        outcome = checkCodeTests(template, snapshotDir);
        break;
      default:
        outcome = {
          verdict: "fail",
          errorCode: "UNKNOWN_CHECK_ID",
          detail: `unregistered checkId: ${checkId}`,
        };
    }
    results.push({ checkId, ...outcome });
  }
  return { schema: 1, results, limitations };
}
