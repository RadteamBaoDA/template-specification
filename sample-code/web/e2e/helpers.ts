import { expect, type Page } from "@playwright/test";

export const OPERATOR_TOKEN = process.env.E2E_OPERATOR_TOKEN ?? "";
export const PROVIDER_URL = process.env.E2E_PROVIDER_URL ?? "";
export const ALLOWED_URL = process.env.E2E_ALLOWED_URL ?? "";

// Model mode runs against an env-seeded provider: no scripted provider or allowlisted fixture URL exists there.
if (!OPERATOR_TOKEN || (process.env.E2E_RUN_MODE !== "model" && (!PROVIDER_URL || !ALLOWED_URL))) {
  throw new Error("Run these specs through scripts/e2e.ts; the E2E_* variables are missing.");
}

export async function signIn(page: Page): Promise<void> {
  await page.goto("/");
  await page.getByLabel("Operator credential").fill(OPERATOR_TOKEN);
  await page.getByRole("button", { name: "Sign in" }).click();
  await expect(page.getByRole("button", { name: "Providers" })).toBeVisible();
}

export async function openChat(page: Page): Promise<void> {
  await page.getByRole("button", { name: "Chat" }).click();
  await expect(page.getByLabel("Message")).toBeEnabled();
}

export async function sendPrompt(page: Page, text: string): Promise<void> {
  await page.getByLabel("Message").fill(text);
  await page.getByRole("button", { name: "Send" }).click();
  // Real sandbox provisioning precedes the first model delta. Measure stream
  // assertions only after the workflow starts, and surface startup failures.
  if (process.env.E2E_RUN_MODE === "live" || process.env.E2E_RUN_MODE === "model") {
    const workflow = page.getByRole("region", {name:"Adaptive workflow"});
    await expect(workflow.or(page.getByText("Run finished: failed")).first()).toBeVisible({timeout: 60_000});
    await expect(workflow).toBeVisible();
  }
}

/** Picks the provider whose option reads "<name> (<model id>)" in the chat selector. */
export async function selectProvider(page: Page, name: string): Promise<void> {
  const option = page.getByLabel("Model", { exact: true }).locator("option").filter({ hasText: new RegExp(`^${name.replace(/[.*+?^${}()|[\]\\]/g, "\\$&")} \\(`) }).first();
  await page.getByLabel("Model", { exact: true }).selectOption((await option.getAttribute("value"))!);
}
