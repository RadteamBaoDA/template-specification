import { expect, test } from "@playwright/test";
import { openChat, sendPrompt, signIn } from "./helpers";

const answer = (page: import("@playwright/test").Page) => page.locator(".answer");

test("send, approve the permission once, and read the answer exactly once", async ({ page }) => {
  await signIn(page);
  await openChat(page);
  await sendPrompt(page, "Create hello.txt");
  await expect(page.getByText("Permission request:")).toBeVisible();
  await page.getByRole("button", { name: "allow_once" }).click();
  await expect(answer(page)).toHaveText("hello");
  await expect(answer(page)).toHaveCount(1);
  await expect(page.getByText("Run finished: completed")).toBeVisible();
  // The tool call went through the permission gate and finished cleanly.
  await expect(page.locator("details.tool summary")).toHaveText("write · finished");
  // Usage is summed over both model calls (30+40 in, 5+12 out) as streamed through the scoped proxy.
  await expect(page.getByText("Input tokens: 70")).toBeVisible();
  await expect(page.getByText("Output tokens: 17")).toBeVisible();
  await expect(page.getByText("Cleanup: done")).toBeVisible({ timeout: 60_000 });
});

test("truncated model output fails even after agent_end", async ({ page }) => {
  await signIn(page);
  await openChat(page);
  await sendPrompt(page, "Truncated reply");
  await expect(answer(page)).toHaveText("partial");
  await expect(page.getByText("Error: output_truncated")).toBeVisible();
  await expect(page.getByText("Run finished: failed")).toBeVisible();
});

test("free text is a valid alternative to an offered choice", async ({ page }) => {
  await signIn(page);
  await openChat(page);
  await sendPrompt(page, "Choose colour");
  await expect(page.getByLabel("Red")).toBeVisible();
  await expect(page.getByRole("button", {name:"Submit"})).toBeDisabled();
  await page.getByLabel("Answer", {exact:true}).fill("blue");
  await page.getByRole("button", {name:"Submit"}).click();
  await expect(answer(page)).toHaveText("hello");
  await expect(page.getByText("Run finished: completed")).toBeVisible();
});

test("reconnecting permits a manual retry, stopping retires the pending action", async ({page}) => {
  await signIn(page);
  await openChat(page);
  await sendPrompt(page,"Cancel permission");
  const allow = page.getByRole("button",{name:"allow_once"});
  await page.route("**/interactions", route => route.fulfill({status:409,json:{error:"agent_reconnecting"}}), {times:1});
  await allow.click();
  await expect(page.getByText(/Agent reconnecting/)).toBeVisible();
  await expect(allow).toBeEnabled();
  await page.getByRole("button",{name:"Stop",exact:true}).click();
  await expect(page.getByText("Cleanup: done")).toBeVisible({timeout:60_000});
  await expect(allow).toHaveCount(0);
  await page.getByRole("button",{name:"New run"}).click();
  await page.getByRole("button",{name:/Cancel permission.*cancelled/}).first().click();
  await expect(allow).toHaveCount(0);
});

test("two tabs on one permission: one reply reaches the agent, the stale one gets 409", async ({ page }) => {
  await signIn(page);
  await openChat(page);
  await sendPrompt(page, "Create hello.txt");
  await expect(page.getByRole("button", { name: "allow_once" })).toBeVisible();

  const second = await page.context().newPage();
  await second.goto("/");
  await expect(second.getByRole("button", { name: "Chat" })).toBeVisible();
  await second.getByRole("button", { name: "Chat" }).click();
  await expect(second.getByRole("button", { name: "allow_once" })).toBeVisible();

  // Both tabs answer; exactly one POST can win.
  await Promise.allSettled([
    page.getByRole("button", { name: "allow_once" }).click(),
    second.getByRole("button", { name: "allow_once" }).click(),
  ]);

  // The second tab cannot resubmit: the same requestId is stale now.
  const sessions = await second.request.get("/api/agent/sessions");
  const [latest] = (await sessions.json()) as { id: string }[];
  const stale = await second.request.post(`/api/agent/sessions/${latest.id}/interactions`, {
    data: { requestId: "int-0", decision: "allow_once" },
  });
  expect(stale.status()).toBe(409);
  await expect(second.getByRole("button", { name: "allow_once" })).toHaveCount(0);
  await expect(answer(page)).toHaveText("hello");
  await expect(answer(page)).toHaveCount(1);
  await second.close();
});

test("reload during the stream reattaches and shows the text once", async ({ page }) => {
  await signIn(page);
  await openChat(page);
  await sendPrompt(page, "slow-finish reply");
  await expect(answer(page)).toHaveText("hel");
  await page.reload();
  await expect(answer(page)).toHaveText("hello");
  await expect(answer(page)).toHaveCount(1);
});

test("literal HTML from the model renders as text", async ({ page }) => {
  await signIn(page);
  await openChat(page);
  await sendPrompt(page, "Echo <b>x</b>");
  await expect(answer(page)).toHaveText("<b>x</b>");
  await expect(page.locator(".answer b")).toHaveCount(0);
});

test("stop cancels the run and shows cleanup completing", async ({ page }) => {
  await signIn(page);
  await openChat(page);
  await sendPrompt(page, "slow run to stop");
  await expect(answer(page)).toContainText(".");
  await page.getByRole("button", { name: "Stop", exact: true }).click();
  await expect(page.getByText("Run finished: cancelled")).toBeVisible();
  await expect(page.getByText("Cleanup: done")).toBeVisible({ timeout: 60_000 });
});
