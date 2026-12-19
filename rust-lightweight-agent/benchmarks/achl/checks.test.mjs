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
