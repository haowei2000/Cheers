import { expect, test } from "@playwright/test";

for (const attachFails of [false, true]) test(
  attachFails ? "a failed attach leaves the created channel reachable" : "an existing host session creates a private Code channel",
  async ({ page }) => {
  const writes: Array<{ path: string; method: string; body: unknown }> = [];
  await page.route("**/api/v1/**", route => {
    const request = route.request();
    const path = new URL(request.url()).pathname.replace("/api/v1", "");
    if (request.method() !== "GET") writes.push({ path, method: request.method(), body: request.postDataJSON() });
    if (path === "/fleet/hosts") return route.fulfill({ json: { hosts: [{ host_id: "host-1", bot_id: "bot-1", bot_name: "Codex", device_name: "Workstation", status: "active", online: true }] } });
    if (path === "/bots/bot-1/sessions/discover") return route.fulfill({ json: { source: "codex", sessions: [{ session_id: "session-1", title: "Fix login", cwd: "/workspace/project", cwd_allowed: true, cwd_error: null, already_attached: false }], next_cursor: null } });
    if (path === "/channels" && request.method() === "POST") return route.fulfill({ json: { channel_id: "channel-1", workspace_id: "workspace-1", name: "Fix login", type: "private", kind: "text" } });
    if (path === "/channels/channel-1/bots/bot-1/sessions/attach") return route.fulfill(attachFails
      ? { status: 503, json: { detail: "The host is temporarily unavailable" } }
      : { json: { session_id: "cheers-session-1", title: "Fix login", cwd: "/workspace/project" } });
    if (path === "/channels/channel-1/bots/bot-1/sessions/cheers-session-1/primary") return route.fulfill({ json: {} });
    if (path === "/channels/channel-1/profile/code") return route.fulfill({ json: {} });
    return route.abort();
  });
  await page.goto("/dev/quick-channel.html");
  const dialog = page.getByRole("dialog", { name: "New channel" });
  await dialog.getByRole("radio", { name: "Code" }).click();
  await dialog.getByRole("radiogroup", { name: "Repository source" }).getByRole("radio", { name: "Session" }).click();
  await expect(dialog.getByRole("radio", { name: "Private" })).toHaveAttribute("aria-checked", "true");
  await expect(dialog.getByRole("radio", { name: "Public" })).toBeDisabled();
  await dialog.getByRole("button", { name: "Choose" }).click();
  const picker = page.getByRole("dialog", { name: "Choose host session" });
  await picker.getByRole("button", { name: "Choose Fix login" }).click();
  await expect(dialog.getByRole("textbox", { name: "Channel name" })).toHaveValue("Fix login");
  await dialog.getByRole("button", { name: "Create", exact: true }).click();
  await expect(dialog).toBeHidden();
  await expect(page.getByRole("status", { name: "Selected channel" })).toHaveText("channel-1");
  if (attachFails) {
    await expect(page.getByText("Channel created, but session attach needs retry", { exact: false })).toBeVisible();
    expect(writes.map(({ method, path }) => `${method} ${path}`)).toEqual([
      "POST /channels",
      "POST /channels/channel-1/bots/bot-1/sessions/attach",
    ]);
    return;
  }
  expect(writes).toMatchObject([
    { path: "/channels", method: "POST", body: { type: "private", initial_bot_ids: ["bot-1"] } },
    { path: "/channels/channel-1/bots/bot-1/sessions/attach", method: "POST", body: { ref: "session-1" } },
    { path: "/channels/channel-1/bots/bot-1/sessions/cheers-session-1/primary", method: "POST" },
    { path: "/channels/channel-1/profile/code", method: "PUT", body: { execution_target: { bot_id: "bot-1", host_id: "host-1" } } },
  ]);
});
