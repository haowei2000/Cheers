import { expect, test } from "@playwright/test";

test("switch gateways before signing in without losing input on cancel", async ({ page }) => {
  const previous = "https://previous.example";
  const next = "https://next.example";
  await page.addInitScript((base) => {
    Object.assign(window, { isTauri: true });
    if (!localStorage.getItem("cheers.server_base")) localStorage.setItem("cheers.server_base", base);
  }, previous);
  await page.route("**/api/v1/auth/capabilities*", (route) => route.fulfill({ json: { providers: {} } }));
  await page.route("https://offline.example/health", (route) => route.fulfill({ status: 503 }));
  await page.goto("/login?redirect=%2Fsettings");
  const trigger = page.getByRole("button", { name: "Switch server" });
  const address = page.getByLabel("Server address", { exact: true });
  const username = page.getByLabel("Username or Email", { exact: true });
  await username.fill("alice");
  await trigger.click();
  await expect(address).toHaveValue(previous);
  // The dialog defers focus restoration to the next frame. Opening it must
  // keep keyboard focus inside even after that frame has run.
  const dialog = page.getByRole("dialog");
  await dialog.evaluate(() => new Promise<void>(resolve => requestAnimationFrame(() => resolve())));
  await expect(dialog.locator(":focus")).toHaveCount(1);
  await address.fill("offline.example");
  await address.press("Enter");
  await expect(page.getByRole("alert")).toContainText("503");
  await page.keyboard.press("Escape");
  await expect(trigger).toBeFocused();
  await expect(username).toHaveValue("alice");
  await expect(page.getByText(previous, { exact: true })).toBeVisible();

  await trigger.click();
  await address.fill(next);
  const pendingHealth = page.waitForRequest(`${next}/health`);
  await page.route(`${next}/health`, () => { /* Keep the request pending until cancelled. */ });
  await address.press("Enter");
  await pendingHealth;
  await page.getByRole("button", { name: "Cancel", exact: true }).click();
  await expect(username).toHaveValue("alice");
  await page.unroute(`${next}/health`);
  await page.route(`${next}/health`, (route) => route.fulfill({ status: 200, body: "ok" }));
  await trigger.click();
  await expect(address).toHaveValue(previous);
  await address.fill(next);
  const newCapabilities = page.waitForRequest((req) => req.url().startsWith(`${next}/api/v1/auth/capabilities`));
  await address.press("Enter");
  await newCapabilities;
  await expect(page).toHaveURL(/\/login$|\/app\.html/);
  await expect(page.getByText(next, { exact: true })).toBeVisible();
  await expect(username).toHaveValue("");
});

test("web sign-in stays on its own origin", async ({ page }) => {
  await page.route("**/api/v1/auth/refresh", (route) => route.fulfill({ status: 401 }));
  await page.route("**/api/v1/auth/capabilities*", (route) => route.fulfill({ json: { providers: {} } }));
  await page.goto("/login");
  await expect(page.getByLabel("Username or Email", { exact: true })).toBeVisible();
  await expect(page.getByRole("button", { name: "Switch server" })).toHaveCount(0);
});
