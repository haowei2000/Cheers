import { expect, test } from "@playwright/test";

const endpoint = "**/channels/channel/permissions/approval/resolve";

for (const mcp of [true, false]) {
  test(mcp ? "MCP approval needs no delivery" : "ACP shows a saved but undelivered decision", async ({ page }) => {
    await page.route(endpoint, async (route) => {
      expect(route.request().postDataJSON()).toEqual({ option_id: "opaque" });
      await route.fulfill({ json: {
        ok: true, decision: "allow_once", delivered: false, delivery_state: mcp ? null : "failed",
      } });
    });
    await page.goto(mcp ? "/dev/interactions.html?mcp" : "/dev/interactions.html");
    await page.getByText("Allow once", { exact: true }).click();
    await expect(page.getByText("Approved", { exact: true })).toBeVisible();
    await expect(page.getByText(/not delivered/)).toHaveCount(mcp ? 0 : 1);
  });
}

test("a conflicting click cannot display a fabricated approval", async ({ page }) => {
  await page.route(endpoint, route => route.fulfill({
    status: 409, json: { detail: "approval already resolved" },
  }));
  await page.goto("/dev/interactions.html");
  await page.getByText("Allow once", { exact: true }).click();
  await expect(page.getByText(/already resolved/)).toBeVisible();
  await expect(page.getByText("Approved", { exact: true })).toHaveCount(0);
});
