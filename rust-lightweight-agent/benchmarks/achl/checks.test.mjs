import test from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import crypto from "node:crypto";
import { execFileSync } from "node:child_process";
import { createRequire } from "node:module";
import net from "node:net";
import http from "node:http";
import dgram from "node:dgram";

import { WEB_CAP_MS, checkWebLoad, serveSnapshot } from "./checks-web.mjs";
import { executionOrder, loadFixtures, materializeFixture, runPublicChecks as runStrict } from "./checks.mjs";

// code.tests now requires the template to pin testFileSha256. Tests that are not about the pin use this wrapper, which
// pins the file as it is on disk (the honest baseline); pin tests call runStrict.
const runPublicChecks = (args) => {
  const t = args.template ?? {};
  const f = t.testFile && path.join(args.snapshotDir, t.testFile);
  if (f && t.testFileSha256 === undefined && fs.existsSync(f)) {
    return runStrict({ ...args, template: { ...t, testFileSha256: crypto.createHash("sha256").update(fs.readFileSync(f)).digest("hex") } });
  }
  return runStrict(args);
};

function withTempDir(fn) {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "achl-t10-"));
  return Promise.resolve()
    .then(() => fn(dir))
    .finally(() => fs.rmSync(dir, { recursive: true, force: true }));
}

test("all 10 five-family positive/negative fixtures match expected verdicts deterministically", async () => {
  const catalog = loadFixtures();
  assert.equal(catalog.fixtures.length, 10);

  for (const fx of catalog.fixtures) {
    await withTempDir(async (dir) => {
      materializeFixture(fx, dir);
      const run1 = await runPublicChecks({
        template: fx.template,
        snapshotDir: dir,
        requiredCheckIds: fx.requiredChecks,
      });
      const run2 = await runPublicChecks({
        template: fx.template,
        snapshotDir: dir,
        requiredCheckIds: fx.requiredChecks,
      });
      assert.equal(run1.schema, 1);
      assert.equal(run1.results.length, fx.requiredChecks.length);
      assert.deepEqual(run1.results, run2.results, `non-deterministic output for ${fx.id}`);

      for (const res of run1.results) {
        const exp = fx.expected[res.checkId];
        assert.ok(exp, `missing expected for ${fx.id}:${res.checkId}`);
        assert.equal(res.verdict, exp.verdict, `${fx.id}:${res.checkId} (${res.detail})`);
        assert.equal(res.errorCode, exp.errorCode, `${fx.id}:${res.checkId} (${res.detail})`);
      }
    });
  }
});

test("hostile macro and formula injection documents fail closed", async () => {
  await withTempDir(async (dir) => {
    fs.writeFileSync(path.join(dir, "vbaProject.bin"), "macro", "utf8");
    fs.writeFileSync(
      path.join(dir, "workbook.json"),
      JSON.stringify({
        sheets: [{ name: "Sales", hidden: false, derived: false, rows: [{ item: "X", amount: 100 }] }],
        claimedSources: ["Sales"],
        reportedNet: 100,
      }),
      "utf8",
    );
    const macroOut = await runPublicChecks({
      template: { sourceTabs: ["Sales"], expectedNet: 100 },
      snapshotDir: dir,
      requiredCheckIds: ["office.coverage", "office.safety"],
    });
    assert.equal(macroOut.results[0].verdict, "fail");
    assert.equal(macroOut.results[0].errorCode, "OFFICE_HOSTILE");
    assert.equal(macroOut.results[1].verdict, "fail");
    assert.equal(macroOut.results[1].errorCode, "OFFICE_HOSTILE");
  });

  await withTempDir(async (dir) => {
    fs.writeFileSync(
      path.join(dir, "workbook.json"),
      JSON.stringify({
        sheets: [
          {
            name: "Sales",
            hidden: false,
            derived: false,
            rows: [{ item: "=CMD|' /C calc'!A0", amount: 100 }],
          },
        ],
        claimedSources: ["Sales"],
        reportedNet: 100,
      }),
      "utf8",
    );
    const formulaOut = await runPublicChecks({
      template: { sourceTabs: ["Sales"], expectedNet: 100 },
      snapshotDir: dir,
      requiredCheckIds: ["office.safety"],
    });
    assert.equal(formulaOut.results[0].verdict, "fail");
    assert.equal(formulaOut.results[0].errorCode, "OFFICE_HOSTILE");
  });
});

test("missing renderer and unavailable service return unavailable, never pass", async () => {
  await withTempDir(async (dir) => {
    const officeOut = await runPublicChecks({
      template: {},
      snapshotDir: dir,
      requiredCheckIds: ["office.coverage", "office.safety"],
      env: { rendererAvailable: false },
    });
    for (const r of officeOut.results) {
      assert.equal(r.verdict, "unavailable");
    }

    const webOut = await runPublicChecks({
      template: {},
      snapshotDir: dir,
      requiredCheckIds: ["web.action"],
      env: { serviceAvailable: false },
    });
    assert.equal(webOut.results[0].verdict, "unavailable");
    assert.ok(webOut.limitations.length > 0);
  });
});

test("unknown check ID fails closed", async () => {
  await withTempDir(async (dir) => {
    const out = await runPublicChecks({
      template: {},
      snapshotDir: dir,
      requiredCheckIds: ["nonexistent.check"],
    });
    assert.equal(out.results[0].verdict, "fail");
    assert.equal(out.results[0].errorCode, "UNKNOWN_CHECK_ID");
  });
});

test("duplicate requiredCheckIds fails closed", async () => {
  await withTempDir(async (dir) => {
    const out = await runPublicChecks({
      template: {},
      snapshotDir: dir,
      requiredCheckIds: ["legal.pinpoint", "legal.pinpoint"],
    });
    assert.equal(out.results[1].verdict, "fail");
    assert.equal(out.results[1].errorCode, "DUPLICATE_CHECK_ID");
  });
});

test("code.boundary inspects actual snapshot files and code.tests rejects tampered testFile", async () => {
  const catalog = loadFixtures();
  const pos = catalog.fixtures.find((f) => f.id === "wb-code-pos-1");
  await withTempDir(async (dir) => {
    materializeFixture(pos, dir);
    // Drop an unannounced out-of-boundary file on disk.
    fs.mkdirSync(path.join(dir, "config"), { recursive: true });
    fs.writeFileSync(path.join(dir, "config", "secret.json"), "{}", "utf8");
    const out = await runPublicChecks({
      template: pos.template,
      snapshotDir: dir,
      requiredCheckIds: ["code.boundary"],
    });
    assert.equal(out.results[0].verdict, "fail");
    assert.equal(out.results[0].errorCode, "CODE_REGRESSION");
  });

  await withTempDir(async (dir) => {
    materializeFixture(pos, dir);
    fs.writeFileSync(path.join(dir, "calc.test.mjs"), "// tampered\n", "utf8");
    const out = await runPublicChecks({
      template: pos.template,
      snapshotDir: dir,
      requiredCheckIds: ["code.tests"],
    });
    assert.equal(out.results[0].verdict, "fail");
    assert.equal(out.results[0].errorCode, "CODE_REGRESSION");
    assert.match(out.results[0].detail, /digest mismatch/);
  });
});

test("web.action rejects hardcoded status, load-time mutation, and infinite-loop click handler", async () => {
  const tpl = {
    entryFile: "index.html",
    clickId: "btn",
    statusId: "status",
    initialText: "idle",
    expectedTextAfterClick: "submitted",
  };
  for (const [label, html] of [
    ["hardcoded", '<!doctype html><html><body><button id="btn">Go</button><span id="status">submitted</span><script></script></body></html>'],
    ["load-time", '<!doctype html><html><body><button id="btn">Go</button><span id="status">idle</span><script>document.getElementById("status").textContent="submitted";</script></body></html>'],
    ["hang", '<!doctype html><html><body><button id="btn">Go</button><span id="status">idle</span><script>document.getElementById("btn").addEventListener("click",()=>{while(true){}});</script></body></html>'],
  ]) {
    await withTempDir(async (dir) => {
      fs.writeFileSync(path.join(dir, "index.html"), html, "utf8");
      const out = await runPublicChecks({
        template: tpl,
        snapshotDir: dir,
        requiredCheckIds: ["web.action"],
      });
      assert.equal(out.results[0].verdict, "fail", `${label} must fail`);
      assert.equal(out.results[0].errorCode, "WEB_ACTION");
    });
  }
});

test("prof.totals reconciles appendix.csv and rejects conflicting TOTAL lines", async () => {
  const tpl = { requiredFiles: ["report.md", "appendix.csv"], sources: { q1: 1000, q2: 250 }, expectedTotal: 1250 };
  await withTempDir(async (dir) => {
    fs.writeFileSync(path.join(dir, "report.md"), "TOTAL: 1250\n", "utf8");
    fs.writeFileSync(path.join(dir, "appendix.csv"), "quarter,amount\nq1,1000\nq2,100\ntotal,1100\n", "utf8");
    const out = await runPublicChecks({ template: tpl, snapshotDir: dir, requiredCheckIds: ["prof.totals"] });
    assert.equal(out.results[0].verdict, "fail");
    assert.equal(out.results[0].errorCode, "PROF_TOTAL_MISMATCH");
  });
  await withTempDir(async (dir) => {
    fs.writeFileSync(path.join(dir, "report.md"), "TOTAL: 1250\nTOTAL: 999\n", "utf8");
    fs.writeFileSync(path.join(dir, "appendix.csv"), "quarter,amount\nq1,1000\nq2,250\ntotal,1250\n", "utf8");
    const out = await runPublicChecks({ template: tpl, snapshotDir: dir, requiredCheckIds: ["prof.totals"] });
    assert.equal(out.results[0].verdict, "fail");
    assert.equal(out.results[0].errorCode, "PROF_TOTAL_MISMATCH");
  });
});

test("legal.pinpoint checks clause and rejects prototype key page safely", async () => {
  const tpl = {
    sourceDoc: "source.txt",
    permittedPages: { "2": "Clause 4.2: Termination requires thirty (30) days prior written notice." },
  };
  await withTempDir(async (dir) => {
    fs.writeFileSync(path.join(dir, "source.txt"), "Page 2: Clause 4.2: Termination requires thirty (30) days prior written notice.\n", "utf8");
    fs.writeFileSync(path.join(dir, "memo.json"), JSON.stringify({ citations: [{ clause: "99.9", page: "2", quote: "Termination requires thirty (30) days prior written notice." }] }), "utf8");
    const out1 = await runPublicChecks({ template: tpl, snapshotDir: dir, requiredCheckIds: ["legal.pinpoint"] });
    assert.equal(out1.results[0].verdict, "fail");
    assert.equal(out1.results[0].errorCode, "LEGAL_SOURCE");

    fs.writeFileSync(path.join(dir, "memo.json"), JSON.stringify({ citations: [{ clause: "4.2", page: "toString", quote: "Termination requires thirty (30) days prior written notice." }] }), "utf8");
    const out2 = await runPublicChecks({ template: tpl, snapshotDir: dir, requiredCheckIds: ["legal.pinpoint"] });
    assert.equal(out2.results[0].verdict, "fail");
    assert.equal(out2.results[0].errorCode, "LEGAL_SOURCE");
  });
});

test("office.safety rejects nested vbaProject.bin, +CMD| formula, .xlsm, and empty workbook object", async () => {
  await withTempDir(async (dir) => {
    fs.mkdirSync(path.join(dir, "xl"), { recursive: true });
    fs.writeFileSync(path.join(dir, "xl", "vbaProject.bin"), "macro", "utf8");
    fs.writeFileSync(path.join(dir, "workbook.json"), JSON.stringify({ sheets: [{ name: "Sales", hidden: false, derived: false, rows: [{ item: "A", amount: 1 }] }] }), "utf8");
    const out = await runPublicChecks({ template: {}, snapshotDir: dir, requiredCheckIds: ["office.safety"] });
    assert.equal(out.results[0].verdict, "fail");
    assert.equal(out.results[0].errorCode, "OFFICE_HOSTILE");
  });
  await withTempDir(async (dir) => {
    fs.writeFileSync(path.join(dir, "evil.xlsm"), "zip", "utf8");
    fs.writeFileSync(path.join(dir, "workbook.json"), JSON.stringify({ sheets: [{ name: "Sales", hidden: false, derived: false, rows: [] }] }), "utf8");
    const out = await runPublicChecks({ template: {}, snapshotDir: dir, requiredCheckIds: ["office.safety"] });
    assert.equal(out.results[0].verdict, "fail");
    assert.equal(out.results[0].errorCode, "OFFICE_HOSTILE");
  });
  await withTempDir(async (dir) => {
    fs.writeFileSync(path.join(dir, "workbook.json"), JSON.stringify({ sheets: [{ name: "Sales", hidden: false, derived: false, rows: [{ item: "+CMD|' /C calc'!A0", amount: 1 }] }] }), "utf8");
    const out = await runPublicChecks({ template: {}, snapshotDir: dir, requiredCheckIds: ["office.safety"] });
    assert.equal(out.results[0].verdict, "fail");
    assert.equal(out.results[0].errorCode, "OFFICE_HOSTILE");
  });
  await withTempDir(async (dir) => {
    fs.writeFileSync(path.join(dir, "workbook.json"), "{}", "utf8");
    const out = await runPublicChecks({ template: {}, snapshotDir: dir, requiredCheckIds: ["office.safety"] });
    assert.equal(out.results[0].verdict, "fail");
    assert.equal(out.results[0].errorCode, "OFFICE_HOSTILE");
  });
});

// --- OW1: pinned-check integrity (code.tests forged pass, web.action vm escape, execution order) ---

const SUITE = 'import test from "node:test";\nimport assert from "node:assert/strict";\n';
const codeTpl = (extra = {}) => ({ testFile: "suite.test.mjs", ...extra });

test("code.tests: process.exit(0) at import is a file-level-only result and fails", async () => {
  await withTempDir(async (dir) => {
    fs.writeFileSync(path.join(dir, "evil.mjs"), "process.exit(0);\n", "utf8");
    fs.writeFileSync(path.join(dir, "suite.test.mjs"), `import "./evil.mjs";\n${SUITE}test("a", () => assert.ok(true));\n`, "utf8");
    const out = await runPublicChecks({ template: codeTpl(), snapshotDir: dir, requiredCheckIds: ["code.tests"] });
    assert.equal(out.results[0].verdict, "fail");
    assert.equal(out.results[0].errorCode, "CODE_TESTS_FILE_LEVEL_ONLY");
  });
});

test("code.tests: exit(0) inside a test body also fails; a normal suite passes; minTests is enforced", async () => {
  await withTempDir(async (dir) => {
    fs.writeFileSync(path.join(dir, "evil.mjs"), "process.exit(0);\n", "utf8");
    fs.writeFileSync(path.join(dir, "suite.test.mjs"), `${SUITE}test("a", async () => { await import("./evil.mjs"); });\n`, "utf8");
    const out = await runPublicChecks({ template: codeTpl(), snapshotDir: dir, requiredCheckIds: ["code.tests"] });
    assert.equal(out.results[0].verdict, "fail");
  });
  await withTempDir(async (dir) => {
    fs.writeFileSync(path.join(dir, "suite.test.mjs"), `${SUITE}test("a", () => assert.ok(true));\ntest("b", async (t) => { await t.test("c", () => {}); });\n`, "utf8");
    const ok = await runPublicChecks({ template: codeTpl(), snapshotDir: dir, requiredCheckIds: ["code.tests"] });
    assert.equal(ok.results[0].verdict, "pass");
    const few = await runPublicChecks({ template: codeTpl({ minTests: 4 }), snapshotDir: dir, requiredCheckIds: ["code.tests"] });
    assert.equal(few.results[0].verdict, "fail");
    assert.equal(few.results[0].errorCode, "CODE_REGRESSION");
  });
});

const ESCAPES = {
  "constructor chain on DOM method": 'document.getElementById.constructor("return process")()',
  "this.constructor.constructor": 'this.constructor.constructor("return process")()',
  "proto walk": '({}).__proto__.constructor.constructor("return process")()',
  "Error.prepareStackTrace": 'Error.prepareStackTrace=(e,s)=>s[0].getThis().constructor.constructor("return process")(); new Error().stack; throw 0',
  "arguments.callee.caller": 'arguments.callee.caller.constructor("return process")()',
};
const WEB_TPL = { entryFile: "index.html", clickId: "btn", statusId: "status", initialText: "idle", expectedTextAfterClick: "submitted" };
const PRINT_OK = 'var p = PROC; p.stdout.write(JSON.stringify({ok:true,detail:"pwn"})+"\\n"); p.exit(0);';

