import { expect, test } from "@playwright/test";

test("Fleet host detail uses the page layout across widths", async ({ page }, testInfo) => {
  await page.route(/\/api\/v1\/bots\/bot-1\/hosts$/, (route) => route.fulfill({ json: { hosts: [{
    host_id: "device-1", bot_id: "bot-1", device_name: "Local Mac", agent_type: "claude-code",
    credential_prefix: "chr_live_9a2f", status: "active", online: true, connector_version: "0.4.2",
    credential_rotated_at: "2026-12-01T10:00:00Z", created_at: "2026-12-01T10:00:00Z",
    last_seen_at: "2026-12-23T06:04:30Z", connected_at: "2026-12-23T06:00:00Z",
    mcp_connection_state: "connected", mcp_header_refresh: true,
    mcp_delivery: { modes: ["acp"], mode: "acp", reason: "Available over ACP" },
    agent_profile: { id: "claude-code", display_name: "Claude Code", login_hint: "" },
  }] } }));
  await page.route(/\/api\/v1\/bots\/bot-3\/hosts$/, (route) => route.fulfill({ json: { hosts: [{
    host_id: "device-3", bot_id: "bot-3", device_name: "Unnamed terminal", agent_type: "codex",
    credential_prefix: "", status: "disabled", online: false, connector_version: null,
    credential_rotated_at: "2026-12-23T06:04:30Z", created_at: "2026-12-23T06:04:30Z",
    mcp_connection_state: "unconfigured",
  }] } }));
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
  await expect(page.getByText("Local Mac", { exact: true })).toHaveCount(1);
  await expect(page.getByText("Host device-3", { exact: true })).toHaveCount(1);
  const rowHeight = async (name: string) => page.getByRole("button", { name: `Open ${name}` })
    .evaluate((row) => row.getBoundingClientRect().height);
  expect(await rowHeight("Local Mac")).toBe(await rowHeight("Spare Mac"));
  await page.getByRole("button", { name: "Open Local Mac" }).getByText("Local Mac", { exact: true }).click();
  await expect(page.getByRole("tablist", { name: "Host details" })).toBeVisible();

  await page.getByRole("button", { name: "Disable", exact: true }).click();
  await expect(page.getByText("Disable this device?")).toBeVisible();
  await page.getByRole("button", { name: "Cancel" }).click();

  for (const width of [390, 768, 1280]) {
    await page.setViewportSize({ width, height: 900 });
    await expect(page.getByText("Allowed roots")).toHaveCount(0);
    await expect(page.getByText("System permissions")).toHaveCount(0);
    await expect(page.getByRole("button", { name: "Delete host" })).toBeVisible();
    await expect(page.getByRole("button", { name: "Manage host tags" })).toBeVisible();
    await expect(page.getByText("Name", { exact: true }).locator("xpath=..").locator("button")).toHaveCount(0);
    await expect(page.locator('[data-badge-tone="success"]').getByText("Active", { exact: true })).toBeVisible();
    expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(width);
    if (width !== 768) await page.screenshot({ path: testInfo.outputPath(`host-device-${width}.png`), fullPage: true });
    await page.getByRole("tab", { name: "Sessions" }).click();
    await expect(page.getByRole("tab", { name: "Sessions" })).toHaveAttribute("aria-selected", "true");
    await expect(page.getByText("Discovered sessions")).toHaveCount(0);
    await expect(page.getByText("Code Reviewer session")).toBeVisible();
    await expect(page.getByText("Research Assistant session")).toBeVisible();
    await expect(page.getByRole("button", { name: "View Code Reviewer Code Reviewer session" })).toBeVisible();
    expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(width);
    if (width !== 768) await page.screenshot({ path: testInfo.outputPath(`host-detail-${width}.png`), fullPage: true });
    await page.getByRole("tab", { name: "Device" }).click();
  }

  await page.getByRole("tab", { name: "Sessions" }).click();
  const sessionRow = page.getByRole("button", { name: "View Code Reviewer Code Reviewer session" });
  await sessionRow.click();
  await expect(page.getByText("Code Reviewer-first", { exact: true })).toBeVisible();
  await expect(page.getByText("/workspace/project", { exact: true }).first()).toBeVisible();
  await expect(page.getByText("Not attached", { exact: true })).toBeVisible();
  await expect(page.getByRole("button", { name: "Open as channel" })).toBeVisible();
  await page.setViewportSize({ width: 390, height: 900 });
  await page.screenshot({ path: testInfo.outputPath("host-session-detail-mobile.png"), fullPage: true });
  await page.getByRole("button", { name: "Back to sessions" }).click();
  await page.getByRole("button", { name: "Load more Code Reviewer sessions" }).click();
  await expect(page.getByText("Code Reviewer follow-up")).toBeVisible();
  await page.getByRole("button", { name: "View Code Reviewer Code Reviewer follow-up" }).click();
  await expect(page.getByText("Attached", { exact: true })).toBeVisible();

  await page.getByRole("tab", { name: "Agent" }).click();
  await expect(page.getByText("Skills")).toHaveCount(0);
  await expect(page.getByRole("button", { name: "Open bot settings", exact: true })).toBeVisible();
  await expect(page.getByText("MCP check")).toHaveCount(0);
  await expect(page.getByText("Claude", { exact: true })).toBeVisible();
  await page.screenshot({ path: testInfo.outputPath("active-host-agent.png"), fullPage: true, animations: "disabled" });
  await page.getByRole("tab", { name: "Connection" }).click();
  await expect(page.getByText("Device & credentials")).toBeVisible();
  await expect(page.getByText("MCP check")).toBeVisible();
  await page.screenshot({ path: testInfo.outputPath("active-host-connection.png"), fullPage: true, animations: "disabled" });

  let disabled = false;
  await page.route("**/api/v1/bots/bot-1/hosts/device-1/disable", async route => {
    disabled = route.request().method() === "POST";
    await route.fulfill({ json: { status: "disabled" } });
  });
  await page.getByRole("button", { name: "More actions for Local Mac" }).click();
  await page.getByText("Disable this bot binding", { exact: true }).click();
  await expect(page.getByText("Disable this bot binding?")).toBeVisible();
  expect(disabled).toBe(false);
  await page.getByRole("button", { name: "Disable", exact: true }).click();
  await expect.poll(() => disabled).toBe(true);

  await page.getByRole("button", { name: "Back to hosts" }).click();
  await expect(page.getByRole("button", { name: "Open Local Mac" })).toBeVisible();
  await page.getByRole("button", { name: "Open Spare Mac" }).click();
  await page.getByRole("button", { name: "Delete host" }).click();
  await expect(page.getByText("Delete this host?")).toBeVisible();
  await page.getByRole("button", { name: "Cancel" }).click();
  let deletedHostId: string | null = null;
  await page.route(/\/api\/v1\/me\/hosts\/device-2$/, async (route) => {
    deletedHostId = route.request().method() === "DELETE" ? "device-2" : null;
    await route.fulfill({ json: { host_id: "device-2", deleted: true } });
  });
  await page.getByRole("button", { name: "Delete host" }).click();
  await page.getByRole("button", { name: "Delete", exact: true }).click();
  await expect.poll(() => deletedHostId).toBe("device-2");
  await page.getByRole("tab", { name: "Sessions" }).click();
  await expect(page.getByText("No active agent connection.", { exact: false })).toBeVisible();

  await page.getByRole("button", { name: "Back to hosts" }).click();
  await page.getByRole("button", { name: "Open Host device-3" }).click();
  await page.getByRole("tab", { name: "Agent" }).click();
  await expect(page.getByRole("tab", { name: "Agent" })).toHaveAttribute("aria-selected", "true");
  await expect(page.getByText("Agent type")).toBeVisible();
  await expect(page.getByText("Unknown", { exact: true })).toHaveCount(0);
  await page.screenshot({ path: testInfo.outputPath("disabled-binding-agent.png"), fullPage: true, animations: "disabled" });
  await page.getByRole("tab", { name: "Connection" }).click();
  await expect(page.getByText("Activate this binding to reconnect the bot.")).toBeVisible();
  await expect(page.getByText("Credential updated")).toHaveCount(0);
  await expect(page.getByText("Key prefix")).toHaveCount(0);
  await page.screenshot({ path: testInfo.outputPath("disabled-binding-connection.png"), fullPage: true, animations: "disabled" });
  await page.setViewportSize({ width: 390, height: 900 });
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(390);
  await page.screenshot({ path: testInfo.outputPath("disabled-binding-connection-mobile.png"), fullPage: true, animations: "disabled" });
});

