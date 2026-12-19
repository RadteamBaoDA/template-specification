// Sweep job: runs every family's stable release on its approved dev fixtures, origin `sweep`, on the learning slot.
// It starts its own app stack (the sandboxes reach its proxy), so STOP the app first or run it instead of the app.
//   npm run achl:sweep [-- --family workbuddy_office --limit 3]
import { fileURLToPath } from "node:url";
import { resolve } from "node:path";
import { loadSettings } from "../app/config.js";
import { startServers } from "../app/main.js";
import { runSweep } from "../app/achl/sweep.js";

export async function main(argv: string[]): Promise<number> {
  const arg = (name: string): string | undefined => (argv.includes(name) ? argv[argv.indexOf(name) + 1] : undefined);
  const settings = loadSettings();
  if (!settings.achlEnabled) {
    console.error("achl:sweep needs ACHL_ENABLED=1");
    return 1;
  }
  const running = startServers(settings);
  try {
    if (!running.achl) throw new Error("achl_unavailable");
    const limit = arg("--limit");
    const r = await runSweep({ db: running.achl.db, settings, oneshot: running.achl.oneshot }, { family: arg("--family"), limitPerFamily: limit ? Number(limit) : undefined });
    console.log(`sweep: ${r.runs} runs, ${r.failed} infrastructure failures`);
    return r.failed > 0 || r.runs === 0 ? 1 : 0;
  } catch (e) {
    console.error(`sweep failed: ${e instanceof Error ? e.message : "error"}`);
    return 1;
  } finally {
    await running.close();
  }
}

if (process.argv[1] && fileURLToPath(import.meta.url) === resolve(process.argv[1])) process.exit(await main(process.argv.slice(2)));
