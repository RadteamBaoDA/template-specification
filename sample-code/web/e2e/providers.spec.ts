import { expect, test } from "@playwright/test";
import { ALLOWED_URL, PROVIDER_URL, signIn } from "./helpers";

const CRUD = "CRUD provider";
// A successful save returns the app to the chat view, so go back to the list.
async function save(page: import("@playwright/test").Page): Promise<void> {
  await page.getByRole("button", { name: "Save" }).click();
  await page.getByRole("button", { name: "Providers" }).click();
}

const row = (page: import("@playwright/test").Page) => page.getByRole("listitem").filter({ hasText: CRUD });

test("provider CRUD: add, edit, masked key, URL change decision, explicit clear, confirmed delete", async ({ page }) => {
  await signIn(page);
  await page.getByRole("button", { name: "Providers" }).click();
  await expect(page.getByText("Scripted local provider")).toBeVisible();

  // Add with a key: the list shows only that a key exists.
  await page.getByRole("button", { name: "Add provider" }).click();
  await page.getByLabel("Name").fill(CRUD);
  await page.getByLabel("Base URL").fill(PROVIDER_URL);
  await page.getByLabel("Model").fill("model-a");
  await page.getByLabel("API key (optional)").fill("sk-synthetic-crud-1");
  await save(page);
  await expect(row(page)).toContainText("model-a");
  await expect(row(page)).toContainText("Key saved (hidden)");

  // Edit the model only: the stored key is kept.
  await row(page).getByRole("button", { name: "Edit" }).click();
  await page.getByLabel("Model").fill("model-b");
  await save(page);
  await expect(row(page)).toContainText("model-b");
  await expect(row(page)).toContainText("Key saved (hidden)");

  // Masked replacement: the old key is never shown back, only the hidden marker.
  await row(page).getByRole("button", { name: "Edit" }).click();
  await page.getByRole("radio", { name: "Replace key" }).check();
  await page.getByLabel("New API key").fill("sk-synthetic-crud-2");
  await save(page);
  await expect(row(page)).toContainText("Key saved (hidden)");
  await expect(page.locator("body")).not.toContainText("sk-synthetic-crud");

  // A changed URL while a key is stored is blocked until the key is replaced or cleared.
  await row(page).getByRole("button", { name: "Edit" }).click();
  await page.getByLabel("Base URL").fill(ALLOWED_URL);
  await expect(page.getByText("The base URL changed. Choose Replace key or Clear key to continue.")).toBeVisible();
  await expect(page.getByRole("button", { name: "Save" })).toBeDisabled();
  await page.getByRole("radio", { name: "Replace key" }).check();
  await page.getByLabel("New API key").fill("sk-synthetic-crud-3");
  await save(page);
  await expect(row(page)).toContainText("Key saved (hidden)");

  // Explicit clear.
  await row(page).getByRole("button", { name: "Edit" }).click();
  await page.getByRole("radio", { name: "Clear key" }).check();
  await save(page);
  await expect(row(page)).toContainText("No key");

  // Delete needs a second, explicit confirmation.
  await row(page).getByRole("button", { name: "Delete" }).click();
  await page.getByRole("button", { name: "Confirm delete" }).click();
  await expect(row(page)).toHaveCount(0);
});