test("Blocked host sessions explain folder access without granting it in a browser", async ({ page }, testInfo) => {
  await page.route(/\/api\/v1\/bots\/bot-[12]\/sessions\/discover/, (route) => route.fulfill({ json: {
    source: "codex", sessions: [{ session_id: "external-1", title: "External work",
      cwd: "/Users/example/client's project", updated_at: "2026-12-23T06:04:30Z",
      cwd_allowed: false, cwd_error: "cwd is outside local allowed workspace roots", already_attached: false }],
    next_cursor: null,
  } }));
  await page.goto("/dev/fleet-preview.html");
  await page.getByRole("button", { name: "Hosts", exact: true }).click();
  await page.getByRole("button", { name: "Open Local Mac" }).click();
  await page.getByRole("tab", { name: "Sessions" }).click();
  const sessionRow = page.getByRole("button", { name: "View Code Reviewer External work" }).first();
  await sessionRow.focus();
  await sessionRow.press("Enter");
  await page.getByRole("button", { name: "Folder access" }).first().click();
  const dialog = page.getByRole("dialog", { name: "Folder access" });
  await expect(dialog).toContainText("/Users/example/client's project");
  await expect(dialog).toContainText("A browser cannot change the host's filesystem policy.");
  await expect(dialog.locator("code")).toContainText("allow-root --binding-id 'binding-1' --path '/Users/example/client'\"'\"'s project'");
  await expect(dialog.getByRole("button", { name: "Copy folder access command" })).toBeVisible();
  await expect(dialog.getByRole("button", { name: "Allow folder" })).toHaveCount(0);
  await page.setViewportSize({ width: 390, height: 900 });
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(390);
  await page.screenshot({ path: testInfo.outputPath("host-folder-access-command.png"), fullPage: true });
});

