import { expect, test } from "@playwright/test";

test("Fleet host detail uses the page layout across widths", async ({ page }, testInfo) => {
  await page.route(/\/api\/v1\/bots\/bot-[12]\/sessions\/discover/, async (route) => {
    const url = new URL(route.request().url());
    const bot = url.pathname.includes("bot-1") ? "Code Reviewer" : "Research Assistant";
    const more = url.searchParams.has("cursor");
    await route.fulfill({ json: {
      source: "codex",
      sessions: [{ session_id: `${bot}-${more ? "second" : "first"}`, title: `${bot} ${more ? "follow-up" : "session"}`,
        cwd: "/workspace/project", updated_at: "2026-12-01T10:00:00Z", cwd_allowed: true,
        cwd_error: null, already_attached: more }],
      next_cursor: bot === "Code Reviewer" && !more ? "page-2" : null,
    } });
  });
  await page.goto("/dev/fleet-preview.html");
  await page.getByRole("button", { name: "Hosts", exact: true }).click();
  const rowHeight = async (name: string) => page.getByRole("button", { name: `Open ${name}` })
    .locator('xpath=ancestor::div[@data-item-kind="operations"]')
    .evaluate((row) => row.getBoundingClientRect().height);
  expect(await rowHeight("Local Mac")).toBe(await rowHeight("Spare Mac"));
  await page.getByRole("button", { name: "Open Local Mac" }).click();

  for (const width of [390, 768, 1280]) {
    await page.setViewportSize({ width, height: 900 });
    await expect(page.getByRole("heading", { name: "Device" })).toBeVisible();
    await expect(page.getByRole("heading", { name: "Agent sessions" })).toBeVisible();
    await expect(page.getByText("Code Reviewer session")).toBeVisible();
    await expect(page.getByText("Research Assistant session")).toBeVisible();
    expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(width);
    if (width !== 768) await page.screenshot({ path: testInfo.outputPath(`host-detail-${width}.png`), fullPage: true });
  }

  await page.getByRole("button", { name: "Load more Code Reviewer sessions" }).click();
  await expect(page.getByText("Code Reviewer follow-up")).toBeVisible();
  await expect(page.getByText("Attached", { exact: true })).toBeVisible();

  await page.getByRole("button", { name: "Back to hosts" }).click();
  await expect(page.getByRole("button", { name: "Open Local Mac" })).toBeVisible();
  await page.getByRole("button", { name: "Open Spare Mac" }).click();
  await expect(page.getByText("No active bot binding on this device.")).toBeVisible();
});

test("Fleet bot detail uses page tabs across widths", async ({ page }, testInfo) => {
  await page.goto("/dev/fleet-preview.html");
  await page.getByRole("button", { name: /Code Reviewer/ }).click();
  await expect(page.getByRole("tablist", { name: "Bot details" })).toBeVisible();

  for (const width of [390, 768, 1280]) {
    await page.setViewportSize({ width, height: 900 });
    await expect(page.getByText("Code Reviewer", { exact: true }).last()).toBeVisible();
    expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(width);
    if (width !== 768) await page.screenshot({ path: testInfo.outputPath(`bot-detail-${width}.png`), fullPage: true });
  }

  await page.getByRole("tab", { name: "Hosts" }).click();
  await expect(page.getByText("This bot has no hosts yet")).toBeVisible();
  await page.getByRole("button", { name: "Back to bots" }).click();
  await expect(page.getByRole("button", { name: /Code Reviewer/ })).toBeVisible();
});
