import test from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";

import { loadFixtures, materializeFixture, runPublicChecks } from "./checks.mjs";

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