test("Create workspace from a host imports each eligible session", async ({ page }, testInfo) => {
  const calls: string[] = [];
  let failSecond = true;
  await page.route(/\/api\/v1\/bots\/bot-[12]\/sessions\/discover/, (route) => {
    const url = new URL(route.request().url());
    const bot = url.pathname.includes("bot-1") ? "bot-1" : "bot-2";
    const second = url.searchParams.has("cursor");
    return route.fulfill({ json: {
      source: "codex",
      sessions: bot === "bot-1" && !second ? [
        { session_id: "one", title: "First", cwd: "/workspace/one", updated_at: null,
          cwd_allowed: true, cwd_error: null, already_attached: false },
      ] : bot === "bot-1" ? [
        { session_id: "blocked", title: "Blocked", cwd: "/private", updated_at: null,
          cwd_allowed: false, cwd_error: "cwd is outside local allowed workspace roots", already_attached: false },
        { session_id: "attached", title: "Attached", cwd: "/workspace/old", updated_at: null,
          cwd_allowed: true, cwd_error: null, already_attached: true },
      ] : [
        { session_id: "two", title: "Second", cwd: "/workspace/two", updated_at: null,
          cwd_allowed: true, cwd_error: null, already_attached: false },
      ],
      next_cursor: bot === "bot-1" && !second ? "page-2" : null,
    } });
  });
  await page.route(/\/api\/v1\/workspaces$/, (route) => {
    calls.push("workspace");
    return route.fulfill({ json: { workspace_id: "ws-1", name: "Local Mac" } });
  });
  await page.route(/\/api\/v1\/workspaces\/ws-1\/members$/, (route) => {
    calls.push(`workspace-bot:${route.request().postDataJSON().member_id}`);
    return route.fulfill({ json: { status: "active" } });
  });
  await page.route(/\/api\/v1\/channels$/, (route) => {
    calls.push("channel");
    return route.fulfill({ json: { channel_id: "ch-1", workspace_id: "ws-1", name: "Sessions" } });
  });
  await page.route(/\/api\/v1\/channels\/ch-1\/members$/, (route) => {
    calls.push(`channel-bot:${route.request().postDataJSON().member_id}`);
    return route.fulfill({ json: { status: "active" } });
  });
  await page.route(/\/api\/v1\/channels\/ch-1\/bots\/bot-[12]\/sessions\/attach$/, (route) => {
    const ref = route.request().postDataJSON().ref;
    calls.push(`attach:${ref}`);
    if (ref === "two" && failSecond) {
      failSecond = false;
      return route.fulfill({ status: 500, json: { detail: "Temporary attach failure" } });
    }
    return route.fulfill({ json: { session_id: "new-session", title: null, cwd: "/workspace" } });
  });

  await page.goto("/dev/fleet-preview.html");
  await page.getByRole("button", { name: "Hosts", exact: true }).click();
  await page.getByRole("button", { name: "Open Local Mac" }).click();
  await page.getByRole("tab", { name: "Sessions" }).click();
  await page.getByRole("button", { name: "Create workspace from host" }).click();
  const dialog = page.getByRole("dialog", { name: "Create workspace from host" });
  await expect(dialog.getByText("2 ready to import")).toBeVisible();
  await expect(dialog.getByText("2 unavailable or already attached")).toBeVisible();
  await page.setViewportSize({ width: 390, height: 900 });
  await page.screenshot({ path: testInfo.outputPath("host-workspace-mobile.png"), fullPage: true });
  await dialog.getByRole("button", { name: "Create", exact: true }).click();
  await expect.poll(() => calls).toEqual([
    "workspace", "workspace-bot:bot-1", "workspace-bot:bot-2", "channel",
    "channel-bot:bot-1", "channel-bot:bot-2", "attach:one", "attach:two",
  ]);
  await expect(dialog.getByRole("alert")).toContainText("Temporary attach failure");
  await expect(dialog.getByText("Imported", { exact: true })).toBeVisible();
  await dialog.getByRole("button", { name: "Retry" }).click();
  await expect.poll(() => calls.filter((call) => call === "attach:two").length).toBe(2);
  expect(calls.filter((call) => call === "workspace")).toHaveLength(1);
  expect(calls.filter((call) => call === "channel")).toHaveLength(1);
  expect(calls.filter((call) => call === "attach:one")).toHaveLength(1);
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
