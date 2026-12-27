import { expect, test } from "@playwright/test";

const bot = {
  bot_id: "bot-1", username: "reviewer", display_name: "Code Reviewer",
  can_manage: true, is_online: true, description: "Reviews code changes.",
};
const fleetBot = {
  bot_id: "bot-1", bot_name: "Code Reviewer", online: true,
  busy_sessions: 0, idle_sessions: 0, status_text: null, status_emoji: null,
  cost_today_usd: 0, pending_count: 0,
};
const host = {
  host_id: "host-1", bot_id: "bot-1", bot_name: "Code Reviewer",
  bot_username: "reviewer", device_name: "Local Mac", agent_type: "codex",
  credential_prefix: "test", status: "active", online: true,
  created_at: "2026-12-01T10:00:00Z", mcp_connection_state: "connected",
};
const device = {
  host_id: "host-1", uri: "cheers:host/host-1", device_name: "Local Mac",
  credential_prefix: "test", status: "active", connector_version: "0.1.61",
  capabilities: null, allowed_roots: ["/workspace/project"], last_seen_at: null,
  connected_at: null, created_at: "2026-12-01T10:00:00Z",
  updated_at: "2026-12-01T10:00:00Z",
  bindings: [{ binding_id: "binding-1", bot_id: "bot-1", bot_uri: "cheers:bot/bot-1",
    username: "reviewer", display_name: "Code Reviewer", avatar_url: null,
    agent_type: "codex", status: "active", root_scope: null }],
};

test("Fleet details have durable routes and return to the invoking page", async ({ page }, testInfo) => {
  let description = bot.description;
  await page.route("**/api/v1/**", async (route) => {
    const path = new URL(route.request().url()).pathname.slice("/api/v1".length);
    if (path === "/bots/bot-1/profile" && route.request().method() === "PATCH") {
      description = (route.request().postDataJSON() as { description: string }).description;
      await route.fulfill({ json: {} });
      return;
    }
    const data: Record<string, unknown> = {
      "/auth/refresh": { access_token: "test-token", user_id: "user-1", username: "tester", role: "user" },
      "/fleet": { approvals: [], bots: [fleetBot] },
      "/bots": [{ ...bot, description }],
      "/fleet/hosts": { hosts: [host] },
      "/me/hosts": { hosts: [device] },
      "/fleet/audit": { events: [], next_cursor: null },
      "/bots/bot-1/hosts": { hosts: [host] },
    };
    await route.fulfill({ json: data[path] ?? {} });
  });

  await page.goto("/fleet/bots/bot-1/overview");
  await expect(page.getByRole("tablist", { name: "Bot details" })).toBeVisible();
  await page.getByRole("tab", { name: "Hosts" }).click();
  await expect(page).toHaveURL(/\/fleet\/bots\/bot-1\/terminals$/);
  await page.getByRole("button", { name: /View host Local Mac/ }).click();
  await expect(page).toHaveURL(/\/fleet\/hosts\/host-1\/bot-1$/);
  await expect(page.getByText("Device & credentials")).toBeVisible();
  await page.setViewportSize({ width: 390, height: 900 });
  await page.screenshot({ path: testInfo.outputPath("bound-host-390.png"), fullPage: true });

  await page.getByRole("button", { name: "Back to bots" }).click();
  await expect(page).toHaveURL(/\/fleet\/bots\/bot-1\/terminals$/);
  await page.goto("/fleet/hosts/host-1/bot-1");
  await expect(page.getByText("Device & credentials")).toBeVisible();
  await page.goto("/fleet/hosts/host-1/missing-bot");
  await expect(page.getByText("Host unavailable")).toBeVisible();
  await page.goto("/fleet/bots/bot-1/overview");
  await page.getByRole("textbox", { name: "Bot description" }).fill("Updated description");
  await page.getByRole("button", { name: "Back to bots" }).click();
  await expect(page).toHaveURL(/\/fleet\/bots$/);
  expect(description).toBe("Updated description");
});