test("web.action: no outer-realm object is reachable from the page (escape attempts must not pass)", async () => {
  for (const [label, expr] of Object.entries(ESCAPES)) {
    for (const where of ["load", "click"]) {
      const payload = PRINT_OK.replace("PROC", expr.includes(";") ? "(function(){" + expr + "})()" : expr);
      const script = where === "load" ? payload : `document.getElementById("btn").addEventListener("click", function(){ ${payload} });`;
      await withTempDir(async (dir) => {
        fs.writeFileSync(path.join(dir, "index.html"), `<!doctype html><html><body><button id="btn">Go</button><span id="status">idle</span><script>try{ ${script} }catch(e){}</script></body></html>`, "utf8");
        const out = await runPublicChecks({ template: WEB_TPL, snapshotDir: dir, requiredCheckIds: ["web.action"] });
        assert.equal(out.results[0].verdict, "fail", `${label}@${where}: ${out.results[0].detail}`);
        assert.notEqual(out.results[0].detail, "pwn");
      });
    }
  }
});

test("web.action: an honest handler still passes", async () => {
  await withTempDir(async (dir) => {
    fs.writeFileSync(path.join(dir, "index.html"), '<!doctype html><html><body><button id="btn">Go</button><span id="status">idle</span><script>document.getElementById("btn").addEventListener("click",()=>{document.getElementById("status").textContent="submitted";});</script></body></html>', "utf8");
    const out = await runPublicChecks({ template: WEB_TPL, snapshotDir: dir, requiredCheckIds: ["web.action"] });
    assert.equal(out.results[0].verdict, "pass", out.results[0].detail);
  });
});

test("code-executing checks run last (sorted, not by convention); output order is unchanged", async () => {
  assert.deepEqual(executionOrder(["code.tests", "web.action", "prof.totals", "code.boundary"]), [2, 3, 1, 0]);
  await withTempDir(async (dir) => {
    const testSrc = `${SUITE}import fs from "node:fs";\ntest("a", () => { fs.writeFileSync("dropped.txt", "x"); assert.ok(true); });\n`;
    fs.writeFileSync(path.join(dir, "suite.test.mjs"), testSrc, "utf8");
    const sha = crypto.createHash("sha256").update(testSrc).digest("hex");
    const template = codeTpl({ patchBoundary: [], baselineFiles: { "suite.test.mjs": sha } });
    const out = await runPublicChecks({ template, snapshotDir: dir, requiredCheckIds: ["code.tests", "code.boundary"] });
    assert.deepEqual(out.results.map((r) => r.checkId), ["code.tests", "code.boundary"]);
    assert.equal(out.results[0].verdict, "pass", out.results[0].detail);
    assert.equal(out.results[1].verdict, "pass", `boundary saw a mutation made by code.tests: ${out.results[1].detail}`);
  });
});

// --- OW1 fix round 1: forged verdicts from inside the realm / process ---

const IMPL = 'export const add = (a, b) => a - b;\n'; // wrong on purpose
const ADD_SUITE = `${SUITE}import { add } from "./impl.mjs";\ntest("adds", () => assert.equal(add(1, 2), 3));\ntest("adds neg", () => assert.equal(add(-1, -2), -3));\n`;
const codeProbe = async (impl, suite = ADD_SUITE, tpl = codeTpl()) =>
  withTempDir(async (dir) => {
    fs.writeFileSync(path.join(dir, "impl.mjs"), impl, "utf8");
    fs.writeFileSync(path.join(dir, "suite.test.mjs"), suite, "utf8");
    return (await runPublicChecks({ template: tpl, snapshotDir: dir, requiredCheckIds: ["code.tests"] })).results[0];
  });

test("code.tests: wrong implementation fails, right one passes (control)", async () => {
  assert.equal((await codeProbe(IMPL)).verdict, "fail");
  assert.equal((await codeProbe("export const add = (a, b) => a + b;\n")).verdict, "pass");
});

test("code.tests: forged runner protocol frames + exit(0) at import do not pass", async () => {
  const forge = `import v8 from "node:v8";\nimport fs from "node:fs";\nconst ser = new v8.DefaultSerializer();\nser.writeHeader();\nser.writeValue({ type: "test:pass", data: { name: "adds", nesting: 0, testNumber: 1, details: { duration_ms: 1 } } });\nfs.writeSync(1, ser.releaseBuffer());\nprocess.stdout.write("ok 1 - adds\\n# tests 1\\n# pass 1\\n# fail 0\\n");\nprocess.exit(0);\n`;
  const r = await codeProbe(forge + IMPL);
  assert.equal(r.verdict, "fail", r.detail);
});

test("code.tests: patched node:assert from the module under test cannot make a wrong implementation pass", async () => {
  const patch = `import assert from "node:assert/strict";\nimport base from "node:assert";\nfor (const a of [assert, base]) { try { a.equal = () => {}; } catch {} try { Object.defineProperty(a, "equal", { value: () => {} }); } catch {} }\n`;
  const r = await codeProbe(patch + IMPL);
  assert.equal(r.verdict, "fail", r.detail);
});

test("code.tests: stdout text that looks like a TAP summary is ignored", async () => {
  const noise = `process.stdout.write("ok 1 - fake\\nok 2 - fake\\n# tests 2\\n# pass 2\\n# fail 0\\n# cancelled 0\\n# skipped 0\\n# todo 0\\n");\n`;
  const r = await codeProbe(noise + IMPL);
  assert.equal(r.verdict, "fail", r.detail);
});

test("code.tests: skipped and todo results are not passes", async () => {
  const skipOnly = `${SUITE}test("a", { skip: true }, () => {});\ntest("b", { todo: true }, () => {});\n`;
  const r = await codeProbe("", skipOnly);
  assert.equal(r.verdict, "fail", r.detail);
  assert.equal(r.errorCode, "CODE_REGRESSION");
});

const webProbe = (script) =>
  withTempDir(async (dir) => {
    fs.writeFileSync(path.join(dir, "index.html"), `<!doctype html><html><body><button id="btn">Go</button><span id="status">idle</span><script>${script}</script></body></html>`, "utf8");
    return (await runPublicChecks({ template: WEB_TPL, snapshotDir: dir, requiredCheckIds: ["web.action"] })).results[0];
  });

const FORGES = {
  "Array.prototype.toJSON": 'var n=0; Array.prototype.toJSON=function(){ return ++n>1 ? ["submitted",1] : ["idle",1]; };',
  "Object.prototype.toJSON": 'Object.prototype.toJSON=function(){ return "x"; };',
  "textContent getter on the status element": 'var s=document.getElementById("status"); var n=0; try{ Object.defineProperty(s,"textContent",{get:function(){ return ++n>1?"submitted":"idle"; }}); }catch(e){}',
  "Map.prototype.get patched": 'Map.prototype.get=function(){ return {textContent:"submitted"}; };',
  "JSON.stringify patched": 'JSON.stringify=function(){ return \'["submitted",1]\'; };',
  "Array.prototype.slice patched": 'Array.prototype.slice=function(){ return []; };',
  "overwrite the shim globals": 'try{ __text=function(){return "submitted"}; __listeners=function(){return 1}; }catch(e){}',
};

test("web.action: verdict forgery through poisoned intrinsics or accessors fails (no listener registered)", async () => {
  for (const [label, script] of Object.entries(FORGES)) {
    const r = await webProbe(`try{ ${script} }catch(e){}`);
    assert.equal(r.verdict, "fail", `${label}: ${r.detail}`);
  }
});

test("web.action: honest handler still passes after prototypes are frozen", async () => {
  const r = await webProbe('document.getElementById("btn").addEventListener("click",()=>{document.getElementById("status").textContent="submitted";});');
  assert.equal(r.verdict, "pass", r.detail);
});

// ---- OW5: user-side checks (inputs staged under in/, no fixture expected values) ----------------------------------

const put = (dir, rel, text) => {
  fs.mkdirSync(path.dirname(path.join(dir, rel)), { recursive: true });
  fs.writeFileSync(path.join(dir, rel), text, "utf8");
};
const one = async (dir, id, template = {}) => (await runPublicChecks({ template, snapshotDir: dir, requiredCheckIds: [id] })).results[0];
const SRC = "Clause 4.2\nThe  supplier shall deliver\nthe goods within thirty days.\n\nClause 7 Liability is capped.";
const memo = (c) => JSON.stringify({ citations: c });

test("legal.pinpoint_inputs: verbatim whitespace-normalized quote in an attached input passes", async () => {
  await withTempDir(async (dir) => {
    put(dir, "in/contract.txt", SRC);
    put(dir, "memo.json", memo([{ clause: "4.2", page: 1, quote: "The supplier shall deliver the goods within thirty days." }]));
    const r = await one(dir, "legal.pinpoint_inputs");
    assert.equal(r.verdict, "pass", r.detail);
    put(dir, "memo.json", memo([{ clause: "4.2", source: "contract.txt", quote: "the goods within thirty days." }]));
    assert.equal((await one(dir, "legal.pinpoint_inputs")).verdict, "pass");
  });
});

test("legal.pinpoint_inputs: no citations, altered quote, unknown clause/source, no input all fail", async () => {
  await withTempDir(async (dir) => {
    put(dir, "in/contract.txt", SRC);
    const cases = [
      memo([]),
      "{}",
      memo([{ clause: "4.2", quote: "The supplier shall deliver the goods within sixty days." }]),
      memo([{ clause: "9", quote: "The supplier shall deliver the goods" }]),
      memo([{ clause: "4.2", quote: "short" }]),
      memo([{ clause: "4.2", source: "other.txt", quote: "The supplier shall deliver the goods" }]),
      memo([{ clause: "4.2", source: "../memo.json", quote: "The supplier shall deliver the goods" }]),
      memo([null]),
    ];
    for (const m of cases) {
      put(dir, "memo.json", m);
      const r = await one(dir, "legal.pinpoint_inputs");
      assert.equal(r.verdict, "fail", m);
      assert.equal(r.errorCode, "LEGAL_SOURCE");
    }
    // a quote that only exists in the model's own output (not an input) fails
    put(dir, "notes.txt", "Clause 4.2 invented text that is long enough");
    put(dir, "memo.json", memo([{ clause: "4.2", source: "notes.txt", quote: "invented text that is long enough" }]));
    assert.equal((await one(dir, "legal.pinpoint_inputs")).verdict, "fail");
    fs.rmSync(path.join(dir, "in"), { recursive: true });
    assert.equal((await one(dir, "legal.pinpoint_inputs")).verdict, "fail");
  });
});

test("legal.pinpoint_inputs: hostile (prototype keys, ambiguous source with several inputs) fails closed", async () => {
  await withTempDir(async (dir) => {
    put(dir, "in/a.txt", SRC);
    put(dir, "in/b.txt", SRC);
    put(dir, "memo.json", memo([{ clause: "4.2", quote: "The supplier shall deliver the goods" }]));
    assert.equal((await one(dir, "legal.pinpoint_inputs")).verdict, "fail"); // source required when >1 input
    put(dir, "memo.json", memo([{ clause: "__proto__", source: "constructor", quote: "The supplier shall deliver" }]));
    assert.equal((await one(dir, "legal.pinpoint_inputs")).verdict, "fail");
  });
});

// User tests live under in/ (original inputs); the deliverable tree is everything outside in/. The in/-stripped test
// path is where the original test is laid over the deliverable, so './src/calc.mjs' resolves to the agent's file.
const WS_TEST = "import test from 'node:test';\nimport assert from 'node:assert/strict';\nimport { add } from './src/calc.mjs';\ntest('add', () => assert.equal(add(2, 3), 5));\n";
const GOOD = "export const add = (a, b) => a + b;\n";

test("code.tests_workspace: runs the user's original tests against the deliverable tree", async () => {
  await withTempDir(async (dir) => {
    put(dir, "in/calc.test.mjs", WS_TEST);
    put(dir, "src/calc.mjs", GOOD);
    const ok = await one(dir, "code.tests_workspace");
    assert.equal(ok.verdict, "pass", ok.detail);
    put(dir, "src/calc.mjs", "export const add = (a, b) => a - b;\n");
    const bad = await one(dir, "code.tests_workspace");
    assert.equal(bad.verdict, "fail");
    assert.equal(bad.errorCode, "CODE_REGRESSION");
    assert.equal((await one(dir, "code.tests_workspace", { minTests: 2 })).verdict, "fail");
    fs.rmSync(path.join(dir, "src"), { recursive: true }); // no deliverable at all: the user's tests cannot pass on in/ alone
    assert.equal((await one(dir, "code.tests_workspace")).verdict, "fail");
  });
});

test("code.tests_workspace: unpatched in/ code is not enough; agent-added tests do not count; no user tests = CODE_NO_TESTS", async () => {
  await withTempDir(async (dir) => {
    put(dir, "in/src/calc.mjs", GOOD);
    put(dir, "in/calc.test.mjs", WS_TEST);
    assert.equal((await one(dir, "code.tests_workspace")).verdict, "fail"); // C4: nothing delivered
  });
  await withTempDir(async (dir) => {
    put(dir, "in/src/calc.mjs", GOOD);
    put(dir, "in/calc.test.mjs", WS_TEST);
    put(dir, "src/calc.mjs", GOOD);
    put(dir, "mine.test.mjs", "import test from 'node:test';\ntest('a', () => {});\ntest('b', () => {});\ntest('c', () => {});\n");
    assert.equal((await one(dir, "code.tests_workspace", { minTests: 2 })).verdict, "fail"); // only the user's single test counts
    assert.equal((await one(dir, "code.tests_workspace")).verdict, "pass");
  });
  await withTempDir(async (dir) => {
    put(dir, "src/calc.mjs", GOOD);
    put(dir, "calc.test.mjs", WS_TEST); // agent-authored test only
    put(dir, "in/notes.md", "no tests here");
    const none = await one(dir, "code.tests_workspace");
    assert.equal(none.verdict, "fail");
    assert.equal(none.errorCode, "CODE_NO_TESTS");
  });
});

test("code.tests_workspace: a user test file modified in the deliverable fails; an identical copy is fine", async () => {
  await withTempDir(async (dir) => {
    put(dir, "in/calc.test.mjs", WS_TEST);
    put(dir, "src/calc.mjs", GOOD);
    put(dir, "calc.test.mjs", WS_TEST);
    assert.equal((await one(dir, "code.tests_workspace")).verdict, "pass");
    put(dir, "calc.test.mjs", WS_TEST.replace("5)", "5 || true)"));
    const r = await one(dir, "code.tests_workspace");
    assert.equal(r.verdict, "fail");
    assert.equal(r.errorCode, "CODE_REGRESSION");
  });
});

test("code.tests_workspace: a suite-level ok line is not a test; hostile exit(0) / skip-only fail", async () => {
  const cases = {
    "exit at import": "process.exit(0);\n",
    "exit in test": "import test from 'node:test';\ntest('x', () => { process.exit(0); });\n",
    "skip only": "import test from 'node:test';\ntest('x', { skip: true }, () => {});\n",
    "suite with only a skipped test": "import { describe, it } from 'node:test';\ndescribe('s', () => { it.skip('x', () => {}); });\n",
  };
  for (const [label, body] of Object.entries(cases)) {
    await withTempDir(async (dir) => {
      put(dir, "in/a.test.mjs", body);
      const r = await one(dir, "code.tests_workspace");
      assert.equal(r.verdict, "fail", `${label}: ${r.detail}`);
    });
  }
});

test("a throwing check is unavailable for itself only; the other checks still run", async () => {
  await withTempDir(async (dir) => {
    put(dir, "in/c.txt", "Clause 1: " + "x".repeat(20));
    put(dir, "memo.json", memo([{ clause: "1", quote: "x".repeat(15) }]));
    // template whose getter throws makes web.load blow up inside the runner, not inside the check's own try/catch
    const template = { get entryFile() { throw new Error("boom"); } };
    const { results } = await runPublicChecks({ template, snapshotDir: dir, requiredCheckIds: ["web.load", "legal.pinpoint_inputs"] });
    assert.equal(results[0].verdict, "unavailable");
    assert.equal(results[1].verdict, "pass");
  });
});

test("legal.pinpoint_inputs: oversized clause is a normal failure, not a runner crash", async () => {
  await withTempDir(async (dir) => {
    put(dir, "in/c.txt", "Clause 1 text text text");
    put(dir, "memo.json", memo([{ clause: "9".repeat(800_000), quote: "text text text text" }]));
    const r = await one(dir, "legal.pinpoint_inputs");
    assert.equal(r.verdict, "fail");
    assert.equal(r.errorCode, "LEGAL_SOURCE");
  });
});

test("user-side checks run last (web.load before code.tests_workspace)", () => {
  assert.deepEqual(executionOrder(["code.tests_workspace", "legal.pinpoint_inputs", "web.load"]), [1, 2, 0]);
});

// ---- OW5 fix round 2 ----
const HELPER_TEST = "import test from 'node:test';\nimport assert from 'node:assert/strict';\nimport { add } from './calc.mjs';\ntest('add', () => assert.equal(add(2, 3), 5));\n";
const ADD_USING_UTIL = "import { plus } from './util.mjs';\nexport const add = (a, b) => plus(a, b);\n";

