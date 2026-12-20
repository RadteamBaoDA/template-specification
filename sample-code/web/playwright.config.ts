import { defineConfig } from "@playwright/test";

// Launched by scripts/e2e.ts, which starts the isolated backend and sets BASE_URL and the E2E_* variables.
// No webServer here: the launcher owns startup, teardown and evidence.
export default defineConfig({
  testDir: "./e2e",
  testMatch: process.env.E2E_RUN_MODE === "model" ? /model\.spec\.ts$/ : /.*\.spec\.ts$/,
  testIgnore: process.env.E2E_RUN_MODE === "model" ? [] : [/model\.spec\.ts$/],
  workers: 1,
  fullyParallel: false,
  retries: 0,
  timeout: 90_000,
  expect: { timeout: 15_000 },
  reporter: [
    ["list"],
    ["json", { outputFile: process.env.E2E_JSON_REPORT ?? "playwright-results.json" }],
    ["html", { outputFolder: process.env.PLAYWRIGHT_HTML_REPORT ?? "playwright-report", open: "never" }],
  ],
  use: {
    baseURL: process.env.BASE_URL,
    trace: "retain-on-failure",
    screenshot: "only-on-failure",
  },
  projects: [{ name: "chromium", use: { browserName: "chromium" } }],
});