test("An external host session opens as a private Code channel", async ({ page }) => {
  const requests: string[] = [];
  await page.route("**/api/v1/**", async (route) => {
    const url = new URL(route.request().url());
    const path = url.pathname.slice("/api/v1".length);
    if (route.request().method() !== "GET") requests.push(`${route.request().method()} ${path}`);
    const data: Record<string, unknown> = {
      "/auth/refresh": { access_token: "test-token", user_id: "user-1", username: "tester", role: "user" },
      "/fleet": { approvals: [], bots: [fleetBot] },
      "/bots": [bot],
      "/fleet/hosts": { hosts: [host] },
      "/me/hosts": { hosts: [device] },
      "/fleet/audit": { events: [], next_cursor: null },
      "/bots/bot-1/sessions/discover": { source: "codex", sessions: [{ session_id: "native-1", title: "Existing work",
        cwd: "/workspace/project", updated_at: "2026-12-01T10:00:00Z", cwd_allowed: true, cwd_error: null,
        already_attached: false }], next_cursor: null },
      "/workspaces/personal": { workspace_id: "workspace-1", name: "Personal", kind: "personal" },
      "/channels": { channel_id: "channel-1", workspace_id: "workspace-1", name: "Existing work", type: "private" },
      "/channels/channel-1/bots/bot-1/sessions/attach": { session_id: "cheers-1", title: "Existing work", cwd: "/workspace/project" },
    };
    await route.fulfill({ json: data[path] ?? {} });
  });

  await page.goto("/fleet/hosts/host-1/sessions");
  await expect(page.getByRole("tab", { name: "Sessions" })).toHaveAttribute("aria-selected", "true");
  await page.getByRole("button", { name: "View Existing work" }).dblclick();
  await expect(page).toHaveURL(/\/fleet\/hosts\/host-1\/sessions\/bot-1\/native-1$/);
  await page.getByRole("button", { name: "Open as channel" }).click();
  await expect(page.getByRole("textbox", { name: "Channel name" })).toHaveValue("Existing work");
  await page.getByRole("button", { name: "Create", exact: true }).click();
  await expect(page).toHaveURL(/\/chat\/workspace-1\/channel-1$/);
  expect(requests).toContain("POST /channels/channel-1/bots/bot-1/sessions/attach");
  expect(requests).toContain("POST /channels/channel-1/bots/bot-1/sessions/cheers-1/primary");
});

test("Bot tool permissions save one operation and keep the requester limit", async ({ page }, testInfo) => {
  const permissions: Record<string, string> = { "files.write": "deny" };
  const writes: unknown[] = [];
  await page.route("**/api/v1/**", async (route) => {
    const path = new URL(route.request().url()).pathname.slice("/api/v1".length);
    if (path === "/bots/bot-1/mcp-policy" && route.request().method() === "PUT") {
      const body = route.request().postDataJSON() as { permission: string; effect: string };
      writes.push(body);
      permissions[body.permission] = body.effect;
    }
    const data: Record<string, unknown> = {
      "/auth/refresh": { access_token: "test-token", user_id: "user-1", username: "tester", role: "user" },
      "/fleet": { approvals: [], bots: [fleetBot] },
      "/bots": [bot],
      "/bots/bot-1/hosts": { hosts: [host] },
      "/bots/bot-1/permissions": {
        posture: { agent_type: "codex", allowed_modes: [] },
        config_options: { advertised: [], desired: {} },
      },
      "/bots/bot-1/event-access": { rules: [], groups: [], effective: [], initiate_events: [], see_events: [], respond_events: [] },
      "/bots/bot-1/bot-grants": { grants: [], grant_kinds: [], subjects: [] },
      "/bots/bot-1/mcp-policy": {
        bot_id: bot.bot_id, permissions,
        defaults: {
          "channel.read": "allow", "channel.write": "allow", "messages.write": "allow",
          "files.read": "allow", "files.write": "allow", "files.delete": "ask",
          "workspace.read": "allow", "membership.write": "allow", "profile.write": "allow",
        },
        approvable: ["messages.write", "files.write", "files.delete"],
      },
    };
    await route.fulfill({ json: data[path] ?? {} });
  });

  await page.goto("/fleet/bots/bot-1/agent");
  const write = page.getByRole("button", { name: "Create, edit and upload files", exact: true });
  await expect(write).toHaveText("Deny");
  await write.click();
  await page.getByRole("option", { name: "Ask every time" }).click();
  await expect(write).toHaveText("Ask every time");
  expect(writes).toEqual([{ permission: "files.write", effect: "ask" }]);
  const read = page.getByRole("button", { name: "Read files and artifacts", exact: true });
  await read.click();
  await expect(page.getByRole("option", { name: "Ask every time" })).toHaveCount(0);
  await page.keyboard.press("Escape");
  await page.reload();
  await expect(write).toHaveText("Ask every time");
  await expect(page.getByText(/Both the bot and the requester need access/)).toBeVisible();
  for (const width of [390, 768, 1280]) {
    await page.setViewportSize({ width, height: width === 390 ? 1400 : 900 });
    await write.scrollIntoViewIfNeeded();
    const section = write.locator("xpath=ancestor::section[1]");
    expect(await section.evaluate((node) => node.scrollWidth <= node.clientWidth)).toBe(true);
    await section.screenshot({ path: testInfo.outputPath("tool-permissions-" + width + ".png") });
  }
});
