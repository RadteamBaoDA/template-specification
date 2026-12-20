import { expect, test } from "@playwright/test";
import { modelCases } from "../../tests/model-cases";
import { signIn, openChat, selectProvider, sendPrompt } from "./helpers";

// The launcher passes the (case, model name) pairs for this run; nothing secret.
const pairs = JSON.parse(process.env.E2E_MODEL_PAIRS ?? "[]") as { case: string; model: string }[];

for (const pair of pairs) {
  const task = modelCases.find((c) => c.family === pair.case);
  if (!task) continue;
  test(`${task.family} @ ${pair.model}`, async ({page}) => {
    await signIn(page);
    await openChat(page);
    await selectProvider(page, pair.model);
    await sendPrompt(page, task.prompt);
    const panel = page.getByRole("region", {name:"Adaptive workflow"});
    await expect(panel).toContainText("Workflow · " + task.family, {timeout: 30_000});
    // Only approve arithmetic. A model cannot turn this test into a general tool grant.
    const allow = page.locator(".interaction").filter({hasText: /^Permission request:\s*Allow calculator\?/})
      .getByRole("button", {name:"allow_once"});
    const finished = page.getByText(/Run finished:/);
    for (let i = 0; i < 5; ++i) {
      await expect(allow.or(finished)).toBeVisible({timeout: 45_000});
      if (await finished.isVisible()) break;
      await allow.click();
      await expect(allow).toBeHidden();
    }
    await expect(finished).toHaveText("Run finished: completed");
    await expect(panel).toContainText("response format passed");
    await expect(page.getByText("Cleanup: done")).toBeVisible({timeout: 60_000});
    await expect(page.locator(".answer")).toHaveText(String(task.answer));
  });
}
