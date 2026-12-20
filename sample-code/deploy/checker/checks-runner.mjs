// Runs the pinned checks. In the image this runs as uid 1000 under run-checks.mjs (root), because the checks
// execute untrusted snapshot code. Prints exactly one JSON line: {results, limitations}.
// ACHL_DEFER_CODE_TESTS=1 (set by run-checks.mjs as root): code.tests* are not run here; run-checks.mjs runs them afterwards in
// the isolated code phase, so the runner never executes the code under test that decides those verdicts.
import fs from "node:fs";
import path from "node:path";
import { pathToFileURL } from "node:url";

const input = JSON.parse(fs.readFileSync(path.join(process.env.CHECK_DIR, "input.json"), "utf8"));
const checks = await import(pathToFileURL(process.env.CHECKS_PATH).href);
const { results, limitations } = await checks.runPublicChecks({
  template: input.template ?? {},
  snapshotDir: path.join(process.env.CHECK_DIR, "out"),
  requiredCheckIds: input.requiredChecks,
  env: input.env ?? {},
  deferCodeTests: process.env.ACHL_DEFER_CODE_TESTS === "1",
});
// Exit explicitly once the line is flushed: a browser or timer left over by a check must not keep the runner open.
process.stdout.write(`${JSON.stringify({ results, limitations })}\n`, () => process.exit(0));