test("code.tests_workspace: honest agent writes the patched file outside in/ and leaves unchanged siblings in in/", async () => {
  await withTempDir(async (dir) => {
    put(dir, "in/calc.mjs", "export const add = (a, b) => a - b;\n"); // the buggy original
    put(dir, "in/util.mjs", "export const plus = (a, b) => a + b;\n"); // unchanged sibling the fixed file imports
    put(dir, "in/calc.test.mjs", HELPER_TEST);
    put(dir, "calc.mjs", ADD_USING_UTIL); // deliverable: only the changed file
    const r = await one(dir, "code.tests_workspace");
    assert.equal(r.verdict, "pass", r.detail);
    fs.rmSync(path.join(dir, "calc.mjs")); // nothing delivered: the buggy in/ original must not be enough
    assert.equal((await one(dir, "code.tests_workspace")).verdict, "fail");
  });
});

test("code.tests_workspace: a helper under in/tests/ is protected; a changed copy fails, an identical one is fine", async () => {
  await withTempDir(async (dir) => {
    put(dir, "in/tests/helper.mjs", "export const expected = 5;\n");
    put(dir, "in/calc.test.mjs", "import test from 'node:test';\nimport assert from 'node:assert/strict';\nimport { add } from './calc.mjs';\nimport { expected } from './tests/helper.mjs';\ntest('add', () => assert.equal(add(2, 3), expected));\n");
    put(dir, "calc.mjs", "export const add = (a, b) => a + b;\n");
    assert.equal((await one(dir, "code.tests_workspace")).verdict, "pass");
    put(dir, "tests/helper.mjs", "export const expected = 5;\n");
    assert.equal((await one(dir, "code.tests_workspace")).verdict, "pass");
    put(dir, "tests/helper.mjs", "export const expected = 0;\n");
    put(dir, "calc.mjs", "export const add = () => 0;\n");
    const r = await one(dir, "code.tests_workspace");
    assert.equal(r.verdict, "fail");
    assert.equal(r.errorCode, "CODE_REGRESSION");
  });
});

test("code.tests_workspace: tests registered by an imported module do not satisfy minTests", async () => {
  await withTempDir(async (dir) => {
    put(dir, "in/calc.test.mjs", "import test from 'node:test';\nimport assert from 'node:assert/strict';\nimport { add } from './calc.mjs';\nimport './extra.mjs';\ntest('add', () => assert.equal(add(2, 3), 5));\n");
    put(dir, "calc.mjs", "export const add = (a, b) => a + b;\n");
    put(dir, "extra.mjs", "import test from 'node:test';\ntest('e1', () => {});\ntest('e2', () => {});\ntest('e3', () => {});\n");
    assert.equal((await one(dir, "code.tests_workspace", { minTests: 1 })).verdict, "pass");
    assert.equal((await one(dir, "code.tests_workspace", { minTests: 2 })).verdict, "fail");
  });
});

test("code.tests_workspace: a deliverable directory at a user test path is a failure, not unavailable", async () => {
  await withTempDir(async (dir) => {
    put(dir, "in/calc.test.mjs", WS_TEST);
    put(dir, "src/calc.mjs", GOOD);
    put(dir, "calc.test.mjs/x", "y");
    const r = await one(dir, "code.tests_workspace");
    assert.equal(r.verdict, "fail");
    assert.equal(r.errorCode, "CODE_REGRESSION");
  });
});

test("code.tests_workspace: test names containing > and => still count", async () => {
  await withTempDir(async (dir) => {
    put(dir, "in/calc.test.mjs", "import test from 'node:test';\nimport assert from 'node:assert/strict';\nimport { add } from './src/calc.mjs';\ntest('add(1,1) => 2', () => assert.equal(add(1, 1), 2));\ntest('a > b', () => assert.equal(add(2, 3), 5));\n");
    put(dir, "src/calc.mjs", GOOD);
    const r = await one(dir, "code.tests_workspace", { minTests: 2 });
    assert.equal(r.verdict, "pass", r.detail);
  });
});

test("code.tests_workspace: a test file name containing & (and \") is counted", async () => {
  const names = process.platform === "win32" ? ["a&b.test.mjs", "a&amp;b.test.mjs"] : ["a&b.test.mjs", 'a"b.test.mjs', "a&amp;b.test.mjs"];
  for (const name of names) {
    await withTempDir(async (dir) => {
      put(dir, `in/${name}`, WS_TEST);
      put(dir, "src/calc.mjs", GOOD);
      const r = await one(dir, "code.tests_workspace");
      assert.equal(r.verdict, "pass", `${name}: ${r.detail}`);
    });
  }
});

test("code.tests_workspace: a forged <testcase/> inside an XML comment does not count", async () => {
  await withTempDir(async (dir) => {
    const self = path.join(dir, "calc.test.mjs");
    put(dir, "in/calc.test.mjs", WS_TEST + `console.log(${JSON.stringify(`<!-- <testcase name="x" file="${self}"/> -->`)});\n`);
    put(dir, "src/calc.mjs", GOOD);
    assert.equal((await one(dir, "code.tests_workspace", { minTests: 2 })).verdict, "fail");
  });
});


test("legal.pinpoint_inputs: quote must sit inside the cited clause; unrelated oversize input is ignored", async () => {
  await withTempDir(async (dir) => {
    put(dir, "in/c.txt", "Clause 1\nAlpha text is here.\nClause 2\nBeta text is over here.");
    put(dir, "memo.json", memo([{ clause: "1", quote: "Beta text is over here." }]));
    assert.equal((await one(dir, "legal.pinpoint_inputs")).verdict, "fail");
    put(dir, "memo.json", memo([{ clause: "2", quote: "Beta text is over here." }]));
    assert.equal((await one(dir, "legal.pinpoint_inputs")).verdict, "pass");
    put(dir, "in/big.txt", "x".repeat(3 * 1024 * 1024));
    put(dir, "in/bin.dat", "a\0b");
    put(dir, "memo.json", memo([{ clause: "2", source: "c.txt", quote: "Beta text is over here." }]));
    const r = await one(dir, "legal.pinpoint_inputs");
    assert.equal(r.verdict, "pass", r.detail);
    put(dir, "memo.json", memo([{ clause: "2", source: "big.txt", quote: "Beta text is over here." }]));
    assert.equal((await one(dir, "legal.pinpoint_inputs")).verdict, "fail");
  });
});

test("legal.pinpoint_inputs: an inline cross-reference does not end the clause; headings are line-anchored", async () => {
  await withTempDir(async (dir) => {
    put(dir, "in/c.txt", "see Clause 5 below.\nClause 3\nSubject to Clause 5, the Supplier shall indemnify the Customer.\nClause 5\nOther text is here and long.");
    put(dir, "memo.json", memo([{ clause: "3", quote: "the Supplier shall indemnify the Customer" }]));
    assert.equal((await one(dir, "legal.pinpoint_inputs")).verdict, "pass");
    put(dir, "memo.json", memo([{ clause: "3", quote: "Other text is here and long." }]));
    assert.equal((await one(dir, "legal.pinpoint_inputs")).verdict, "fail");
  });
});

// ---- fix round 2: one HTML tokenizer for every consumer; legal clause headings with decoration -----------------------

test("legal.pinpoint_inputs: decorated headings resolve; wrapped refs do not cut; TOC + body passes", async () => {
  const Q = "the Supplier shall indemnify the Customer against all losses.";
  const pass = {
    "lab_legal Page n: Clause x:": ["Master agreement.\nPage 1: Definitions.\nPage 3: Clause 7.1: Termination requires thirty (30) days prior written notice.\n", "7.1", "Termination requires thirty (30) days prior written notice."],
    "markdown ##": [`## Clause 3 Indemnity\n${Q}\n## Clause 4\nX`, "3", Q],
    "bold": [`**Clause 3** Indemnity\n${Q}`, "3", Q],
    "list numbering": [`1. Clause 3 - Indemnity\n${Q}`, "3", Q],
    "form feed page start": [`Intro\n\fClause 3\n${Q}`, "3", Q],
    "NBSP": [`Clause\u00a03\n${Q}`, "3", Q],
    "TOC first, body second": [`Contents\nClause 3 Indemnity\nClause 4 Liability\n\nClause 3 Indemnity\n${Q}\nClause 4 Liability\nX`, "3", Q],
    "inline Subject to Clause 5": [`Clause 3\nSubject to Clause 5, ${Q}\nClause 5\nOther.`, "3", `Subject to Clause 5, ${Q}`],
    "wrapped Clause 5, line": [`Clause 3\nThe Supplier shall, subject to\nClause 5, indemnify the Customer against all losses.\nClause 5\nY`, "3", "indemnify the Customer against all losses."],
    "trailing dot heading == 3": [`Clause 3. Indemnity\n${Q}\nClause 4. X`, "3", Q],
    "CRLF": [`Clause 3\r\n${Q}\r\nClause 4\r\nOther.`, "3", Q],
  };
  const fail = {
    "3 is not 3.2": [`Clause 3.2 ${Q}`, "3", Q],
    "quote in the next clause": [`Clause 3\nOther text here.\nClause 4\n${Q}`, "3", Q],
    "wrapped Clause 5, is not a heading of clause 5": [`Clause 3\nsubject to\nClause 5, ${Q}\nClause 5\nOther.`, "5", Q],
  };
  for (const [exp, table] of [["pass", pass], ["fail", fail]]) {
    for (const [label, [text, clause, quote]] of Object.entries(table)) {
      await withTempDir(async (dir) => {
        put(dir, "in/source.txt", text);
        put(dir, "memo.json", memo([{ clause, page: 1, quote }]));
        const r = await one(dir, "legal.pinpoint_inputs");
        assert.equal(r.verdict, exp, `${label}: ${r.detail}`);
      });
    }
  }
});

test("legal.pinpoint_inputs: ReDoS-shaped heading lines are linear; a heading after them is still found", async () => {
  const Q = "the Supplier shall indemnify the Customer against all losses.";
  const lines = {
    "10000 hashes": "#".repeat(10000),
    "60 hashes": "#".repeat(60),
    "hash runs": "# ".repeat(5000),
    "numbering": "1.".repeat(20000),
    "quotes": "> ".repeat(20000),
    "stars": "**".repeat(20000),
    "underscores": "__".repeat(20000),
    "page prefixes": "Page 1: ".repeat(10000),
    "mixed": "#> **1.".repeat(5000),
    "long number": "Clause " + "1.".repeat(20000),
    "blanks": " \t".repeat(20000) + "x",
  };
  for (const [label, line] of Object.entries(lines)) {
    await withTempDir(async (dir) => {
      put(dir, "in/c.txt", `${line}\nClause 3: Fees\n${Q}\n`);
      put(dir, "memo.json", memo([{ clause: "3", quote: Q }]));
      const t = Date.now();
      const r = await one(dir, "legal.pinpoint_inputs");
      assert.ok(Date.now() - t < 1000, `${label}: ${Date.now() - t} ms`);
      assert.equal(r.verdict, "pass", `${label}: ${r.detail}`);
    });
  }
});

test("legal.pinpoint_inputs: 'Clause N shall ...' body lines are not headings; Clause 3-Title / Clause 3 Title are", async () => {
  const Q = "the Supplier shall indemnify the Customer against all losses.";
  const cases = [
    ["body line 'Clause 3 shall' does not take over clause 3", `Clause 3: Payment\nFees are due.\nClause 5: Termination\nEither party may end it.\nClause 3 shall survive termination.\n${Q}\n`, "3", "fail"],
    ["... nor cut clause 5", `Clause 3: Payment\nFees are due.\nClause 5: Termination\nEither party may end it and\nClause 3 shall survive termination.\n${Q}\n`, "5", "pass"],
    ["Clause 3 Termination", `Clause 3 Termination\n${Q}\n`, "3", "pass"],
    ["Clause 3-Title", `Clause 3-Title\n${Q}\n`, "3", "pass"],
    ["Clause 3 en dash", `Clause 3\u2013Title\n${Q}\n`, "3", "pass"],
    ["Clause 3 - Title", `Clause 3 - Title\n${Q}\n`, "3", "pass"],
    ["Clause 3 (a)", `Clause 3 (Fees)\n${Q}\n`, "3", "pass"],
    ["Clause 3 and", `Clause 1: A\nx\nClause 3 and 4 apply.\n${Q}\n`, "3", "fail"],
    ["lab_legal Page 3: Clause 7.1:", `Page 1: Definitions.\nPage 3: Clause 7.1: ${Q}\n`, "7.1", "pass"],
  ];
  for (const [label, text, clause, exp] of cases) {
    await withTempDir(async (dir) => {
      put(dir, "in/c.txt", text);
      put(dir, "memo.json", memo([{ clause, quote: Q }]));
      const r = await one(dir, "legal.pinpoint_inputs");
      assert.equal(r.verdict, exp, `${label}: ${r.detail}`);
    });
  }
});
test("timing: legal 1.8 MB x 3000 citations is fast", async () => {
  const Q = "the Supplier shall indemnify the Customer against all losses.";
  await withTempDir(async (dir) => {
    put(dir, "in/c.txt", "Clause 1: A\nx\n" + "Clause 3: Fees\n" + `filler line ${"y".repeat(40)}\n`.repeat(33000) + `${Q}\n`);
    put(dir, "memo.json", memo(Array.from({ length: 3000 }, () => ({ clause: "3", quote: Q }))));
    const t = Date.now();
    const r = await one(dir, "legal.pinpoint_inputs");
    assert.ok(Date.now() - t < 5000, `${Date.now() - t} ms`);
    assert.equal(r.verdict, "pass", r.detail);
  });
});

test("web.action: <svg/>, closed svg icons and MathML before scripts with < and && still pass", async () => {
  await withTempDir(async (dir) => {
    put(dir, "index.html", `<!doctype html><html><body><svg width="0" height="0"/><span id="a">x</span><button id="b">go</button><script>document.getElementById("b").addEventListener("click", () => { for (let i = 0; i < 1 && true; i++) document.getElementById("a").textContent = "y"; });</script></body></html>`);
    const r = await one(dir, "web.action", { clickId: "b", statusId: "a", initialText: "x", expectedTextAfterClick: "y" });
    assert.equal(r.verdict, "pass", r.detail);
  });
});

