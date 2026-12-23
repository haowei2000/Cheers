import { expect, test } from "@playwright/test";

test("Fleet host detail uses the page layout across widths", async ({ page }, testInfo) => {
  await page.goto("/dev/fleet-preview.html");
  await page.getByRole("button", { name: "Hosts", exact: true }).click();
  await page.getByRole("button", { name: "Open Local Mac" }).click();

  for (const width of [390, 768, 1280]) {
    await page.setViewportSize({ width, height: 900 });
    await expect(page.getByRole("heading", { name: "Device" })).toBeVisible();
    await expect(page.getByText("No bot bound")).toBeVisible();
    expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(width);
    if (width !== 768) await page.screenshot({ path: testInfo.outputPath(`host-detail-${width}.png`), fullPage: true });
  }

  await page.getByRole("button", { name: "Back to hosts" }).click();
  await expect(page.getByRole("button", { name: "Open Local Mac" })).toBeVisible();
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
