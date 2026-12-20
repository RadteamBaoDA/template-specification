import { test, expect } from "@playwright/test";
import { adaptiveCases } from "../../tests/adaptive-cases";
import { openChat, sendPrompt, signIn } from "./helpers";

if (process.env.E2E_RUN_MODE === "live") for (const task of adaptiveCases) {
  test("real Rust workflow " + task.family, async ({ page }) => {
    await signIn(page);
    await openChat(page);
    await sendPrompt(page, task.prompt);
    const panel = page.getByRole("region", { name: "Adaptive workflow" });
    await expect(panel).toContainText("Workflow · " + task.family);
    const allow = page.getByRole("button", { name: "allow_once" });
    const finished = page.getByText(/Run finished:/);
    for (let i = 0; i < 2; i++) {
      await expect(allow.or(finished)).toBeVisible();
      if (await finished.isVisible()) break;
      await allow.click();
      await expect(page.locator("details.tool summary").nth(i)).toContainText("finished");
    }
    await expect(page.locator(".answer")).toHaveText(task.expected);
    await expect(page.locator("details.tool summary")).toHaveText([task.first.name + " · finished", task.second.name + " · finished"]);
    await expect(panel).toContainText("response format passed");
    await expect(panel).toContainText("Model requests: 3 · tool calls: 2");
    await expect(panel).toContainText("Tool errors: 0 · checks: 1 · repairs: 0");
    await expect(page.getByText("Cleanup: done")).toBeVisible({ timeout: 60_000 });
  });
}
