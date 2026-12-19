import { expect, test } from "@playwright/test";
import { openChat, signIn } from "./helpers";

// Runs only under scripts/e2e.ts with E2E_ACHL_SCRIPTED=1: the launcher swaps in a scripted bridge and checker,
// and qualifies the seeded provider for the learning route. The default suite has ACHL off and skips this file.
const scripted = process.env.E2E_ACHL_SCRIPTED === "1";
test.skip(!scripted, "ACHL scripted mode is off");

const card = (page: import("@playwright/test").Page) => page.getByRole("region", { name: "Verified result" });

test("verified run: attach, suggest, stream, download, follow-up, normal chat, feedback", async ({ page }) => {
  await signIn(page);
  await openChat(page);

  // 1. Attach a file (the upload is bound to this conversation).
  await page.locator('input[type="file"][aria-label="Attach file"]').setInputFiles({
    name: "q4.csv",
    mimeType: "text/csv",
    buffer: Buffer.from("quarter,amount\nq1,1\nq2,2\n"),
  });
  await expect(page.getByText("q4.csv")).toBeVisible();

  // 2. The suggestion appears for free text with an attachment; accept it.
  await page.getByLabel("Message").fill("Build the report totals from this file");
  const suggestion = page.getByRole("note");
  await expect(suggestion).toContainText("jobbench_professional");
  await page.getByRole("button", { name: "Run verified" }).click();

  // 3. Stages stream into the conversation before the result.
  const stages = page.getByRole("list", { name: "Verified run stages" });
  await expect(stages).toContainText("agent");
  await expect(stages).toContainText("checks");

  // 4. The verified card shows a download for the clean report.
  await expect(card(page)).toBeVisible({ timeout: 60_000 });
  await expect(card(page)).toContainText("Checks prove structure, not business or legal correctness");
  await expect(card(page)).toContainText("Names not checked");
  const download = card(page).getByRole("button", { name: "Download report.md" });
  await expect(download).toBeEnabled();
  const [file] = await Promise.all([page.waitForEvent("download"), download.click()]);
  expect(file.suggestedFilename()).toBe("report.md");

  // 5. A second message starts a new verified run (template stays selected).
  await page.getByLabel("Message").fill("Second pass");
  await page.getByRole("button", { name: "Send" }).click();
  await expect(page.getByRole("button", { name: /Verified run: jobbench_professional/ })).toHaveCount(2, { timeout: 30_000 });
  await expect(card(page)).toHaveCount(1, { timeout: 60_000 });

  // 6. Thumbs down with a reason changes only the admin counter, not the card's result.
  const verified = card(page);
  await verified.getByRole("button", { name: "Not helpful" }).click();
  await verified.getByLabel("Reason").selectOption("missing_part");
  await expect(verified.getByText("Feedback recorded")).toBeVisible();
  await expect(verified).toContainText("Verified");

  // 7. Free text with no template goes to normal chat: no card is added.
  await page.getByLabel("Template").selectOption("");
  await page.getByLabel("Message").fill("Verified text: <b>x</b>");
  await page.getByRole("button", { name: "Send" }).click();
  await expect(page.getByText("Run finished: completed")).toBeVisible({ timeout: 60_000 });
  await expect(card(page)).toHaveCount(0);
});
