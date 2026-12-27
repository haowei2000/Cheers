import { expect, test } from "@playwright/test";

const labels = {
  idle: "Idle", running: "Running", requires_action: "Needs attention", unknown: "Unknown",
  busy: "Running", active: "Unknown", paused: "Paused", error: "Error", "future-status": "Unknown",
};

function rows(channel: string) {
  return {
    channel_id: channel,
    sessions: Object.keys(labels).map(status => ({
      bot_id: "shared", bot_name: "Shared bot", session_id: channel + status,
      status, role: "other", is_primary: false, workspace: { cwd: "/" + channel + "-" + status },
    })),
  };
}

test("WEB-01 picker and panel agree and discard late channel reads", async ({ page }) => {
  let release!: () => void;
  const delayed = new Promise<void>(resolve => { release = resolve; });
  let loadBeta!: () => void;
  const betaReady = new Promise<void>(resolve => { loadBeta = resolve; });
  let holdAlpha = false;
  await page.route("**/api/v1/channels/**", route =>
    route.fulfill({ json: route.request().url().endsWith("/members") ? [] : {} }));
  await page.route("**/fixture/channel.sessions.read/*", async route => {
    const channel = route.request().url().split("/").pop()!;
    if (channel === "alpha" && holdAlpha) await delayed;
    if (channel === "beta") await betaReady;
    await route.fulfill({ json: rows(channel) });
  });
  await page.goto("/dev/session-activity.html");
  const panel = page.getByRole("region", { name: "Session management" });
  const toggle = page.getByRole("button", { name: /session target/i });
  await expect(panel.getByText("alpha-idle", { exact: true })).toBeVisible();
  holdAlpha = true;
  const pending = page.waitForRequest("**/fixture/channel.sessions.read/alpha");
  await toggle.click();
  await pending;
  for (const [status, label] of Object.entries(labels)) {
    const title = "alpha-" + status;
    await expect(page.getByRole("option").filter({ hasText: title })).toContainText(label);
    await expect(panel.locator("[data-item-kind]").filter({ hasText: title })).toContainText(label);
  }
  await page.getByText("Switch to beta").click();
  await expect(panel.getByText("Loading…")).toBeVisible();
  await expect(page.getByText(/^alpha-/)).toHaveCount(0);
  loadBeta();
  await expect(panel.getByText("beta-idle", { exact: true })).toBeVisible();
  await toggle.click();
  const late = page.waitForResponse("**/fixture/channel.sessions.read/alpha");
  release();
  await (await late).finished();
  await page.waitForLoadState("networkidle");
  await expect(page.getByText(/^alpha-/)).toHaveCount(0);
  await expect(page.getByRole("option").filter({ hasText: "beta-idle" })).toBeVisible();
});

test("SES-03 shows gateway order and distinguishes unbind, rebind and close", async ({ page }) => {
  const candidates = [
    { session_id: "first", priority: 10, last_used_at: "2025-01-03" },
    { session_id: "second", priority: 20, last_used_at: "2025-01-01" },
    { session_id: "third", priority: 30, last_used_at: "2025-01-02" },
  ];
  let detached = false;
  await page.route("**/fixture/channel.sessions.read/alpha", route => {
    const sessions = candidates.filter(s => !detached || s.session_id !== "second")
      .sort((a, b) => a.priority - b.priority)
      .map((s, index) => ({
        ...s, bot_id: "shared", bot_name: "Shared bot", is_primary: index === 0,
        workspace: { cwd: "/" + s.session_id }, status: "busy", state: "requires_action",
      }));
    return route.fulfill({ json: { channel_id: "alpha", sessions } });
  });
  await page.route("**/api/v1/channels/**", route => {
    const req = route.request();
    if (req.url().endsWith("/members")) return route.fulfill({ json: [] });
    if (req.url().endsWith("/session-controls")) return route.fulfill({ json: {
      can_create_session: true, can_close_session: true, can_set_primary: true,
      allowed_modes: [], config_options: [], detached_session_ids: detached ? ["second"] : [],
    } });
    if (req.url().endsWith("/second/priority") && req.method() === "PUT") {
      candidates[1].priority = req.postDataJSON().priority;
    } else if (req.url().endsWith("/second/binding")) {
      detached = req.method() === "DELETE";
    } else if (req.url().endsWith("/second") && req.method() === "DELETE") {
      candidates.splice(1, 1);
    } else {
      return route.abort();
    }
    return route.fulfill({ json: { ok: true } });
  });
  await page.goto("/dev/session-activity.html");
  const panel = page.getByRole("region", { name: "Session management" });
  const items = panel.locator("[data-item-kind]");
  await expect(items.nth(1)).toContainText("second");
  const second = items.filter({ hasText: "second", has: page.getByRole("button", { name: "Close session" }) });
  await expect(second).toContainText("Needs attention");
  await second.getByRole("button", { name: "Show session details" }).click();
  const edit = panel.getByRole("button", { name: "Edit priority" });
  await edit.click();
  const priority = panel.getByLabel("Binding priority");
  await expect(priority).toBeFocused();
  await priority.press("Escape");
  await expect(priority).toHaveCount(0);
  await edit.press("Enter");
  await expect(priority).toBeFocused();
  await priority.fill("100");
  await panel.getByRole("button", { name: "Cancel editing priority" }).click();
  await edit.click();
  await expect(priority).toHaveValue("20");
  await priority.fill("-1");
  await expect(panel.getByRole("button", { name: "Save priority" })).toBeDisabled();
  await priority.fill("0");
  await panel.getByRole("button", { name: "Save priority" }).click();
  await expect(items.first()).toContainText("second");
  await expect(second).toContainText("Primary");
  const toggle = page.getByRole("button", { name: /session target/i });
  await toggle.click();
  const choice = page.getByRole("option").filter({ hasText: "second" });
  await expect(choice).toContainText("primary");
  await expect(choice).toContainText("Needs attention");
  await page.keyboard.press("Escape");
  await panel.getByText("Unbind", { exact: true }).click();
  await expect(second).toHaveCount(0);
  await expect(panel.getByText("Unbound sessions")).toBeVisible();
  const unbound = items.filter({ hasText: "second", has: page.getByRole("button", { name: "Rebind" }) });
  await expect(unbound).toContainText("Shared bot");
  await unbound.getByRole("button", { name: "Rebind" }).click();
  await expect(panel.getByText("Unbound sessions")).toHaveCount(0);
  await expect(second).toContainText("Primary");
  await second.getByRole("button", { name: "Close session" }).click();
  await panel.getByText("Cancel", { exact: true }).click();
  await expect(second).toBeVisible();
  await second.getByRole("button", { name: "Close session" }).click();
  await panel.getByText("Confirm close").click();
  await expect(items).toHaveCount(2);
  await expect(items.first()).toContainText("Primary");
  await expect(panel.getByText("Rebind")).toHaveCount(0);
});
