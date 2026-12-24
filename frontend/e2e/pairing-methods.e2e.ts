import { execFileSync } from "node:child_process";
import { expect, test } from "@playwright/test";

test("pairing methods show one code block and separate instructions", async ({ page }, testInfo) => {
  await page.goto("/dev/pairing-preview.html");
  const methods = page.getByRole("tablist", { name: "Connection method" });
  const dialog = page.getByRole("dialog", { name: "Connect a device" });

  for (const width of [390, 768, 1280]) {
    await page.setViewportSize({ width, height: 900 });
    await expect(methods).toBeVisible();
    await expect(dialog.locator("pre")).toHaveCount(1);
    expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(width);
    if (width !== 768) await page.screenshot({ path: testInfo.outputPath(`pairing-agent-${width}.png`), fullPage: true });
  }

  await methods.getByRole("tab", { name: "Run in terminal" }).click();
  await expect(dialog.locator("pre")).toContainText("CHEERS_PAIRING_CODE");
  await expect(dialog.locator("pre")).not.toContainText("Connect the Cheers bot");
  await expect(dialog.getByText("On the host computer, run this command in Bash.", { exact: false })).toBeVisible();

  await methods.getByRole("tab", { name: "Manual setup" }).click();
  await expect(methods.getByRole("tab", { name: "Manual setup" })).toHaveAttribute("aria-selected", "true");
  await expect(methods.getByRole("tab", { name: "Ask your agent" })).toHaveAttribute("aria-selected", "false");
  await expect(dialog.locator("pre")).toContainText("cce-acp-connector start");
  await expect(dialog.locator("pre")).toContainText("/hosts/redeem");
  await expect(dialog.locator("pre")).toHaveCount(1);
  execFileSync("bash", ["-n"], { input: await dialog.locator("pre").innerText() });
  expect(await dialog.locator("pre").evaluate((code) => getComputedStyle(code).backgroundColor))
    .not.toBe(await dialog.evaluate((surface) => getComputedStyle(surface).backgroundColor));
  await page.screenshot({ path: testInfo.outputPath("pairing-manual.png"), fullPage: true });

  await page.evaluate(() => localStorage.setItem("cheers.theme", "dark"));
  await page.reload();
  await expect(page.locator("html")).toHaveAttribute("data-theme", "dark");
  await expect(page.getByRole("dialog", { name: "Connect a device" }).locator("pre")).toHaveCount(1);
  await page.screenshot({ path: testInfo.outputPath("pairing-agent-dark.png"), fullPage: true });
});
