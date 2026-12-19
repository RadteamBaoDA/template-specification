// ACHL contract driver (SPEC-ACHL-001 [D] §10): reads JSONL requests on stdin, writes one reply line each, exits 0.
// The ACHL modules run through tsx; evidence and study-arm logic run in one Python learner process per batch.
import { spawn } from "node:child_process";
import { readFileSync } from "node:fs";
import { dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { register } from "tsx/esm/api";

const HERE = dirname(fileURLToPath(import.meta.url));
const ROOT = resolve(HERE, "..");
const ROUTE_CASES = resolve(ROOT, "../rust-lightweight-agent/benchmarks/achl/route-cases.json");

register();
const { runCases } = await import("../app/achl/contract/index.ts");

// Only the registry keys are read, never `cases`.
const { profiles, editorVersion, judgeVersion } = JSON.parse(readFileSync(ROUTE_CASES, "utf8"));
const registry = { profiles, editorVersion, judgeVersion };

function python(jobs) {
  const win = process.platform === "win32";
  const env = { PATH: process.env.PATH ?? process.env.Path ?? "", SYSTEMROOT: process.env.SYSTEMROOT ?? process.env.SystemRoot ?? "", PYTHONPATH: resolve(ROOT, "learner"), PYTHONIOENCODING: "utf-8" };
  return new Promise((done, fail) => {
    const child = spawn(win ? "py" : "python3", [...(win ? ["-3.12"] : []), "-m", "achl_learner.contract_driver"], { shell: false, env, cwd: ROOT, stdio: ["pipe", "pipe", "ignore"] });
    let out = "";
    child.stdout.setEncoding("utf8");
    child.stdout.on("data", (c) => (out += c));
    child.on("error", fail);
    child.on("close", () => {
      const byId = {};
      for (const l of out.split(/\r?\n/).filter(Boolean)) {
        try {
          const r = JSON.parse(l);
          byId[r.id] = r.result;
        } catch {
          // a garbled line leaves its job unanswered
        }
      }
      done(byId);
    });
    child.stdin.on("error", () => undefined);
    child.stdin.end(jobs.map((j) => JSON.stringify(j)).join("\n") + "\n");
  });
}

let input = "";
process.stdin.setEncoding("utf8");
for await (const chunk of process.stdin) input += chunk;
const replies = await runCases(input.split(/\r?\n/).filter((l) => l.trim()), registry, python);
process.stdout.write(replies.map((r) => JSON.stringify(r)).join("\n") + (replies.length ? "\n" : ""));
