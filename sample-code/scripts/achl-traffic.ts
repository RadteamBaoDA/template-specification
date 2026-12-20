// Traffic job: posts approved dev-fixture tasks through POST /api/achl/runs with origin `synthetic_traffic`, so a canary has
// runs to count. The app must be running (ACHL_BASE_URL or AGENT_MGMT_PORT, AGENT_OPERATOR_TOKEN) and the DB readable.
//   npm run achl:traffic [-- --count 10 --family workbuddy_office --provider <providerId>]
import { existsSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { resolve } from "node:path";
import { loadSettings } from "../app/config.js";
import { openAchlDb } from "../app/achl/db.js";
import { qualifiedRoutes } from "../app/achl/releases.js";
import { approvedDevFixtures, client, postFixtureRun, waitSession } from "./achl-lib.js";

export async function main(argv: string[], env: NodeJS.ProcessEnv = process.env): Promise<number> {
  const arg = (name: string): string | undefined => (argv.includes(name) ? argv[argv.indexOf(name) + 1] : undefined);
  const settings = loadSettings(env);
  if (!settings.achlEnabled || !existsSync(settings.dbPath)) {
    console.error("traffic failed: needs ACHL_ENABLED=1 and the app database (nothing opened)");
    return 1;
  }
  const db = openAchlDb(settings.dbPath);
  try {
    const provider = arg("--provider") ?? qualifiedRoutes(db)[0]?.providerId;
    if (!provider) throw new Error("no_qualified_route");
    const fixtures = approvedDevFixtures(db, arg("--family"));
    if (fixtures.length === 0) throw new Error("no_fixtures");
    const count = Number(arg("--count") ?? 5);
    const api = client();
    const tally: Record<string, number> = {};
    for (let i = 0; i < count; i++) {
      const id = await postFixtureRun(api, db, fixtures[i % fixtures.length]!, provider, `traffic-${Date.now()}`);
      const status = await waitSession(api, id);
      tally[status] = (tally[status] ?? 0) + 1;
    }
    console.log(`traffic: ${count} synthetic_traffic runs`, JSON.stringify(tally));
    return 0;
  } catch (e) {
    console.error(`traffic failed: ${e instanceof Error ? e.message : "error"}`);
    return 1;
  } finally {
    db.close();
  }
}

if (process.argv[1] && fileURLToPath(import.meta.url) === resolve(process.argv[1])) process.exit(await main(process.argv.slice(2)));