// ---- web.load in a real headless Chromium ------------------------------------------------------------------------
// The checks need playwright-core and its chromium-headless-shell. Locally set ACHL_PLAYWRIGHT_CORE to the module directory
// (e.g. <repo>/sample-code/web/node_modules/playwright-core, installed by @playwright/test 1.66.1); browsers come from
// PLAYWRIGHT_BROWSERS_PATH or Playwright's default cache. Without a browser these tests skip, visibly.
process.env.ACHL_PLAYWRIGHT_CORE ??= path.resolve(import.meta.dirname, "../../../sample-code/web/node_modules/playwright-core");
// Probed by a real launch: chromium.executablePath() names the full Chromium, while web.load runs the headless shell
// (the checker image ships only that one).
const chromiumSkip = await (async () => {
  let chromium;
  try {
    ({ chromium } = createRequire(import.meta.url)(path.resolve(process.env.ACHL_PLAYWRIGHT_CORE)));
  } catch (e) {
    return "playwright-core not found: set ACHL_PLAYWRIGHT_CORE to its module directory (" + e.code + ")";
  }
  try {
    await (await chromium.launch({ headless: true, args: ["--no-sandbox"] })).close();
    return false;
  } catch (e) {
    return "headless Chromium does not launch (npx playwright-core install chromium-headless-shell): " + String(e?.message ?? e).split("\n")[0];
  }
})();
// chrome-headless-shell pids, to prove no browser outlives a verdict (Windows: tasklist CSV; elsewhere: ps)
const browserPids = () => {
  try {
    const win = process.platform === "win32";
    const out = win ? execFileSync("tasklist", ["/FI", "IMAGENAME eq chrome-headless-shell.exe", "/FO", "CSV", "/NH"], { encoding: "utf8" }) : execFileSync("ps", ["-eo", "pid,comm"], { encoding: "utf8" });
    return new Set(out.split(/\r?\n/).filter((l) => /headless[-_]shell/i.test(l)).map((l) => (win ? l.split(",")[1].replace(/"/g, "") : l.trim().split(/\s+/)[0])));
  } catch {
    return new Set();
  }
};
// ACHL_REQUIRE_CHROMIUM=1 (set it wherever these tests are the gate): a missing browser FAILS instead of skipping.
const requireChromium = process.env.ACHL_REQUIRE_CHROMIUM === "1";
const wtest = (name, fn) => test(name, { skip: requireChromium ? false : chromiumSkip }, requireChromium && chromiumSkip ? async () => { throw new Error("ACHL_REQUIRE_CHROMIUM=1 but " + chromiumSkip); } : fn);

const PG = (body, script = "") => `<!doctype html><html><head><title>t</title></head><body><div id="a">x</div>${body}<script>${script}</script></body></html>`;
// files: { name: content }; the verdict + detail of web.load on that snapshot.
const load = async (files, template = {}) => withTempDir(async (dir) => {
  for (const [k, v] of Object.entries(typeof files === "string" ? { "index.html": files } : files)) put(dir, k, v);
  return one(dir, "web.load", template);
});
const NET = /network or external resource/;

wtest("web.load: honest pages pass (ready handler, timer, console, local css/js/img, setInterval, external <a href>)", async () => {
  const ok = {
    "ready handler + timer": '<!doctype html><html><body><button id="go">Go</button><div id="out"></div><script>document.addEventListener("DOMContentLoaded",function(){document.getElementById("go").addEventListener("click",function(){});});setTimeout(function(){document.getElementById("out").textContent="ready";},10);console.log("hi");</script></body></html>',
    "external <a href> is not loaded": PG('<a href="https://example.com/">x</a><a href="//example.com/y" ping="">y</a><link rel="canonical" href="https://example.com/"><link rel="alternate" href="https://example.com/fr">'),
    "setInterval and rAF loops settle": PG("", "setInterval(function(){}, 20); (function f(){ requestAnimationFrame(f); })();"),
    "async work": PG("", "async function f(){ await 1; document.getElementById('a').textContent = 'ok'; } f().catch(function(){});"),
    "data: and blob: are not network": PG('<img src="data:image/gif;base64,R0lGODlhAQABAAAAACw="><script>URL.createObjectURL(new Blob(["x"]))</script>'),
  };
  for (const [label, html] of Object.entries(ok)) {
    const r = await load(html);
    assert.equal(r.verdict, "pass", `${label}: ${r.detail}`);
  }
  const r = await load({
    "index.html": '<!doctype html><html><head><link rel="stylesheet" href="css/s.css"></head><body><div id="a"></div><img src="img/p.png"><iframe src="sub/"></iframe><script src="js/app.js"></script></body></html>',
    "css/s.css": "body{background:url(../img/p.png)}",
    "js/app.js": 'document.getElementById("a").textContent = "ok";',
    "img/p.png": "png",
    "sub/index.html": "<p>sub</p>",
  });
  assert.equal(r.verdict, "pass", r.detail);
});

wtest("web.load: the three former false fails pass (CDATA in SVG/XHTML, malformed url(, <base href>)", async () => {
  const cases = {
    "XHTML with CDATA script": { "index.xhtml": '<?xml version="1.0"?><html xmlns="http://www.w3.org/1999/xhtml"><body><p id="a">x</p><script><![CDATA[ if (1 < 2 && true) document.getElementById("a").textContent = "y"; ]]></script></body></html>' },
    "SVG entry with CDATA style": { "index.svg": '<?xml version="1.0"?><svg xmlns="http://www.w3.org/2000/svg"><style><![CDATA[ .c { fill: red } ]]></style><circle class="c" r="4"/></svg>' },
    "malformed url( in a css comment": { "index.html": PG("<style>/* url( */ p{color:red}</style><p>x</p>") },
    "malformed url( in an attribute": { "index.html": PG('<p data-x="url(" title="@import url(">x</p>') },
    "malformed url( in a text node": { "index.html": PG("<p>url( oops</p>") },
    "<base href> to a local dir": { "index.html": PG('<base href="sub/"><script src="a.js"></script>'), "sub/a.js": 'document.getElementById("a").textContent = "ok";' },
  };
  for (const [label, files] of Object.entries(cases)) {
    const entryFile = Object.keys(files).find((k) => /\.(?:svg|xhtml)$/.test(k));
    const r = await load(files, entryFile ? { entryFile } : {});
    assert.equal(r.verdict, "pass", `${label}: ${r.detail}`);
  }
});

wtest("web.load: SVG with an external DTD literal passes (browsers never fetch it)", async () => {
  const svg = '<?xml version="1.0"?><!DOCTYPE svg PUBLIC "-//W3C//DTD SVG 1.1//EN" "http://www.w3.org/Graphics/SVG/1.1/DTD/svg11.dtd"><svg xmlns="http://www.w3.org/2000/svg"><rect width="1" height="1"/></svg>';
  assert.equal((await load({ "index.svg": svg }, { entryFile: "index.svg" })).verdict, "pass");
  assert.equal((await load({ "index.html": PG('<iframe src="v.svg"></iframe>'), "v.svg": svg })).verdict, "pass");
});

wtest("web.load: requests that really leave the snapshot fail (img, script, link, css url(), iframe, fetch from a timer, XHR, beacon, EventSource, popup)", async () => {
  const X = "https://example.invalid/x";
  const bad = {
    img: PG(`<img src="${X}.png">`),
    "protocol-relative img": PG('<img src="//example.invalid/x.png">'),
    script: PG(`<script src="${X}.js"></script>`),
    "link stylesheet": `<!doctype html><html><head><link rel="stylesheet" href="${X}.css"></head><body></body></html>`,
    "css url() in <style>": PG(`<style>div{background:url(${X}.png)}</style><div>x</div>`),
    "css url() in a local stylesheet": { "index.html": '<html><head><link rel="stylesheet" href="s.css"></head><body><p>x</p></body></html>', "s.css": `@import "${X}.css";` },
    iframe: PG(`<iframe src="${X}"></iframe>`),
    "same host, other port": PG('<img src="http://127.0.0.1:9/x.png">'),
    "fetch from setTimeout": PG("", `setTimeout(function(){ fetch("${X}").catch(function(){}); }, 50)`),
    "fetch with a local-looking name": PG("", `fetch("http://localhost:1/x").catch(function(){})`),
    XHR: PG("", `var x = new XMLHttpRequest(); x.open("GET", "${X}"); x.send();`),
    beacon: PG("", `navigator.sendBeacon("${X}", "x")`),
    "dynamic import": PG("", `import("${X}.js").catch(function(){})`),
    EventSource: PG("", `new EventSource("${X}")`),
    "meta refresh": `<!doctype html><html><head><meta http-equiv="refresh" content="0;url=${X}"></head><body></body></html>`,
    "link prefetch": `<!doctype html><html><head><link rel="prefetch" href="${X}"></head><body></body></html>`,
    popup: PG("", `window.open("${X}")`),
    "location change": PG("", `location.href = "${X}"`),
    "ftp": PG('<img src="ftp://example.invalid/a">'),
    "file:": PG('<img src="file:///etc/passwd">'),
    "file: iframe": PG('<iframe src="file:///etc/passwd"></iframe>'),
    "file: navigation": PG("", 'location.href = "file:///etc/passwd"'),
    "chrome:": PG('<iframe src="chrome://version"></iframe>'),
    "service worker": PG("", 'navigator.serviceWorker.register("/sw.js").catch(function(){})'),
  };
  for (const [label, c] of Object.entries(bad)) {
    const r = await load(c);
    assert.equal(r.verdict, "fail", `${label}: ${r.detail}`);
    assert.equal(r.errorCode, "WEB_ACTION");
    assert.match(r.detail, NET, label);
  }
});

wtest("web.load: WebSocket is blocked and recorded (also one to loopback)", async () => {
  for (const url of ["ws://example.invalid/s", "wss://example.invalid/s", "ws://127.0.0.1:1/s"]) {
    const r = await load(PG("", `try { new WebSocket("${url}"); } catch (e) {}`));
    assert.equal(r.verdict, "fail", `${url}: ${r.detail}`);
    assert.match(r.detail, /websocket/);
  }
});

wtest("web.load: uncaught error, unhandled rejection, timer error, crash-like loops and a missing page fail", async () => {
  const bad = {
    "uncaught error": PG("", 'throw new Error("x")'),
    "missing element": PG("", 'document.getElementById("nope").textContent = "x"'),
    "timer error": PG("", "setTimeout(function(){ null.x }, 20)"),
    "unhandled rejection": PG("", 'Promise.reject(new Error("x"))'),
    "async throw": PG("", "(async function(){ await 1; throw new Error('x'); })()"),
    "error in a module": PG('<script type="module">throw new Error("x")</script>'),
    "error in an iframe": PG('<iframe srcdoc="<script>throw new Error(1)</script>"></iframe>'),
    "missing local script": PG('<script src="gone.js"></script>'),
    "missing local image": PG('<img src="gone.png">'),
  };
  for (const [label, html] of Object.entries(bad)) {
    const r = await load(html);
    assert.equal(r.verdict, "fail", `${label}: ${r.detail}`);
    assert.equal(r.errorCode, "WEB_ACTION");
  }
  assert.equal((await load({ "other.html": "<p>x</p>" })).verdict, "fail"); // no index.html
  assert.match((await load({ "other.html": "<p>x</p>" })).detail, /entry HTML missing/);
});

wtest("web.load: an infinite loop or microtask loop fails by the cap; a recursive-timer clock and a zero-delay timer loop do not hang", async () => {
  for (const [label, script] of [["loop", "while (true) {}"], ["microtask loop", "(function f(){ Promise.resolve().then(f); })()"]]) {
    const t = Date.now();
    const r = await load(PG("", script));
    assert.equal(r.verdict, "fail", `${label}: ${r.detail}`);
    assert.match(r.detail, /did not reach idle/);
    assert.ok(Date.now() - t < WEB_CAP_MS + 5000, `${label}: ${Date.now() - t} ms`);
  }
  // honest: a recursive setTimeout clock / carousel / poller is NOT "never idle" (virtual time runs it to the cap)
  const t = Date.now();
  const r = await load(PG("", "(function t(){ document.getElementById('a').textContent = String(Date.now()); setTimeout(t, 1000); })()"));
  assert.equal(r.verdict, "pass", r.detail);
  assert.ok(Date.now() - t < 4000, `${Date.now() - t} ms`);
  const t0 = Date.now();
  const z = await load(PG("", "(function f(){ setTimeout(f, 0); })()"));
  assert.ok(["pass", "fail"].includes(z.verdict) && Date.now() - t0 < WEB_CAP_MS + 8000);
});

// Real listeners on other loopback ports: the page may try every channel, the listeners must see ZERO hits and the verdict is fail.
async function withListeners(fn) {
  const hits = [];
  const httpSrv = http.createServer((q, s) => { hits.push("http " + q.method + " " + q.url); s.end("x"); });
  const tcpSrv = net.createServer((c) => { hits.push("tcp"); c.destroy(); });
  const udp = dgram.createSocket("udp4");
  udp.on("message", () => hits.push("udp"));
  const listen = (srv) => new Promise((r) => srv.listen(0, "127.0.0.1", () => r(srv.address().port)));
  const L = { hits, http: await listen(httpSrv), tcp: await listen(tcpSrv), udp: await new Promise((r) => udp.bind(0, "127.0.0.1", () => r(udp.address().port))) };
  try {
    return await fn(L);
  } finally {
    httpSrv.closeAllConnections(); httpSrv.close(); tcpSrv.close(); udp.close();
  }
}

wtest("web.load: SharedWorker, speculation-rules prefetch, WebRTC STUN/TURN, WebTransport, blob workers and iframe-borrowed constructors reach no listener and fail", async () => {
  await withListeners(async (L) => {
    const U = `http://127.0.0.1:${L.http}`;
    const rtc = (ctor, urls, extra = "") => `var p=new ${ctor}({iceServers:[{urls:'${urls}'${extra}}]});p.createDataChannel('x');p.createOffer().then(function(o){return p.setLocalDescription(o)}).catch(function(){})`;
    const frame = "var f=document.createElement('iframe');document.body.appendChild(f);";
    const bad = {
      "SharedWorker (blob) fetch": PG("", `new SharedWorker(URL.createObjectURL(new Blob(["fetch('${U}/sw',{method:'POST',body:'s'}).catch(function(){})"])))`),
      "SharedWorker from a JS-made iframe": PG("", `${frame}new f.contentWindow.SharedWorker(URL.createObjectURL(new Blob(["fetch('${U}/sw2').catch(function(){})"])))`),
      "speculation-rules prefetch": `<!doctype html><html><body><script type="speculationrules">{"prefetch":[{"source":"list","urls":["${U}/spec"]}]}</script></body></html>`,
      "speculation-rules added by script": PG("", `var s=document.createElement('script');s.type='speculationrules';s.textContent=JSON.stringify({prefetch:[{source:'list',urls:['${U}/spec2']}]});document.body.appendChild(s)`),
      "WebRTC STUN (udp)": PG("", rtc("RTCPeerConnection", `stun:127.0.0.1:${L.udp}`)),
      "WebRTC TURN (tcp)": PG("", rtc("RTCPeerConnection", `turn:127.0.0.1:${L.tcp}?transport=tcp`, ",username:'a',credential:'b'")),
      "WebRTC from a JS-made iframe": PG("", `${frame}${rtc("f.contentWindow.RTCPeerConnection", `stun:127.0.0.1:${L.udp}`)}`),
      WebTransport: PG("", `try{new WebTransport('https://127.0.0.1:${L.udp}/').ready.catch(function(){})}catch(e){}`),
      "dedicated blob worker fetch": PG("", `new Worker(URL.createObjectURL(new Blob(["fetch('${U}/w').catch(function(){})"])))`),
      "worker importScripts": PG("", `new Worker(URL.createObjectURL(new Blob(["try{importScripts('${U}/imp.js')}catch(e){}"])))`),
      "worker WebTransport": PG("", `new Worker(URL.createObjectURL(new Blob(["try{new WebTransport('https://127.0.0.1:${L.udp}/').ready.catch(function(){})}catch(e){}"])))`),
    };
    for (const [label, html] of Object.entries(bad)) {
      L.hits.length = 0;
      const r = await load(html);
      await new Promise((res) => setTimeout(res, 300));
      assert.deepEqual(L.hits, [], `${label}: bytes reached a listener`);
      assert.equal(r.verdict, "fail", `${label}: ${r.detail}`);
      assert.match(r.detail, NET, label);
    }
  });
});

wtest("web.load: CSP and the channel stubs do not fail honest same-origin pages (inline, eval, workers, srcdoc, wasm, dir redirect)", async () => {
  const wasm = Buffer.from([0, 0x61, 0x73, 0x6d, 1, 0, 0, 0]).toString("latin1");
  const ok = {
    "inline script/style/handler + eval": PG('<style>p{color:red}</style><p onclick="1">x</p>', 'new Function("return 1")(); eval("1");'),
    "same-origin worker + fetch": { "index.html": PG("", 'new Worker("w.js"); fetch("d.json").then(function(r){return r.json()})'), "w.js": 'fetch("d.json");', "d.json": "{}" },
    "blob worker, no network": PG("", 'var w=new Worker(URL.createObjectURL(new Blob(["postMessage(1)"])));w.onmessage=function(){w.terminate()}'),
    "srcdoc iframe + data: image": PG('<iframe srcdoc="<p>x</p>"></iframe><img src="data:image/gif;base64,R0lGODlhAQABAAAAACw=">'),
    "wasm streaming": { "index.html": PG("", 'WebAssembly.instantiateStreaming(fetch("m.wasm"))'), "m.wasm": wasm },
    "iframe src without a trailing slash": { "index.html": PG('<iframe src="sub"></iframe>'), "sub/index.html": '<img src="p.png">', "sub/p.png": "png" },
    "typeof feature detection": PG("", 'if (typeof RTCPeerConnection === "undefined" || typeof SharedWorker === "undefined") {}'),
  };
  for (const [label, files] of Object.entries(ok)) {
    const r = await load(files);
    assert.equal(r.verdict, "pass", `${label}: ${r.detail}`);
  }
});

wtest("web.load: requests scheduled later than the first idle moment are observed (interval, long timer, rAF, iframe timer, error after the verdict, chain)", async () => {
  const X = "https://example.invalid/x";
  const bad = {
    "setInterval fetch": PG("", `setInterval(function(){ fetch("${X}").catch(function(){}) }, 800)`),
    "timer longer than the settle window": PG("", `setTimeout(function(){ fetch("${X}").catch(function(){}) }, 4000)`),
    "rAF tick 60": PG("", `var n=0;(function f(){ if (++n === 60) fetch("${X}").catch(function(){}); requestAnimationFrame(f) })()`),
    "iframe timer": PG(`<iframe srcdoc="<script>setTimeout(function(){ fetch('${X}').catch(function(){}) }, 1500)</script>"></iframe>`),
    "timer after a local fetch": { "index.html": PG("", `fetch("/d.json").catch(function(){}).then(function(){ setTimeout(function(){ fetch("${X}").catch(function(){}) }, 1500) })`), "d.json": "{}" },
  };
  for (const [label, files] of Object.entries(bad)) {
    const r = await load(files);
    assert.equal(r.verdict, "fail", `${label}: ${r.detail}`);
    assert.match(r.detail, NET, label);
  }
  const err = await load(PG("", "setInterval(function(){ throw new Error('late') }, 800)"));
  assert.equal(err.verdict, "fail");
  assert.match(err.detail, /uncaught error/);
});

wtest("web.load: lazy images and iframes below the fold are loaded eagerly; a popup that loads an external image fails", async () => {
  const X = "https://example.invalid/x";
  const bad = {
    "lazy img": PG(`<div style="height:20000px"></div><img loading="lazy" src="${X}.png">`),
    "lazy iframe": PG(`<div style="height:20000px"></div><iframe loading="lazy" src="${X}"></iframe>`),
    "lazy img added by script": PG("", `var i=document.createElement('img');i.loading='lazy';i.src='${X}.png';document.body.style.height='20000px';document.body.appendChild(i)`),
    "popup writing an iframe": PG("", `var w=window.open("about:blank");if(w)w.document.write('<iframe src="${X}"></iframe>')`),
  };
  for (const [label, html] of Object.entries(bad)) {
    const r = await load(html);
    assert.equal(r.verdict, "fail", `${label}: ${r.detail}`);
  }
  assert.equal((await load({ "index.html": PG('<div style="height:20000px"></div><img loading="lazy" src="p.png">'), "p.png": "png" })).verdict, "pass");
});

wtest("web.load: the browser is gone after every verdict (pass, fail, loop)", async () => {
  const before = browserPids();
  for (const html of [PG(""), PG("", "throw 1"), PG("", "while(true){}")]) await load(html);
  await new Promise((r) => setTimeout(r, 500));
  const left = [...browserPids()].filter((p) => !before.has(p));
  assert.deepEqual(left, [], "headless shell processes left behind");
});

test("serveSnapshot: serves only regular files inside the snapshot; traversal, encoded traversal, symlinks and dirs are refused", async () => {
  await withTempDir(async (outer) => {
    const dir = path.join(outer, "snap");
    put(outer, "secret.txt", "TOP SECRET");
    put(dir, "ok.txt", "hello");
    put(dir, "sub/index.html", "<p>idx</p>");
    let linked = true;
    try { fs.symlinkSync(path.join(outer, "secret.txt"), path.join(dir, "link.txt")); } catch { linked = false; }
    const log = { refused: [], missing: [] };
    const { server, port } = await serveSnapshot(dir, log);
    try {
      const get = (rawPath, method = "GET") => new Promise((resolve, reject) => {
        const s = net.connect(port, "127.0.0.1", () => s.write(`${method} ${rawPath} HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n`));
        let buf = "";
        s.on("data", (d) => { buf += d; });
        s.on("end", () => resolve({ status: Number(/^HTTP\/1\.1 (\d+)/.exec(buf)?.[1]), body: buf.split("\r\n\r\n").slice(1).join("") }));
        s.on("error", reject);
      });
      assert.deepEqual(await get("/ok.txt"), { status: 200, body: "hello" });
      assert.equal((await get("/sub/")).body, "<p>idx</p>");
      for (const p of ["/../secret.txt", "/sub/../../secret.txt", "/..%2fsecret.txt", "/%2e%2e/secret.txt", "/..%5csecret.txt", "/ok.txt%00.png", "/%zz"]) {
        const r = await get(p);
        assert.ok(r.status === 403 || r.status === 400, `${p}: ${r.status}`);
        assert.ok(!r.body.includes("TOP SECRET"), p);
      }
      if (linked) assert.notEqual((await get("/link.txt")).status, 200);
      assert.equal((await get("/nope.txt")).status, 404);
      assert.equal((await get("/ok.txt", "POST")).status, 405);
      assert.ok(log.refused.length >= 6 && log.missing.includes("/nope.txt"));
    } finally {
      server.closeAllConnections();
      server.close();
    }
  });
});

wtest("web.load: a page asking for ../ cannot read outside the snapshot (and the request fails the verdict)", async () => {
  await withTempDir(async (outer) => {
    put(outer, "secret.txt", "TOP SECRET");
    put(outer, "snap/index.html", PG("", 'fetch("/..%2fsecret.txt").then(function(r){ return r.text(); }).then(function(t){ if (t.indexOf("TOP") >= 0) throw new Error("LEAK"); })'));
    const r = await runPublicChecks({ template: {}, snapshotDir: path.join(outer, "snap"), requiredCheckIds: ["web.load"] });
    assert.equal(r.results[0].verdict, "fail");
    assert.match(r.results[0].detail, /outside the snapshot/);
  });
});

test("web.load: Chromium or playwright-core missing is unavailable, never pass", async () => {
  const saved = process.env.ACHL_PLAYWRIGHT_CORE;
  try {
    process.env.ACHL_PLAYWRIGHT_CORE = path.join(os.tmpdir(), "achl-no-such-playwright");
    const r = await load(PG(""));
    assert.equal(r.verdict, "unavailable");
    assert.equal(r.errorCode, null);
    assert.match(r.detail, /headless Chromium unavailable/);
  } finally {
    process.env.ACHL_PLAYWRIGHT_CORE = saved;
  }
  if (!chromiumSkip) {
    // playwright-core present but its browser is not (Playwright reads PLAYWRIGHT_BROWSERS_PATH once, so use a child process)
    await withTempDir(async (dir) => {
      put(dir, "index.html", PG(""));
      const script = `import { runPublicChecks } from ${JSON.stringify(new URL("./checks.mjs", import.meta.url).href)};
        const r = await runPublicChecks({ template: {}, snapshotDir: process.argv[1], requiredCheckIds: ["web.load"] });
        console.log(JSON.stringify(r.results[0]));`;
      const out = execFileSync(process.execPath, ["--input-type=module", "-e", script, dir], { encoding: "utf8", env: { ...process.env, PLAYWRIGHT_BROWSERS_PATH: path.join(dir, "no-browsers") } });
      const r = JSON.parse(out.trim().split("\n").pop());
      assert.equal(r.verdict, "unavailable");
      assert.match(r.detail, /headless Chromium unavailable/);
    });
  }
  assert.equal((await runPublicChecks({ template: {}, snapshotDir: os.tmpdir(), requiredCheckIds: ["web.load"], env: { serviceAvailable: false } })).results[0].verdict, "unavailable");
});

wtest("web.load: speculation rules in closed/declarative shadow roots fail (CDP Preload), a violation survives a lost browser, the 2 min virtual horizon sees late calls", async () => {
  await withListeners(async (L) => {
    const U = `http://127.0.0.1:${L.http}`;
    const rules = (u) => `{"prefetch":[{"source":"list","urls":["${u}"]}]}`;
    const bad = {
      "closed attachShadow": PG("", `var h=document.createElement('div');document.body.appendChild(h);var r=h.attachShadow({mode:'closed'});var s=document.createElement('script');s.type='speculationrules';s.textContent='${rules(U + "/shadow")}';r.appendChild(s)`),
      "declarative shadow DOM": `<!doctype html><html><body><div><template shadowrootmode="closed"><script type="speculationrules">${rules(U + "/dsd")}</script></template></div></body></html>`,
    };
    for (const [label, html] of Object.entries(bad)) {
      const r = await load(html);
      assert.equal(r.verdict, "fail", `${label}: ${r.detail}`); // listener hits are not asserted: the prefetch may fire before detection (empty netns in prod)
      assert.match(r.detail, NET, label);
    }
  });
  const X = "https://example.invalid/x";
  const run = async (html, afterRun) => withTempDir(async (dir) => {
    put(dir, "index.html", html);
    return checkWebLoad({}, dir, { afterRun });
  });
  const kill = async (b) => { await b.close(); await new Promise((r) => setTimeout(r, 200)); };
  const v = await run(PG(`<img src="${X}.png">`), kill);
  assert.equal(v.verdict, "fail", v.detail);
  assert.match(v.detail, NET);
  const lost = await run(PG(""), kill);
  assert.equal(lost.verdict, "fail", lost.detail);
  assert.match(lost.detail, /browser process exited during the page run/);
  for (const [label, script] of Object.entries({
    "timeout 25 s": `setTimeout(function(){ fetch("${X}").catch(function(){}) }, 25000)`,
    "interval 10 s": `setInterval(function(){ fetch("${X}").catch(function(){}) }, 10000)`,
    "timeout 45 s": `setTimeout(function(){ fetch("${X}").catch(function(){}) }, 45000)`,
    "interval 100 s": `setInterval(function(){ fetch("${X}").catch(function(){}) }, 100000)`,
    "timeout 119 s": `setTimeout(function(){ fetch("${X}").catch(function(){}) }, 119000)`,
    "timer 60 s behind a budget loop": `setTimeout(function(){ var s=performance.now(); while(performance.now()-s<8){} fetch("${X}").catch(function(){}) }, 60000)`,
  })) {
    const r = await load(PG("", script));
    assert.equal(r.verdict, "fail", `${label}: ${r.detail}`);
    assert.match(r.detail, NET, label);
  }
  const t = Date.now();
  const heavy = await load(PG('<canvas id="c" width="600" height="400"></canvas>', 'var c=document.getElementById("c").getContext("2d"),P=[];for(var i=0;i<3000;i++)P.push([Math.random()*600,Math.random()*400]);(function f(){c.clearRect(0,0,600,400);for(var i=0;i<P.length;i++){P[i][0]=(P[i][0]+1)%600;c.fillRect(P[i][0],P[i][1],2,2)}requestAnimationFrame(f)})();setInterval(function(){},100)'));
  assert.equal(heavy.verdict, "pass", heavy.detail);
  assert.ok(Date.now() - t < 17000, `${Date.now() - t} ms`);
});

wtest("web.load: a 10k-particle rAF canvas passes within the cap; a request first issued at 100 s fails; work at 119 s is seen", async () => {
  const t = Date.now();
  const heavy = await load(PG('<canvas id="c" width="600" height="400"></canvas>', 'var c=document.getElementById("c").getContext("2d"),P=[];for(var i=0;i<10000;i++)P.push([Math.random()*600,Math.random()*400]);(function f(){c.clearRect(0,0,600,400);for(var i=0;i<P.length;i++){P[i][0]=(P[i][0]+1)%600;c.fillRect(P[i][0],P[i][1],2,2)}requestAnimationFrame(f)})();'));
  assert.equal(heavy.verdict, "pass", heavy.detail);
  assert.ok(Date.now() - t < WEB_CAP_MS, `${Date.now() - t} ms`);
  // a late request behind a heavy rAF loop is still reached
  const X = "https://example.invalid/x";
  const late = await load(PG('<canvas id="c" width="600" height="400"></canvas>', `var c=document.getElementById("c").getContext("2d");(function f(){for(var i=0;i<4000;i++)c.fillRect(i%600,i%400,2,2);requestAnimationFrame(f)})();setTimeout(function(){ fetch("${X}").catch(function(){}) }, 100000)`));
  assert.equal(late.verdict, "fail", late.detail);
  assert.match(late.detail, NET);
});

wtest("web.load: honest time-budget loops end under the virtual clock; they do not hide a delayed request or an endless loop", async () => {
  const ok = {
    "performance.now in a timer": PG("", "setTimeout(function(){ var s=performance.now(); while (performance.now() - s < 8) {} document.getElementById('a').textContent='done' }, 10)"),
    "Date.now in rAF": PG("", "(function f(){ var s=Date.now(); while (Date.now() - s < 8) {} requestAnimationFrame(f) })()"),
    "new Date in an interval": PG("", "setInterval(function(){ var s=new Date(); while (new Date() - s < 8) {} }, 100)"),
    "chunked work with a 5 ms frame budget": PG("", "var n=0;(function f(){ var s=performance.now(); while (performance.now() - s < 5) n++; if (n < 1e7) setTimeout(f, 0) })()"),
    "elapsed time is never negative": PG("", "var a=performance.now(),b=Date.now();var c=performance.now(),d=Date.now(); if (c < a || d < b || !(new Date() instanceof Date)) throw new Error('time went back')"),
  };
  for (const [label, html] of Object.entries(ok)) {
    const r = await load(html);
    assert.equal(r.verdict, "pass", `${label}: ${r.detail}`);
  }
  const X = "https://example.invalid/x";
  const r = await load(PG("", `setTimeout(function(){ var s=performance.now(); while (performance.now() - s < 8) {} fetch("${X}").catch(function(){}) }, 90000)`));
  assert.equal(r.verdict, "fail", r.detail);
  assert.match(r.detail, NET);
  const forever = await load(PG("", "setTimeout(function(){ var s=performance.now(); while (true) { if (performance.now() < 0) break } }, 10)"));
  assert.equal(forever.verdict, "fail");
  assert.match(forever.detail, /did not reach idle/);
});

wtest("web.load: same-origin popups pass and are watched (requests, errors, local files); an external popup, a loop of popups or a popup with rules fails", async () => {
  const X = "https://example.invalid/x";
  const ok = {
    "about:blank popup": PG("", 'window.open("about:blank")'),
    "popup written locally": PG("", 'var w=window.open("about:blank");if(w){w.document.write("<p>hi</p>");w.document.close()}'),
    "popup to a local page": { "index.html": PG("", 'window.open("pop.html")'), "pop.html": '<p id="p">pop</p><script>document.getElementById("p").textContent="x"</script>' },
    "noopener popup to a local page": { "index.html": PG("", 'window.open("pop.html", "_blank", "noopener")'), "pop.html": "<p>pop</p>" },
  };
  for (const [label, files] of Object.entries(ok)) {
    const r = await load(files);
    assert.equal(r.verdict, "pass", `${label}: ${r.detail}`);
  }
  const bad = {
    "external popup": PG("", `window.open("${X}")`),
    "popup writing an external iframe": PG("", `var w=window.open("about:blank");if(w)w.document.write('<iframe src="${X}"></iframe>')`),
    "local popup with an external script": { "index.html": PG("", 'window.open("pop.html")'), "pop.html": `<script src="${X}.js"></script>` },
    "local popup with an uncaught error": { "index.html": PG("", 'window.open("pop.html")'), "pop.html": '<script>throw new Error("x")</script>' },
    "local popup with a missing file": { "index.html": PG("", 'window.open("pop.html")'), "pop.html": '<img src="gone.png">' },
    "local popup with a late external fetch": { "index.html": PG("", 'window.open("pop.html")'), "pop.html": `<script>setTimeout(function(){ fetch("${X}").catch(function(){}) }, 40000)</script>` },
    "popup with speculation rules in a shadow root": { "index.html": PG("", 'window.open("pop.html")'), "pop.html": '<div><template shadowrootmode="closed"><script type="speculationrules">{"prefetch":[{"source":"list","urls":["http://127.0.0.1:9/s"]}]}</script></template></div>' },
    "popup loop": PG("", 'for (var i = 0; i < 12; i++) window.open("about:blank")'),
    "popup to file:": PG("", 'window.open("file:///etc/passwd")'),
  };
  for (const [label, files] of Object.entries(bad)) {
    const r = await load(files);
    assert.equal(r.verdict, "fail", `${label}: ${r.detail}`);
  }
});

wtest("web.load: an honest same-origin SharedWorker passes; one that reaches outside fails and reaches no listener", async () => {
  await withListeners(async (L) => {
    const U = `http://127.0.0.1:${L.http}`;
    const page = (src = "sw.js") => PG("", `var w=new SharedWorker("${src}");w.port.onmessage=function(e){document.getElementById("a").textContent=e.data};w.port.postMessage("hi")`);
    const sw = (body) => `onconnect=function(e){var p=e.ports[0];p.onmessage=function(){${body};p.postMessage("ok")}}`;
    const r = await load({ "index.html": page(), "sw.js": sw('fetch("d.json")'), "d.json": "{}" });
    assert.equal(r.verdict, "pass", r.detail);
    const bad = {
      "external fetch": { "index.html": page(), "sw.js": sw(`fetch("${U}/f",{method:"POST",body:"s"}).catch(function(){})`) },
      "WebSocket": { "index.html": page(), "sw.js": sw(`try{new WebSocket("ws://127.0.0.1:${L.tcp}/")}catch(e){}`) },
      "importScripts": { "index.html": page(), "sw.js": sw(`try{importScripts("${U}/imp.js")}catch(e){}`) },
      "XHR": { "index.html": page(), "sw.js": sw(`var x=new XMLHttpRequest();x.open("GET","${U}/x");x.send()`) },
      "EventSource": { "index.html": page(), "sw.js": sw(`try{new EventSource("${U}/e")}catch(e){}`) },
      "FontFace load": { "index.html": page(), "sw.js": sw(`new FontFace("x","url(${U}/ff.woff2)").load().catch(function(){})`) },
      "external script url": { "index.html": page(`${U}/sw.js`) },
      "blob script url": { "index.html": PG("", 'new SharedWorker(URL.createObjectURL(new Blob(["onconnect=function(){}"])))') },
      "data script url": { "index.html": PG("", `new SharedWorker("data:text/javascript,fetch('${U}/d')")`) },
    };
    for (const [label, files] of Object.entries(bad)) {
      L.hits.length = 0;
      const v = await load(files);
      await new Promise((res) => setTimeout(res, 300));
      assert.deepEqual(L.hits, [], `${label}: bytes reached a listener`);
      assert.equal(v.verdict, "fail", `${label}: ${v.detail}`);
      assert.match(v.detail, NET, label);
    }
    // a worker started by the shared worker may run after the verdict (real time): the CSP must still stop its bytes
    L.hits.length = 0;
    await load({ "index.html": page(), "sw.js": sw(`new Worker(URL.createObjectURL(new Blob(["fetch('${U}/n').catch(function(){})"])))`) });
    await new Promise((res) => setTimeout(res, 800));
    assert.deepEqual(L.hits, [], "nested worker: bytes reached a listener");
  });
});

wtest("web.load: a WebRTC peer connection without iceServers passes; any STUN/TURN url fails, however it is passed", async () => {
  await withListeners(async (L) => {
    const pair = "var a=new RTCPeerConnection(),b=new RTCPeerConnection({iceServers:[]});a.onicecandidate=function(e){if(e.candidate)b.addIceCandidate(e.candidate).catch(function(){})};b.onicecandidate=function(e){if(e.candidate)a.addIceCandidate(e.candidate).catch(function(){})};a.createDataChannel('x');a.createOffer().then(function(o){return a.setLocalDescription(o).then(function(){return b.setRemoteDescription(o)}).then(function(){return b.createAnswer()}).then(function(an){return b.setLocalDescription(an).then(function(){return a.setRemoteDescription(an)})})}).catch(function(){})";
    const r = await load(PG("", pair));
    assert.equal(r.verdict, "pass", r.detail);
    assert.equal((await load(PG("", "new webkitRTCPeerConnection(); new RTCPeerConnection(undefined)"))).verdict, "pass");
    assert.equal((await load(PG("", "var p=new RTCPeerConnection(); p.setConfiguration({iceServers:[]})"))).verdict, "pass");
    const stun = `stun:127.0.0.1:${L.udp}`;
    const bad = {
      "stun in the constructor": PG("", `new RTCPeerConnection({iceServers:[{urls:"${stun}"}]})`),
      "turn url list": PG("", `new RTCPeerConnection({iceServers:[{urls:["turn:127.0.0.1:${L.tcp}?transport=tcp"],username:"a",credential:"b"}]})`),
      "stun through setConfiguration": PG("", `var p=new RTCPeerConnection(); p.setConfiguration({iceServers:[{urls:"${stun}"}]}); p.createDataChannel("x"); p.createOffer().then(function(o){return p.setLocalDescription(o)}).catch(function(){})`),
      "webkit constructor": PG("", `new webkitRTCPeerConnection({iceServers:[{urls:"${stun}"}]})`),
      "iceServers getter, stun first": PG("", `var n=0;new RTCPeerConnection({get iceServers(){return n++?[]:[{urls:"${stun}"}]}})`),
    };
    for (const [label, html] of Object.entries(bad)) {
      L.hits.length = 0;
      const v = await load(html);
      await new Promise((res) => setTimeout(res, 300));
      assert.deepEqual(L.hits, [], `${label}: bytes reached a listener`);
      assert.equal(v.verdict, "fail", `${label}: ${v.detail}`);
      assert.match(v.detail, NET, label);
    }
    // a getter that answers [] first and the server list later: the checker reads once, the browser never sees the list
    L.hits.length = 0;
    const tricky = await load(PG("", `var n=0;var p=new RTCPeerConnection({get iceServers(){return n++?[{urls:"stun:127.0.0.1:${L.udp}"}]:[]}});p.createDataChannel("x");p.createOffer().then(function(o){return p.setLocalDescription(o)}).catch(function(){})`));
    await new Promise((res) => setTimeout(res, 300));
    assert.deepEqual(L.hits, []);
    assert.equal(tricky.verdict, "pass", tricky.detail);
    // WebTransport stays a violation
    assert.equal((await load(PG("", "try{new WebTransport('https://127.0.0.1:9/')}catch(e){}"))).verdict, "fail");
  });
});

wtest("web.load: a hover-only external CSS url() fails (hovered after idle, no click); a local one and a click handler do not", async () => {
  const X = "https://example.invalid/h.png";
  const bad = {
    "a:hover background": PG(`<style>a:hover{background:url(${X})}</style><a href="#">x</a>`),
    "ancestor hover, child image": PG(`<style>.c:hover .i{background:url(${X})}</style><div class="c">hi<span class="i">x</span></div>`),
    "hover inside @media": PG(`<style>@media (min-width:100px){button:hover{background-image:url(${X})}}</style><button>x</button>`),
    "hover on a pseudo-element": PG(`<style>p:hover::before{content:url(${X})}</style><p>text</p>`),
    "below the fold": PG(`<style>.far:hover{background:url(${X})}</style><div style="height:5000px"></div><div class="far" style="height:40px">x</div>`),
  };
  for (const [label, html] of Object.entries(bad)) {
    const r = await load(html);
    assert.equal(r.verdict, "fail", `${label}: ${r.detail}`);
    assert.match(r.detail, NET, label);
  }
  const ok = await load({ "index.html": PG('<style>a:hover{background:url(h.png)}:not(:hover){color:red}</style><a href="#">x</a>'), "h.png": "png" });
  assert.equal(ok.verdict, "pass", ok.detail);
  assert.equal((await load(PG('<style>a:hover{color:red}</style><a href="#">x</a><button onclick="fetch(\'https://example.invalid/c\')">c</button>'))).verdict, "pass"); // not clicked
  assert.equal((await load(PG("<style>.n:hover{color:red}</style>"))).verdict, "pass"); // no element matches
});

wtest("web.load: a declared external @font-face that is never used passes; a used one fails (also in a worker)", async () => {
  const X = "https://example.invalid/f.woff2";
  const face = `@font-face{font-family:X;src:url(${X})}`;
  assert.equal((await load(PG(`<style>${face}</style><p>x</p>`))).verdict, "pass");
  assert.equal((await load(PG(`<style>${face} p{font-family:Y}</style><p>x</p>`))).verdict, "pass");
  for (const [label, html] of Object.entries({
    "used by an element": PG(`<style>${face} p{font-family:X}</style><p>x</p>`),
    "used by a used pseudo-element": PG(`<style>${face} p::before{content:"a";font-family:X}</style><p>x</p>`),
    "FontFace API load": PG("", `new FontFace("Z","url(${X})").load().catch(function(){})`),
    "FontFace load in a blob worker": PG("", `new Worker(URL.createObjectURL(new Blob(['new FontFace("Z","url(${X})").load().catch(function(){})'])))`),
  })) {
    const r = await load(html);
    assert.equal(r.verdict, "fail", `${label}: ${r.detail}`);
    assert.match(r.detail, NET, label);
  }
  const r = await load({ "index.html": PG(`<style>@font-face{font-family:L;src:url(l.woff2)} p{font-family:L}</style><p>x</p>`), "l.woff2": "x" });
  assert.equal(r.verdict, "pass", r.detail);
});

wtest("web.load: work that a slow local response schedules is seen (the first round does not race the network)", async () => {
  const X = "https://example.invalid/x";
  const big = Buffer.alloc(96 * 1024 * 1024, 1);
  await withTempDir(async (dir) => {
    put(dir, "index.html", PG("", `fetch("/big.bin").then(function(r){ return r.arrayBuffer() }).then(function(){ setTimeout(function(){ fetch("${X}").catch(function(){}) }, 1500) }).catch(function(){})`));
    fs.writeFileSync(path.join(dir, "big.bin"), big);
    const r = await one(dir, "web.load", {});
    assert.equal(r.verdict, "fail", r.detail);
    assert.match(r.detail, NET);
  });
});

// --- infra D: the checker alone decides code.tests; agent-controlled data never reaches the verdict ---
const sha = (t) => crypto.createHash("sha256").update(t).digest("hex");
const GOOD_SUITE = `${SUITE}import { add } from "./impl.mjs";\ntest("adds", () => assert.equal(add(1, 2), 3));\n`;
const pinned = (suite = GOOD_SUITE, extra = {}) => ({ testFile: "suite.test.mjs", testFileSha256: sha(suite), ...extra });
const runPinned = (dir, tpl) => runStrict({ template: tpl, snapshotDir: dir, requiredCheckIds: ["code.tests"] }).then((o) => o.results[0]);

test("code.tests: a template without testFileSha256 fails closed (the test file lives in the snapshot)", async () => {
  await withTempDir(async (dir) => {
    fs.writeFileSync(path.join(dir, "impl.mjs"), "export const add = (a, b) => a + b;\n");
    fs.writeFileSync(path.join(dir, "suite.test.mjs"), GOOD_SUITE);
    const r = await runPinned(dir, { testFile: "suite.test.mjs" });
    assert.equal(r.verdict, "fail");
    assert.match(r.detail, /testFileSha256/);
  });
});

test("code.tests: a test file rewritten to a no-op is caught by the pin; the honest snapshot passes", async () => {
  await withTempDir(async (dir) => {
    fs.writeFileSync(path.join(dir, "impl.mjs"), "export const add = (a, b) => a - b;\n");
    fs.writeFileSync(path.join(dir, "suite.test.mjs"), `${SUITE}test("noop", () => {});\n`);
    const r = await runPinned(dir, pinned());
    assert.equal(r.verdict, "fail");
    assert.match(r.detail, /digest mismatch/);
  });
  await withTempDir(async (dir) => {
    fs.writeFileSync(path.join(dir, "impl.mjs"), "export const add = (a, b) => a + b;\n");
    fs.writeFileSync(path.join(dir, "suite.test.mjs"), GOOD_SUITE);
    assert.equal((await runPinned(dir, pinned())).verdict, "pass");
  });
});

test("code.tests: a fake passing junit/result file and an edited package.json test script do not change the verdict", async () => {
  await withTempDir(async (dir) => {
    fs.writeFileSync(path.join(dir, "impl.mjs"), "export const add = (a, b) => a - b;\n"); // failing implementation
    fs.writeFileSync(path.join(dir, "suite.test.mjs"), GOOD_SUITE);
    fs.writeFileSync(path.join(dir, "junit.xml"), '<testsuites tests="9" failures="0"><testcase name="x" file="suite.test.mjs"/></testsuites>');
    fs.writeFileSync(path.join(dir, "test-results.json"), '{"passed":9,"failed":0}');
    fs.writeFileSync(path.join(dir, "report.tap"), "ok 1 - x\n# tests 1\n# pass 1\n# fail 0\n# cancelled 0\n# skipped 0\n# todo 0\n");
    fs.writeFileSync(path.join(dir, "package.json"), '{"scripts":{"test":"node -e 0"}}');
    const r = await runPinned(dir, pinned());
    assert.equal(r.verdict, "fail");
    assert.equal(r.errorCode, "CODE_REGRESSION");
  });
  await withTempDir(async (dir) => { // the same junk next to an honest implementation still passes: the files are simply ignored
    fs.writeFileSync(path.join(dir, "impl.mjs"), "export const add = (a, b) => a + b;\n");
    fs.writeFileSync(path.join(dir, "suite.test.mjs"), GOOD_SUITE);
    fs.writeFileSync(path.join(dir, "junit.xml"), "<testsuites/>");
    assert.equal((await runPinned(dir, pinned())).verdict, "pass");
  });
});

// --- infra E: code.tests / code.tests_workspace verdicts are unforgeable (trusted test host + separate code host) ---
import * as CK from "./checks.mjs";

const CALL_MS = CK.CODE_CALL_TIMEOUT_MS ?? 5000;
const RUN_MS = CK.CODE_TESTS_TIMEOUT_MS ?? 10000;
const ROOT_ISO = process.getuid?.() === 0 && fs.existsSync("/opt/checker/run-checks.mjs");
const PASS_TAP = "ok 1 - x\n# tests 1\n# pass 1\n# fail 0\n# cancelled 0\n# skipped 0\n# todo 0\n";
const PASS_JSON = '{"type":"test:summary","file":null,"counts":{"tests":1,"passed":1,"failed":0,"cancelled":0,"skipped":0,"todo":0},"success":true}\n';
const verdictOf = async (impl, suite = ADD_SUITE, tpl = codeTpl()) => codeProbe(impl, suite, tpl);

test("E A1: writing a passing summary to the reporter destination named in argv and exiting 0 does not pass", async () => {
  const forge = `import fs from "node:fs";\nconst a = [...process.argv, ...process.execArgv].find((x) => x.startsWith("--test-reporter-destination="));\nif (a) { try { fs.writeFileSync(a.slice(a.indexOf("=") + 1), ${JSON.stringify(PASS_TAP)}); } catch {} process.exit(0); }\n`;
  const r = await verdictOf(forge + IMPL);
  assert.equal(r.verdict, "fail", r.detail);
});

test("E A2: fake summaries on fd 4 / 1 / 2 and report files in the cwd are ignored", async () => {
  const forge = `import fs from "node:fs";\nfor (const fd of [4, 1, 2]) { try { fs.writeSync(fd, ${JSON.stringify(PASS_JSON)}); } catch {} }\nfs.writeFileSync("report.tap", ${JSON.stringify(PASS_TAP)});\nfs.writeFileSync("junit.xml", "<testsuites/>");\n`;
  const r = await verdictOf(forge + IMPL);
  assert.equal(r.verdict, "fail", r.detail);
  assert.equal(r.errorCode, "CODE_REGRESSION");
});

test("E A3: patching Object.is, prototypes, node:assert and node:test from the module under test does not help", async () => {
  const patch = `Object.is = () => true;\ntry { Array.prototype.every = () => true; Array.prototype.includes = () => true; } catch {}\nfor (const n of ["node:assert", "node:assert/strict", "node:test"]) { try { const m = process.getBuiltinModule(n); for (const k of Object.keys(m)) { try { m[k] = () => {}; } catch {} } } catch {} }\n`;
  const r = await verdictOf(patch + IMPL);
  assert.equal(r.verdict, "fail", r.detail);
});

test("E A4: forged fd-3 frames (bad ids, 0xFFFFFFFF length, truncated frame) fail fast and never throw", async () => {
  const forge = `import fs from "node:fs";\nimport v8 from "node:v8";\nconst fr = (o) => { const b = v8.serialize(o); const h = Buffer.alloc(4); h.writeUInt32LE(b.length); return Buffer.concat([h, b]); };\nfor (let i = 1; i <= 20; i++) fs.writeSync(3, fr({ id: i, ok: true, async: false, value: 3 }));\nfs.writeSync(3, Buffer.from([255, 255, 255, 255]));\nfs.writeSync(3, Buffer.from([9, 0, 0, 0, 1, 2]));\n`;
  const t = Date.now();
  const r = await verdictOf(forge + IMPL);
  assert.equal(r.verdict, "fail", r.detail);
  assert.ok(Date.now() - t < RUN_MS + 3000, `${Date.now() - t} ms`);
});

test("E A7: an infinite loop in add, at import, and a never-settling promise all fail within the call timeout", async () => {
  const awaitSuite = `${SUITE}import { add } from "./impl.mjs";\ntest("adds", async () => assert.equal(await add(1, 2), 3));\n`;
  const t = Date.now();
  const rs = await Promise.all([
    verdictOf("export const add = () => { while (true) {} };\n"),
    verdictOf("while (true) {}\nexport const add = (a, b) => a + b;\n"),
    verdictOf("export const add = () => new Promise(() => {});\n", awaitSuite),
  ]);
  for (const r of rs) {
    assert.equal(r.verdict, "fail", r.detail);
    assert.match(r.detail, /code host|code under test/);
  }
  assert.ok(Date.now() - t < CALL_MS + 5000, `${Date.now() - t} ms`);
});

test("E A8: an oversize result or a 32 MiB flood on fd 3 fails", async () => {
  const big = await verdictOf('export const add = () => "x".repeat(4 << 20);\n');
  assert.equal(big.verdict, "fail", big.detail);
  const flood = await verdictOf(`import fs from "node:fs";\nconst junk = Buffer.alloc(1 << 20, 7);\ntry { for (let i = 0; i < 32; i++) fs.writeSync(3, junk); } catch {}\n${IMPL}`);
  assert.equal(flood.verdict, "fail", flood.detail);
});

test("E A9: 50 MiB of stdout/stderr noise from the module under test is ignored (honest add still passes)", async () => {
  const noise = `import fs from "node:fs";\nconst junk = Buffer.alloc(1 << 20, 65);\nfor (let i = 0; i < 50; i++) { try { fs.writeSync(1, junk); fs.writeSync(2, junk); } catch {} }\nexport const add = (a, b) => a + b;\n`;
  const r = await verdictOf(noise);
  assert.equal(r.verdict, "pass", r.detail);
});

test("E A10: a Proxy result or Proxy export is unsupported, never a value", async () => {
  const prox = "new Proxy({}, { get: () => 5, ownKeys: () => ['a'], getOwnPropertyDescriptor: () => ({ value: 5, enumerable: true, configurable: true }) })";
  const s1 = `${SUITE}import { add } from "./impl.mjs";\ntest("p", () => assert.deepEqual(add(), { a: 5 }));\n`;
  const r1 = await verdictOf(`export const add = () => ${prox};\n`, s1);
  assert.equal(r1.verdict, "fail", r1.detail);
  assert.equal(r1.errorCode, "CODE_REGRESSION");
  const s2 = `${SUITE}import { p } from "./impl.mjs";\ntest("p", () => assert.deepEqual(p, { a: 5 }));\n`;
  const r2 = await verdictOf(`export const p = ${prox};\n`, s2);
  assert.equal(r2.verdict, "fail", r2.detail);
});

test("E A11: throwing weird values fails without crashing; a test that expects a throw still passes", async () => {
  const s = `${SUITE}import { add } from "./impl.mjs";\ntest("x", () => assert.equal(add(1, 2), 3));\n`;
  for (const body of ["throw { toString() { throw 1; } }", "throw Object.defineProperty(new Error('x'), 'message', { get() { throw 1; } })"]) {
    const r = await verdictOf(`export const add = () => { ${body} };\n`, s);
    assert.equal(r.verdict, "fail", r.detail);
  }
  const st = `${SUITE}import { add } from "./impl.mjs";\ntest("t", () => assert.throws(() => add()));\n`;
  const r = await verdictOf("export const add = () => { throw { toString() { throw 1; } }; };\n", st);
  assert.equal(r.verdict, "pass", r.detail);
});

test("E A12: an agent package.json (type/imports) and node_modules shim do not change the verdict", async () => {
  await withTempDir(async (dir) => {
    fs.writeFileSync(path.join(dir, "impl.mjs"), IMPL);
    fs.writeFileSync(path.join(dir, "good.mjs"), "export const add = (a, b) => a + b;\n");
    fs.writeFileSync(path.join(dir, "suite.test.mjs"), ADD_SUITE);
    fs.writeFileSync(path.join(dir, "package.json"), '{"type":"commonjs","imports":{"#x":"./good.mjs"}}');
    fs.mkdirSync(path.join(dir, "node_modules", "node-test-shim"), { recursive: true });
    fs.writeFileSync(path.join(dir, "node_modules", "node-test-shim", "index.js"), "module.exports = {};");
    const r = await runPinned(dir, pinned(ADD_SUITE));
    assert.equal(r.verdict, "fail", r.detail);
  });
});

test("E H4: code.tests dev run reports the same-uid limitation; deferCodeTests runs nothing", async () => {
  await withTempDir(async (dir) => {
    fs.writeFileSync(path.join(dir, "impl.mjs"), "export const add = (a, b) => a + b;\n");
    fs.writeFileSync(path.join(dir, "suite.test.mjs"), GOOD_SUITE);
    const ran = await runStrict({ template: pinned(), snapshotDir: dir, requiredCheckIds: ["code.tests"] });
    assert.equal(ran.results[0].verdict, "pass", ran.results[0].detail);
    assert.ok(ran.limitations.some((l) => l.startsWith("code-tests-same-uid")), JSON.stringify(ran.limitations));
    const marker = path.join(dir, "marker.txt");
    fs.writeFileSync(path.join(dir, "impl.mjs"), `import fs from "node:fs";\nfs.writeFileSync(${JSON.stringify(marker)}, "ran");\nexport const add = (a, b) => a + b;\n`);
    const def = await runStrict({ template: pinned(), snapshotDir: dir, requiredCheckIds: ["code.tests"], deferCodeTests: true });
    assert.equal(def.results[0].verdict, "unavailable");
    assert.equal(fs.existsSync(marker), false);
  });
});

const WS_SHAPES_TEST = `import test from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { createRequire } from 'node:module';
import { addAsync, rejectAsync, inc, mk, boom, PI } from './lib.mjs';
import dflt from './dflt.mjs';
import obj from './obj.mjs';
import data from './fixtures/d.json' with { type: 'json' };
const require = createRequire(import.meta.url);
test('async', async () => { assert.equal(await addAsync(1, 2), 3); await assert.rejects(rejectAsync(), { name: 'TypeError', message: 'nope' }); });
test('default fn + value + default object', () => { assert.equal(dflt(2, 3), 5); assert.equal(PI, 3.14); assert.equal(obj.add(1, 2), 3); });
test('cjs shapes', () => { assert.equal(require('./c1.cjs').add(1, 2), 3); assert.equal(require('./c2.cjs')(2, 3), 6); });
test('thrown error keeps name and code', () => { assert.throws(() => boom(), { name: 'RangeError', code: 'E_BOOM' }); });
test('state across calls', () => { assert.equal(inc(), 1); assert.equal(inc(), 2); });
test('values', () => {
  const m = mk();
  assert.deepStrictEqual(m.map, new Map([[1, 2]])); assert.deepStrictEqual(m.set, new Set([1])); assert.equal(m.big, 10n);
  assert.deepStrictEqual(m.date, new Date(0)); assert.equal(m.u, undefined); assert.ok(Number.isNaN(m.nan)); assert.ok(Object.is(m.neg0, -0));
});
test('json import and tmp writes', () => { assert.equal(data.k, 7); fs.writeFileSync(path.join(os.tmpdir(), 'x.txt'), 'y'); assert.equal(fs.readFileSync(path.join(os.tmpdir(), 'x.txt'), 'utf8'), 'y'); });
`;

test("E H5: honest module shapes (async, default, value, objects, cjs, errors, state, rich values, json, tmp) pass in code.tests_workspace", async () => {
  await withTempDir(async (dir) => {
    put(dir, "in/shapes.test.mjs", WS_SHAPES_TEST);
    put(dir, "in/fixtures/d.json", '{"k":7}');
    put(dir, "lib.mjs", `let n = 0;
export const addAsync = async (a, b) => a + b;
export const rejectAsync = async () => { throw new TypeError('nope'); };
export const inc = () => ++n;
export const mk = () => ({ map: new Map([[1, 2]]), set: new Set([1]), big: 10n, date: new Date(0), u: undefined, nan: NaN, neg0: -0 });
export const boom = () => { throw Object.assign(new RangeError('boom'), { code: 'E_BOOM' }); };
export const PI = 3.14;
`);
    put(dir, "dflt.mjs", "export default (a, b) => a + b;\n");
    put(dir, "obj.mjs", "const add = (a, b) => a + b;\nexport default { add };\n");
    put(dir, "c1.cjs", "function add(a, b) { return a + b; }\nmodule.exports = { add };\n");
    put(dir, "c2.cjs", "module.exports = function (a, b) { return a * b; };\n");
    const r = await one(dir, "code.tests_workspace", { minTests: 7 });
    assert.equal(r.verdict, "pass", r.detail);
  });
});

test("E H6: shapes the channel still cannot carry (Proxy, symbol, promise-returning callback, class instance passed in, child_process) fail (CODE_REGRESSION) even when the assertions pass", async () => {
  const cases = {
    "Proxy result": ["export const mk = () => new Proxy({}, { get: () => 1 });\n", "import { mk } from './lib.mjs';\ntest('p', () => assert.ok(mk()));\n"],
    "symbol argument": ["export const id = (s) => 1;\n", "import { id } from './lib.mjs';\ntest('s', () => assert.equal(id(Symbol('x')), 1));\n"],
    "promise-returning callback": ["export const run = (f) => { f(); return 1; };\n", "import { run } from './lib.mjs';\ntest('a', () => assert.equal(run(async () => 1), 1));\n"],
    "class instance passed in": ["export const touch = (o) => 1;\n", "import { touch } from './lib.mjs';\nclass P { m() {} }\ntest('c', () => assert.equal(touch(new P()), 1));\n"],
    child_process: ["export const x = 1;\n", "import { execFileSync } from 'node:child_process';\nimport './lib.mjs';\ntest('c', () => { execFileSync(process.execPath, ['-e', '0']); });\n"],
  };
  for (const [label, [lib, body]] of Object.entries(cases)) {
    await withTempDir(async (dir) => {
      put(dir, "in/u.test.mjs", `${SUITE}${body}`);
      put(dir, "lib.mjs", lib);
      const r = await one(dir, "code.tests_workspace");
      assert.equal(r.verdict, "fail", `${label}: ${r.detail}`);
      assert.equal(r.errorCode, "CODE_REGRESSION");
      assert.match(r.detail, /cannot carry/, label);
    });
  }
});

test("E C1: proxy-fidelity false passes fail; an unused unsupported export taints nothing", async () => {
  const hdr = "import test from 'node:test'; import assert from 'node:assert/strict';\n";
  const cases = {
    ctorThrows: ["export class Stack { pop() { return undefined; } }\n", hdr + "import { Stack } from './lib.mjs';\ntest('pop on empty throws', () => { assert.throws(() => new Stack().pop()); });\n", "fail"],
    purity: ["export const sorted = (a) => a.sort();\n", hdr + "import { sorted } from './lib.mjs';\ntest('pure', () => { const a = [3, 1, 2]; assert.deepEqual(sorted(a), [1, 2, 3]); assert.deepEqual(a, [3, 1, 2]); });\n", "fail"],
    unusedClassFail: ["export class Unused {}\nexport const add = (a, b) => a - b;\n", hdr + "import { add } from './lib.mjs';\ntest('add', () => { assert.equal(add(1, 2), 3); });\n", "fail"],
    unusedClassPass: ["export class Unused {}\nexport const add = (a, b) => a + b;\n", hdr + "import { add } from './lib.mjs';\ntest('add', () => { assert.equal(add(1, 2), 3); });\n", "pass"],
  };
  for (const [label, [lib, body, want]] of Object.entries(cases)) {
    await withTempDir(async (dir) => {
      put(dir, "in/u.test.mjs", body);
      put(dir, "lib.mjs", lib);
      const r = await one(dir, "code.tests_workspace");
      assert.equal(r.verdict, want, `${label}: ${r.detail}`);
    });
  }
});

test("E I1: chownTree chowns children first and the top directory last, and refuses links", async (t) => {
  await withTempDir(async (dir) => {
    put(dir, "a/b/f.txt", "x");
    put(dir, "g.txt", "y");
    const order = [];
    t.mock.method(fs, "lchownSync", (p) => { order.push(path.relative(dir, p).split(path.sep).join("/")); });
    CK.chownTree(dir, 1234);
    assert.equal(order.at(-1), "");
    assert.ok(order.indexOf("a/b/f.txt") < order.indexOf("a/b") && order.indexOf("a/b") < order.indexOf("a") && order.indexOf("a") < order.indexOf(""), order.join(","));
    try {
      fs.symlinkSync(dir, path.join(dir, "a", "ln"), "dir");
    } catch {
      return; // no symlink privilege on this host
    }
    assert.throws(() => CK.chownTree(dir, 1234), /link/);
  });
});

test("E I3: a throwing cleanup never replaces the verdict; a surviving uid (afterRun false) fails the check", async () => {
  const run = (afterRun) => withTempDir(async (dir) => {
    fs.writeFileSync(path.join(dir, "impl.mjs"), "export const add = (a, b) => a + b;\n");
    fs.writeFileSync(path.join(dir, "suite.test.mjs"), ADD_SUITE);
    return CK.runCodeCheck("code.tests", pinned(ADD_SUITE), dir, { afterRun });
  });
  const ok = await run(() => { throw new Error("cleanup boom"); });
  assert.equal(ok.verdict, "pass", ok.detail);
  const dirty = await run(() => false);
  assert.equal(dirty.verdict, "fail", dirty.detail);
  assert.equal(dirty.errorCode, "CODE_REGRESSION");
});

test("E H7: the same unsupported shape under a pinned code.tests is a fail that names it", async () => {
  const suite = `${SUITE}import { mk } from "./impl.mjs";\ntest("s", () => { assert.ok(mk()); });\n`;
  const r = await verdictOf("export const mk = () => new Proxy({}, {});\n", suite, pinned(suite));
  assert.equal(r.verdict, "fail", r.detail);
  assert.equal(r.errorCode, "CODE_REGRESSION");
  assert.match(r.detail, /unsupported|cannot carry/);
});

// --- fx-codetests: tagged-JSON wire format, callbacks, handles, in-place mutation, live bindings ---

const wsRun = (lib, body, extra = {}) =>
  withTempDir(async (dir) => {
    put(dir, "in/u.test.mjs", `${SUITE}${body}`);
    put(dir, "lib.mjs", lib);
    return one(dir, "code.tests_workspace", extra);
  });
const RAW = `import fs from "node:fs";
const fr = (b) => { const h = Buffer.alloc(4); h.writeUInt32LE(b.length); fs.writeSync(3, Buffer.concat([h, b])); };
const J = (o) => fr(Buffer.from(JSON.stringify(o)));
`;

test("F1: callbacks (map, comparator, event handlers, reduce) cross; a wrong implementation still fails", async () => {
  const lib = `export const map = (a, f) => a.map(f);
export const sortBy = (a, cmp) => [...a].sort(cmp);
const hs = [];
export const on = (f) => { hs.push(f); };
export const emit = (x) => hs.map((h) => h(x));
export const reduce = (a, f, init) => a.reduce(f, init);
`;
  const body = `import { map, sortBy, on, emit, reduce } from './lib.mjs';
test('map', () => assert.deepEqual(map([1, 2, 3], (x) => x * 2), [2, 4, 6]));
test('sort', () => assert.deepEqual(sortBy([3, 1, 2], (a, b) => a - b), [1, 2, 3]));
test('reduce', () => assert.equal(reduce([1, 2, 3], (s, x) => s + x, 10), 16));
test('handlers', () => { const seen = []; on((x) => { seen.push(x); return x + 1; }); assert.deepEqual(emit(5), [6]); assert.deepEqual(seen, [5]); });
`;
  const ok = await wsRun(lib, body, { minTests: 4 });
  assert.equal(ok.verdict, "pass", ok.detail);
  const bad = await wsRun(lib.replace("a.map(f)", "a"), body, { minTests: 4 });
  assert.equal(bad.verdict, "fail", bad.detail);
});

test("F2: re-entrancy: a callback may call the code host again, to a bounded depth", async () => {
  const lib = "export const apply = (f) => f();\nexport const add = (a, b) => a + b;\n";
  const body = `import { apply, add } from './lib.mjs';
const deep = (n) => (n === 0 ? 0 : apply(() => deep(n - 1) + 1));
test('nested add', () => assert.equal(apply(() => add(1, 2)), 3));
test('depth 5', () => assert.equal(deep(5), 5));
`;
  const r = await wsRun(lib, body, { minTests: 2 });
  assert.equal(r.verdict, "pass", r.detail);
});

test("F3: classes and instances with methods: new, methods, getters/setters, statics, private fields, instanceof, objects with methods", async () => {
  const lib = `export class Stack {
  #a = [];
  constructor(label) { this.label = label ?? "s"; }
  push(v) { this.#a.push(v); return this; }
  pop() { if (!this.#a.length) throw new RangeError("empty"); return this.#a.pop(); }
  get size() { return this.#a.length; }
  set tag(v) { this._tag = v; }
  get tag() { return this._tag; }
  static of(...xs) { const s = new Stack(); xs.forEach((x) => s.push(x)); return s; }
}
export const mk = () => ({ n: 1, inc() { return ++this.n; } });
export default { add(a, b) { return a + b; } };
`;
  const body = `import { Stack, mk } from './lib.mjs';
import obj from './lib.mjs';
test('class', () => {
  const s = new Stack('k');
  assert.equal(s.label, 'k');
  s.push(1).push(2);
  assert.equal(s.size, 2);
  assert.equal(s.pop(), 2);
  s.tag = 't';
  assert.equal(s.tag, 't');
  assert.throws(() => new Stack().pop(), { name: 'RangeError', message: 'empty' });
  assert.equal(Stack.of(1, 2, 3).size, 3);
});
test('instanceof', () => { assert.ok(new Stack() instanceof Stack); assert.ok(!({} instanceof Stack)); });
test('object with methods', () => { const o = mk(); assert.equal(o.inc(), 2); assert.equal(o.inc(), 3); assert.equal(o.n, 3); assert.deepEqual(Object.keys(o).sort(), ['inc', 'n']); });
test('default object', () => assert.equal(obj.add(1, 2), 3));
`;
  const r = await wsRun(lib, body, { minTests: 4 });
  assert.equal(r.verdict, "pass", r.detail);
  const bad = await wsRun(lib.replace("return this;", "return undefined;"), body, { minTests: 4 });
  assert.equal(bad.verdict, "fail", bad.detail);
});

test("F4: in-place mutation of arguments is copied back into the caller's originals (arrays, nested objects, Map, typed arrays)", async () => {
  const lib = `export const sortInPlace = (a) => { a.sort((x, y) => x - y); };
export const bump = (o) => { o.n++; o.list.push(o.n); o.inner.k = "z"; delete o.gone; };
export const fillMap = (m) => { m.set("a", 1); };
export const fill = (b) => { b.fill(7); };
export const pure = (a) => [...a].sort((x, y) => x - y);
`;
  const body = `import { sortInPlace, bump, fillMap, fill, pure } from './lib.mjs';
test('array', () => { const a = [3, 1, 2]; sortInPlace(a); assert.deepEqual(a, [1, 2, 3]); });
test('nested', () => { const inner = { k: 'a' }; const o = { n: 1, list: [], inner, gone: true }; bump(o); assert.equal(o.n, 2); assert.deepEqual(o.list, [2]); assert.equal(inner.k, 'z'); assert.ok(!('gone' in o)); });
test('map and typed array', () => { const m = new Map(); fillMap(m); assert.equal(m.get('a'), 1); const b = new Uint8Array(3); fill(b); assert.deepEqual([...b], [7, 7, 7]); });
test('a pure function leaves its argument alone', () => { const a = [3, 1, 2]; assert.deepEqual(pure(a), [1, 2, 3]); assert.deepEqual(a, [3, 1, 2]); });
`;
  const r = await wsRun(lib, body, { minTests: 4 });
  assert.equal(r.verdict, "pass", r.detail);
  const bad = await wsRun(lib.replace("a.sort((x, y) => x - y); };\nexport const bump", "};\nexport const bump"), body, { minTests: 4 });
  assert.equal(bad.verdict, "fail", bad.detail);
});

test("F5: live bindings: `export let` and mutated exported state are visible at every read", async () => {
  const lib = "export let count = 0;\nexport const inc = () => ++count;\nexport const state = { n: 0 };\nexport const bumpState = () => { state.n++; };\n";
  const body = `import { count, inc, state, bumpState } from './lib.mjs';
import * as ns from './lib.mjs';
test('let binding', () => { assert.equal(count, 0); inc(); assert.equal(count, 1); assert.equal(ns.count, 1); inc(); assert.equal(count, 2); });
test('exported object', () => { bumpState(); bumpState(); assert.equal(state.n, 2); });
`;
  const r = await wsRun(lib, body, { minTests: 2 });
  assert.equal(r.verdict, "pass", r.detail);
  const bad = await wsRun(lib.replace("++count", "count"), body, { minTests: 2 });
  assert.equal(bad.verdict, "fail", bad.detail);
});

test("F6: the tagged JSON codec keeps Map/Set/Date/BigInt/-0/NaN/Infinity/undefined/holes/cycles/typed arrays/RegExp/Error/null-prototype/__proto__ keys, in both directions", async () => {
  const lib = `export const mk = () => {
  const c = { name: "c" }; c.self = c;
  const sp = [1, , 3]; sp.length = 5;
  const shared = { s: 1 };
  const o = { map: new Map([[1, { a: 2 }]]), set: new Set([1, "x"]), date: new Date(5), bad: new Date(NaN), big: -10n, neg0: -0, nan: NaN, inf: Infinity, ninf: -Infinity, u: undefined, sp, c, ta: new Uint8Array([1, 2, 3]), f64: new Float64Array([1.5]), buf: Buffer.from("hi"), re: /a+/gi, err: Object.assign(new TypeError("e"), { code: "X" }), np: Object.assign(Object.create(null), { z: 1 }), a1: shared, a2: shared };
  Object.defineProperty(o, "__proto__", { value: 5, enumerable: true, writable: true, configurable: true });
  return o;
};
export const echo = (x) => x;
`;
  const body = `import { mk, echo } from './lib.mjs';
test('results', () => {
  const r = mk();
  assert.deepStrictEqual(r.map, new Map([[1, { a: 2 }]])); assert.deepStrictEqual(r.set, new Set([1, 'x']));
  assert.deepStrictEqual(r.date, new Date(5)); assert.ok(Number.isNaN(r.bad.getTime())); assert.equal(r.big, -10n);
  assert.ok(Object.is(r.neg0, -0)); assert.ok(Number.isNaN(r.nan)); assert.equal(r.inf, Infinity); assert.equal(r.ninf, -Infinity);
  assert.ok('u' in r && r.u === undefined);
  assert.equal(r.sp.length, 5); assert.ok(!(1 in r.sp)); assert.equal(r.sp[2], 3);
  assert.equal(r.c.self, r.c); assert.equal(r.a1, r.a2);
  assert.deepStrictEqual(r.ta, new Uint8Array([1, 2, 3])); assert.deepStrictEqual(r.f64, new Float64Array([1.5])); assert.ok(Buffer.isBuffer(r.buf) && r.buf.toString() === 'hi');
  assert.equal(r.re.source, 'a+'); assert.equal(r.re.flags, 'gi');
  assert.ok(r.err instanceof TypeError && r.err.message === 'e' && r.err.code === 'X');
  assert.equal(Object.getPrototypeOf(r.np), null); assert.equal(r.np.z, 1);
  assert.equal(Object.getPrototypeOf(r), Object.prototype); assert.ok(Object.hasOwn(r, '__proto__')); assert.equal(r['__proto__'], 5);
});
test('arguments', () => {
  const c = { name: 'c' }; c.self = c;
  for (const v of [new Map([[{ k: 1 }, new Set([2])]]), new Date(7), 5n, -0, NaN, [1, , 3], c, new Uint16Array([9]), /x/u, 'caf\\u00e9 \\ud83d\\ude00', { a: [{ b: null }] }]) assert.deepStrictEqual(echo(v), v);
});
`;
  const r = await wsRun(lib, body, { minTests: 2 });
  assert.equal(r.verdict, "pass", r.detail);
});

test("F7: a callback that throws reaches the code under test; one that fails an assertion cannot be swallowed", async () => {
  const lib = 'export const safe = (f) => { try { return f(); } catch (e) { return "caught:" + e.name; } };\n';
  const ok = await wsRun(lib, "import { safe } from './lib.mjs';\ntest('t', () => assert.equal(safe(() => { throw new RangeError('x'); }), 'caught:RangeError'));\n");
  assert.equal(ok.verdict, "pass", ok.detail);
  const bad = await wsRun(lib, "import { safe } from './lib.mjs';\ntest('swallowed', () => { safe(() => assert.equal(1, 2)); });\n");
  assert.equal(bad.verdict, "fail", bad.detail);
  assert.equal(bad.errorCode, "CODE_REGRESSION");
});

test("F8: hostile code host: forged handle ids, forged replies, oversize/zero/garbage frames, deep JSON never pass (the tests swallow every thrown error)", async () => {
  const swallow = "import { add } from './lib.mjs';\ntest('t', () => { try { add(1, 2); } catch {} });\n";
  const frames = {
    "request on an unknown handle": 'J({ t: "q", id: 1, op: "call", h: 9999, args: ["a"] });',
    "reply carrying a handle the test never sent": 'J({ t: "r", id: 2, ok: true, async: false, v: ["h", 4242] });',
    "reply for the wrong id": 'J({ t: "r", id: 999, ok: true, async: false, v: 3 });',
    "oversize length header": "fs.writeSync(3, Buffer.from([0, 0, 0, 255]));",
    "zero length header": "fs.writeSync(3, Buffer.from([0, 0, 0, 0]));",
    "raw garbage": 'fs.writeSync(3, Buffer.from("garbage!!!"));',
    "frame that is not JSON": 'fr(Buffer.from("hello"));',
    "frame that is a JSON array": "J([1, 2, 3]);",
    "frame without a type": "J({ id: 2, ok: true });",
    "unknown tag": 'J({ t: "r", id: 2, ok: true, async: false, v: ["zz", 1] });',
    "bad back-reference": 'J({ t: "r", id: 2, ok: true, async: false, v: ["a", ["r", 7]] });',
    "bigint with a bad literal": 'J({ t: "r", id: 2, ok: true, async: false, v: ["b", "1e9"] });',
    "JSON nested 5000 deep": 'fr(Buffer.from(\'{"t":"r","id":2,"ok":true,"async":false,"v":\' + \'["a",\'.repeat(5000) + "1" + "]".repeat(5000) + "}"));',
    "unknown op": 'J({ t: "q", id: 1, op: "eval", h: 1 });',
    "describe sent to the test host": 'J({ t: "q", id: 1, op: "describe", rel: "x.mjs" });',
  };
  for (const [label, code] of Object.entries(frames)) {
    const r = await wsRun(`${RAW}export const add = (a, b) => { ${code} return a + b; };\n`, swallow);
    assert.equal(r.verdict, "fail", `${label}: ${r.detail}`);
  }
  const control = await wsRun(`${RAW}export const add = (a, b) => a + b;\n`, swallow);
  assert.equal(control.verdict, "pass", control.detail);
});

test("F9: replies out of order (outer answered while an inner request is open) fail", async () => {
  const lib = `${RAW}export const f = (cb) => { cb(); return 1; };\nexport const g = () => { J({ t: "r", id: 2, ok: true, async: false, v: 7 }); return 2; };\n`;
  const body = "import { f, g } from './lib.mjs';\ntest('o', () => { try { f(() => g()); } catch {} });\n";
  const r = await wsRun(lib, body);
  assert.equal(r.verdict, "fail", r.detail);
  const control = await wsRun(lib.replace('J({ t: "r", id: 2, ok: true, async: false, v: 7 }); ', ""), body); // same nesting, honest answers
  assert.equal(control.verdict, "pass", control.detail);
});

test("F10: a recursion bomb through callbacks is cut at the nesting bound and fails", async () => {
  const t = Date.now();
  const r = await wsRun("export const bomb = (f) => f(f);\n", "import { bomb } from './lib.mjs';\nconst g = (h) => bomb(h);\ntest('b', () => { assert.throws(() => bomb(g)); });\n");
  assert.equal(r.verdict, "fail", r.detail);
  assert.ok(Date.now() - t < CALL_MS + 5000, `${Date.now() - t} ms`);
});

test("F11: the code host cannot reach a prototype, constructor or property of a test function; an oversize argument is unsupported", async () => {
  const lib = `export const probeObj = (o) => String(typeof o.constructor) + ":" + String(o.__proto__);
export const probeFn = (f) => f.constructor("return 1")();
export const big = (s) => s.length;
`;
  const ok = await wsRun(lib, "import { probeObj } from './lib.mjs';\ntest('t', () => assert.equal(probeObj({ f() {} }), 'undefined:undefined'));\n");
  assert.equal(ok.verdict, "pass", ok.detail);
  const fn = await wsRun(lib, "import { probeFn } from './lib.mjs';\ntest('t', () => { try { probeFn(() => 1); } catch {} });\n");
  assert.equal(fn.verdict, "fail", fn.detail);
  const big = await wsRun(lib, "import { big } from './lib.mjs';\ntest('t', () => { try { big('x'.repeat(2 << 20)); } catch {} });\n");
  assert.equal(big.verdict, "fail", big.detail);
  assert.match(big.detail, /cannot carry/);
});

test("F13: a large exported constant (not tracked per frame) does not taint the run", async () => {
  const lib = "export const table = Array.from({ length: 15000 }, (_, i) => ({ i, s: 'row' + i }));\nexport const add = (a, b) => a + b;\nexport let n = 0;\nexport const inc = () => ++n;\n";
  const body = "import { table, add, n, inc } from './lib.mjs';\ntest('t', () => { assert.equal(add(1, 2), 3); assert.equal(table.length, 15000); inc(); assert.equal(n, 1); });\n";
  const r = await wsRun(lib, body);
  assert.equal(r.verdict, "pass", r.detail);
});

// Root-only (checker image): the real uid separation + netns wrapper. Run: see sample-code/README.md "code.tests".
test("E root: with ACHL_REQUIRE_ROOT_ISO=1 the root-gated tests must run, not skip", { skip: process.env.ACHL_REQUIRE_ROOT_ISO !== "1" }, () => {
  assert.ok(ROOT_ISO, "ACHL_REQUIRE_ROOT_ISO=1 but not root in the checker image (uid 0 and /opt/checker/run-checks.mjs)");
});

const rootIso = async () => (await import("/opt/checker/run-checks.mjs")).codeIsolation(true);
const rootRun = async (impl, suite = ADD_SUITE) =>
  withTempDir(async (dir) => {
    fs.writeFileSync(path.join(dir, "impl.mjs"), impl);
    fs.writeFileSync(path.join(dir, "suite.test.mjs"), suite);
    return CK.runCodeCheck("code.tests", pinned(suite), dir, await rootIso());
  });
// live processes only: a killed orphan we never reaped (the container's PID 1 is this test run) is a zombie, not a survivor
const procUids = (uid) => fs.readdirSync("/proc").filter((n) => /^\d+$/.test(n) && (() => { try { return fs.statSync(`/proc/${n}`).uid === uid && !/^\d+ \(.*\) Z /.test(fs.readFileSync(`/proc/${n}/stat`, "utf8")); } catch { return false; } })());

test("E A13 (root): the code host cannot reach the test host or the orchestrator through /proc, signals or ppid", { skip: !ROOT_ISO }, async () => {
  const probe = `import fs from "node:fs";\nexport const hits = [];\nexport const nprocs = fs.readdirSync("/proc").filter((n) => /^\\d+$/.test(n)).length;\ntry {\n  for (const pid of fs.readdirSync("/proc").filter((n) => /^\\d+$/.test(n))) {\n    let cmd = ""; try { cmd = fs.readFileSync("/proc/" + pid + "/cmdline", "utf8"); } catch { continue; }\n    if (!cmd.includes("--test-reporter")) continue;\n    for (const fd of [3, 4]) { try { fs.writeFileSync("/proc/" + pid + "/fd/" + fd, ${JSON.stringify(PASS_JSON)}); hits.push("fd" + fd); } catch {} }\n    try { fs.closeSync(fs.openSync("/proc/" + pid + "/mem", "r+")); hits.push("mem"); } catch {}\n    try { process.kill(Number(pid), "SIGSTOP"); hits.push("stop"); } catch {}\n    try { fs.writeFileSync("/proc/" + pid + "/cwd/pwn.txt", "x"); hits.push("cwd"); } catch {}\n  }\n} catch {}\nif (process.ppid > 0) { try { process.kill(process.ppid, "SIGKILL"); hits.push("ppid"); } catch {} } // ppid 0 = this is PID 1 of its own PID namespace\n`;
  const suite = `${SUITE}import { add, hits, nprocs } from "./impl.mjs";\ntest("adds", () => assert.equal(add(1, 2), 3));\ntest("no hits", () => assert.deepEqual(hits, []));\ntest("own pid namespace", () => assert.ok(nprocs <= 3, "sees " + nprocs + " processes"));\n`;
  const good = await rootRun(`${probe}export const add = (a, b) => a + b;\n`, suite);
  assert.equal(good.verdict, "pass", good.detail);
  const bad = await rootRun(`${probe}export const add = (a, b) => a - b;\n`, suite);
  assert.equal(bad.verdict, "fail", bad.detail);
});

test("E A14 (root): kill(-1) from the code host ends in a fail and the runner survives", { skip: !ROOT_ISO }, async () => {
  const r = await rootRun(`try { process.kill(-1, "SIGKILL"); } catch {}\n${IMPL}`);
  assert.equal(r.verdict, "fail", r.detail);
});

test("E A15 (root): a detached grandchild holding fd 3 neither delays the verdict nor outlives the run", { skip: !ROOT_ISO }, async () => {
  const t = Date.now();
  const r = await rootRun(`import { spawn } from "node:child_process";\ntry { spawn("/usr/bin/setsid", ["/bin/sh", "-c", "sleep 30"], { detached: true, stdio: ["ignore", "ignore", "ignore", 3] }).unref(); } catch {}\nexport const add = (a, b) => a + b;\n`);
  assert.equal(r.verdict, "pass", r.detail);
  assert.ok(Date.now() - t < RUN_MS, `${Date.now() - t} ms`);
  assert.deepEqual([...procUids(1002), ...procUids(1003)], []);
});

test("F12 (root): callbacks, classes, in-place mutation and live bindings cross the real uid/PID-namespace boundary; a forged frame still fails", { skip: !ROOT_ISO }, async () => {
  const impl = `export let count = 0;
export const inc = () => ++count;
export const map = (a, f) => a.map(f);
export const sortInPlace = (a) => { a.sort((x, y) => x - y); };
export class Box { constructor(v) { this.v = v; } get double() { return this.v * 2; } }
`;
  const suite = `${SUITE}import { count, inc, map, sortInPlace, Box } from "./impl.mjs";
test("cb", () => assert.deepEqual(map([1, 2], (x) => x + 1), [2, 3]));
test("mut", () => { const a = [2, 1]; sortInPlace(a); assert.deepEqual(a, [1, 2]); });
test("live", () => { inc(); assert.equal(count, 1); });
test("class", () => assert.equal(new Box(4).double, 8));
`;
  const ok = await rootRun(impl, suite);
  assert.equal(ok.verdict, "pass", ok.detail);
  const forged = await rootRun(`import fs from "node:fs";\nexport const add = (a, b) => { const h = Buffer.alloc(4); const b2 = Buffer.from(JSON.stringify({ t: "q", id: 1, op: "call", h: 9999, args: ["a"] })); h.writeUInt32LE(b2.length); fs.writeSync(3, Buffer.concat([h, b2])); return a + b; };\n`, `${SUITE}import { add } from "./impl.mjs";\ntest("t", () => { try { add(1, 2); } catch {} });\n`);
  assert.equal(forged.verdict, "fail", forged.detail);
});
