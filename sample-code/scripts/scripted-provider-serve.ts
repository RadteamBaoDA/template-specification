// Long-running scripted local provider for `npm run achl:live -- --local` (compose service `scripted-provider`). TEST DOUBLE, not a model.
// Listens on 127.0.0.1:${SCRIPTED_PROVIDER_PORT:-8799}; register http://127.0.0.1:8799/v1 in AGENT_TRUSTED_LOCAL_URLS.
import { startScriptedProvider } from "../tests/scripted-provider.js";

const port = Number(process.env.SCRIPTED_PROVIDER_PORT || 8799);
const p = await startScriptedProvider(port);
console.log(`scripted provider listening on ${p.baseUrl}`);
process.on("SIGTERM", () => void p.close().then(() => process.exit(0)));
process.on("SIGINT", () => void p.close().then(() => process.exit(0)));
