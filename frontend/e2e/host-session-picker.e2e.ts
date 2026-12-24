import { expect, test } from "@playwright/test";

test("host session picker handles pagination and unavailable sessions on a phone", async ({ page }, testInfo) => {
  await page.setViewportSize({ width: 390, height: 844 });
  const host = { host_id: "host-1", bot_id: "bot-1", bot_name: "Codex", device_name: "Workstation", status: "active", online: true };
  await page.route("**/api/v1/fleet/hosts", route => route.fulfill({ json: { hosts: [host] } }));
  await page.route("**/api/v1/bots/bot-1/sessions/discover**", route => {
    const cursor = new URL(route.request().url()).searchParams.get("cursor");
    return route.fulfill({ json: cursor
      ? { source: "codex", sessions: [{ session_id: "picked", title: "A long project conversation", cwd: "/workspace/project", cwd_allowed: true, cwd_error: null, already_attached: false }], next_cursor: null }
      : { source: "codex", sessions: [{ session_id: "blocked", title: "Already in use", cwd: "/workspace/project", cwd_allowed: true, cwd_error: null, already_attached: true }], next_cursor: "page-2" },
    });
  });
  await page.goto("/dev/host-session-picker.html");
  const dialog = page.getByRole("dialog", { name: "Attach host session" });
  await expect(dialog).toBeVisible();
  await expect(dialog.getByRole("button", { name: "Attach Already in use" })).toBeDisabled();
  await dialog.getByRole("button", { name: "Load more sessions" }).click();
  await expect(dialog.getByRole("button", { name: "Attach A long project conversation" })).toBeVisible();
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(390);
  await page.screenshot({ path: testInfo.outputPath("picker-mobile.png") });
  await page.setViewportSize({ width: 1280, height: 900 });
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(1280);
  await page.screenshot({ path: testInfo.outputPath("picker-desktop.png") });
  await dialog.getByRole("button", { name: "Attach A long project conversation" }).click();
  await expect(page.getByRole("status", { name: "Selected session" })).toHaveText("picked");
  await expect(dialog).toBeHidden();
});
