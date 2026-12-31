import { test, expect, type Page } from "@playwright/test";
import { writeFile } from "node:fs/promises";
import type {} from "./fixtures/submissionUI";
const url = "/e2e/fixtures/submissionUI.html";
const messageID = "00000000-0000-4000-8000-000000000001";
const receipt = (id: string, msg = messageID) => ({ submission_id: id, message_id: msg, submission_status: "COMMITTED", accepted_at: "2026-12-28T00:00:00Z" });
const projection = (channel = "channel", content = "Hello", msg = messageID) => ({ msg_id: msg, channel_id: channel, content, channel_seq: 1, sender_type: "user", sender_id: "viewer", msg_type: "text" });
async function open(page: Page) { await page.goto(url); await expect(page.getByRole("button", { name: "Send message", exact: true })).toBeVisible(); }
const editor = (page: Page) => page.locator("textarea").first();
const submit = (page: Page) => page.getByRole("button", { name: "Send message", exact: true });

test("live composer retains later edits while sending and reconciles without a WebSocket echo", async ({ page }) => {
  let release!: () => void; const held = new Promise<void>((resolve) => { release = resolve; }); let posted = false;
  await page.route("**/cheers/api/**", async (route) => {
    if (route.request().method() === "POST") { posted = true; const id = route.request().postDataJSON().submission_id; await held; return route.fulfill({ json: receipt(id) }); }
    return route.fulfill({ json: projection() });
  });
  await open(page); await editor(page).fill("Hello"); await expect(submit(page)).toBeEnabled(); await submit(page).click();
  await expect.poll(() => posted).toBe(true); await expect(editor(page)).toHaveValue("Hello");
  await editor(page).fill("Later instruction"); release();
  await expect(page.getByLabel("Confirmed messages")).toHaveText("Hello"); await expect(editor(page)).toHaveValue("Later instruction");
  await expect(submit(page)).toBeEnabled(); expect(await page.evaluate(() => window.submissionUI.pending())).toBeUndefined();
});

for (const reselect of [false, true]) test(`recovery preserves retyped text and consumes only its own policy (reselected=${reselect})`, async ({ page }) => {
  let id = "";
  let ready = false;
  let posts = 0;
  await page.route("**/cheers/api/**", async (route) => {
    const req = route.request();
    if (req.method() === "POST") {
      posts++;
      const body = req.postDataJSON();
      expect(body.turn_profile).toBe("edit");
      id = body.submission_id;
      return route.abort("failed");
    }
    if (req.url().includes("/submissions/")) return ready
      ? route.fulfill({ json: receipt(id) })
      : route.fulfill({ status: 503, json: { error: { code: "UNAVAILABLE", message: "Offline" } } });
    return route.fulfill({ json: projection() });
  });
  await open(page);
  const select = page.getByRole("button", { name: "Select edit policy" });
  await select.click();
  await editor(page).fill("Hello");
  await submit(page).click();
  const check = page.getByRole("button", { name: "Check the original send" });
  await expect(check).toBeEnabled();
  await editor(page).clear();
  await editor(page).fill("Hello");
  if (reselect) await select.click();
  ready = true;
  await check.click();
  await expect(page.getByLabel("Confirmed messages")).toHaveText("Hello");
  await expect(editor(page)).toHaveValue("Hello");
  await expect(page.getByLabel("Next policy")).toHaveText(reselect ? "edit" : "default");
  expect(posts).toBe(1);
});

test("reload automatically recovers the original send using its receipt", async ({ page }) => {
  let id = ""; let posts = 0; let ready = false;
  await page.route("**/cheers/api/**", async (route) => {
    if (route.request().method() === "POST") { posts++; id = route.request().postDataJSON().submission_id; return route.abort("failed"); }
    if (route.request().url().includes("/submissions/")) return ready ? route.fulfill({ json: receipt(id) }) : route.fulfill({ status: 503, json: { error: { code: "UNAVAILABLE", message: "Offline" } } });
    return route.fulfill({ json: projection() });
  });
  await open(page); await editor(page).fill("Hello"); await expect(submit(page)).toBeEnabled(); await submit(page).click();
  await expect(page.getByRole("button", { name: "Check the original send" })).toBeEnabled();
  await expect(editor(page)).toHaveValue("Hello"); ready = true; await page.reload();
  await expect(page.getByLabel("Confirmed messages")).toHaveText("Hello"); await expect(editor(page)).toHaveValue(""); expect(posts).toBe(1);
});

test("explicit consent retries the exact request and preserves Context added later", async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 900 });
  const bodies: string[] = []; let granted = false; let grants = 0;
  await page.route("**/cheers/api/**", async (route) => {
    const request = route.request(); const path = new URL(request.url()).pathname;
    if (path.endsWith("/ai-consent")) { grants++; expect(request.postDataJSON()).toEqual({ policy_version: "2" }); granted = true; return route.fulfill({ json: { consented: true } }); }
    if (request.method() === "POST") {
      bodies.push(request.postData()!);
      return granted ? route.fulfill({ json: receipt(request.postDataJSON().submission_id) }) : route.fulfill({ status: 428, json: { error: { code: "AI_CONSENT_REQUIRED", message: "Review sharing", ai_disclosures: [{ bot_id: "00000000-0000-4000-8000-000000000002", bot_name: "Helper", provider_name: "Provider", data_use: "Respond to this conversation", policy_version: "2", privacy_url: "https://example.test/privacy" }] } } });
    }
    if (path.includes("/submissions/")) return route.fulfill({ status: 404, json: { error: { code: "SUBMISSION_UNKNOWN", message: "Unknown" } } });
    return route.fulfill({ json: projection() });
  });
  await open(page);
  await page.getByRole("button", { name: "Select edit policy" }).click();
  await page.evaluate(() => window.submissionUI.addContext({ id: "original", verb: "channel.plan.read", params: {}, label: "Plan", kind: "plan" }));
  await editor(page).fill("Hello"); await expect(submit(page)).toBeEnabled(); await submit(page).click();
  const review = page.getByRole("button", { name: "Review AI sharing for the original send" }); await expect(review).toBeEnabled(); expect(grants).toBe(0);
  await review.click(); await expect(page.getByRole("dialog")).toContainText("Provider");
  expect(await page.evaluate(() => document.documentElement.scrollWidth <= window.innerWidth)).toBe(true);
  await page.getByRole("button", { name: "Cancel", exact: true }).click(); expect(grants).toBe(0);
  await page.evaluate(() => window.submissionUI.addContext({ id: "later", verb: "channel.sessions.read", params: {}, label: "Later", kind: "sessions" }));
  await review.click(); await page.getByRole("button", { name: "Approve", exact: true }).click();
  await expect(page.getByLabel("Confirmed messages")).toHaveText("Hello"); await expect(editor(page)).toHaveValue("");
  await expect(page.getByLabel("Next policy")).toHaveText("default");
  expect(grants).toBe(1); expect(bodies).toHaveLength(2); expect(bodies[1]).toBe(bodies[0]);
  expect((await page.evaluate(() => window.submissionUI.context())).map((item) => item.id)).toEqual(["later"]);
});

test("forwarding dialog recovers its destination through v2", async ({ page }) => {
  let id = ""; let posts = 0; let ready = false;
  await page.route("**/cheers/api/**", async (route) => {
    const request = route.request(); const path = new URL(request.url()).pathname;
    if (path.endsWith("/channels") || path.endsWith("/channels/dm")) return route.fulfill({ json: path.endsWith("/dm") ? [] : [{ channel_id: "target", name: "Target", type: "channel" }] });
    if (request.method() === "POST") { posts++; const body = request.postDataJSON(); id = body.submission_id; expect(body.forward).toMatchObject({ source_channel_id: "source", message_ids: [messageID] }); return route.abort("failed"); }
    if (path.includes("/submissions/")) return ready ? route.fulfill({ json: receipt(id) }) : route.fulfill({ status: 503, json: { error: { code: "UNAVAILABLE", message: "Offline" } } });
    return route.fulfill({ json: projection("target", "Forward") });
  });
  await open(page); await page.getByRole("button", { name: "Forward", exact: true }).click(); await page.getByRole("button", { name: "Target", exact: true }).click();
  const check = page.getByRole("button", { name: "Check the original send" }); await expect(check).toBeEnabled(); ready = true; await check.click();
  await expect(page.getByRole("dialog")).toHaveCount(0); expect(posts).toBe(1);
});

test("resource actions use typed Interaction in the shared v2 path", async ({ page }) => {
  let body: Record<string, unknown> | undefined;
  await page.route("**/cheers/api/**", async (route) => {
    if (route.request().method() === "POST") { body = route.request().postDataJSON(); return route.fulfill({ json: receipt(body!.submission_id as string) }); }
    return route.fulfill({ json: projection("channel", "Action confirmed") });
  });
  await open(page); await page.evaluate(() => window.submissionUI.interact());
  expect(body).toHaveProperty("interaction.source_version", "1"); expect(body).toHaveProperty("interaction.input_json", '{"value":"Exact input"}');
  await expect(page.getByLabel("Confirmed messages")).toHaveText("Action confirmed");
});

test("confirmed account deletion removes the outbox and fences a late send", async ({ page }) => {
  let release!: () => void; const held = new Promise<void>((resolve) => { release = resolve; }); let posted = false;
  await page.route("**/cheers/api/**", async (route) => {
    const request = route.request(); const path = new URL(request.url()).pathname;
    if (path.endsWith("/users/me/delete")) return route.fulfill({ json: { deleted: true } });
    if (request.method() === "POST") { posted = true; const id = request.postDataJSON().submission_id; await held; return route.fulfill({ json: receipt(id) }); }
    return route.fulfill({ json: projection() });
  });
  await open(page); await editor(page).fill("Hello"); await expect(submit(page)).toBeEnabled(); await submit(page).click(); await expect.poll(() => posted).toBe(true);
  expect(await page.evaluate(() => window.submissionUI.delete())).toEqual({ deleted: true }); release();
  await expect.poll(() => page.evaluate(() => window.submissionUI.pending())).toBeUndefined();
  await expect(page.getByLabel("Confirmed messages")).toBeEmpty();
});

for (const width of [390, 768, 1280]) test(`recovery status inherits controls and fits ${width}px`, async ({ page }) => {
  await page.setViewportSize({ width, height: 900 });
  await page.route("**/cheers/api/**", (route) => route.fulfill({ status: 413, json: { error: { code: "LIMIT_EXCEEDED", message: "Message is too long. Review the draft." } } }));
  await open(page); await editor(page).fill("A long draft to review"); await expect(submit(page)).toBeEnabled(); await submit(page).click();
  await expect(page.getByLabel("Message send recovery")).toContainText("Message is too long");
  expect(await page.getByRole("button", { name: "Check the original send" }).getAttribute("data-control-size")).toBe("regular");
  expect(await page.evaluate(() => document.documentElement.scrollWidth <= window.innerWidth)).toBe(true);
  if (width === 390) await page.screenshot({ path: "/tmp/cheers-recovery-ui-phone.png" });
});

test("another tab's acknowledgement is verified before clearing the same draft", async ({ page, context }) => {
  let id = ""; let ready = false; let posts = 0;
  await context.route("**/cheers/api/**", async (route) => {
    if (route.request().method() === "POST") { posts++; id = route.request().postDataJSON().submission_id; return route.abort("failed"); }
    if (route.request().url().includes("/submissions/")) return ready ? route.fulfill({ json: receipt(id) }) : route.fulfill({ status: 503, json: { error: { code: "UNAVAILABLE", message: "Offline" } } });
    return route.fulfill({ json: projection() });
  });
  await open(page); await editor(page).fill("Hello"); await expect(submit(page)).toBeEnabled(); await submit(page).click();
  await expect(page.getByRole("button", { name: "Check the original send" })).toBeEnabled();
  ready = true; const other = await context.newPage(); await open(other);
  await expect(other.getByLabel("Confirmed messages")).toHaveText("Hello");
  await expect(page.getByLabel("Confirmed messages")).toHaveText("Hello"); await expect(editor(page)).toHaveValue(""); expect(posts).toBe(1);
});

for (const later of ["Later prompt", "Hello"]) test(`QuickPanel keeps a later edit of "${later}"`, async ({ page }) => {
  let release!: () => void; const held = new Promise<void>((resolve) => { release = resolve; }); let posted = false;
  await page.route("**/cheers/api/**", async (route) => {
    if (route.request().url().endsWith("/channels/dm")) return route.fulfill({ json: [{ channel_id: "channel", type: "dm", peer_name: "Helper" }] });
    if (route.request().method() === "POST") { posted = true; const id = route.request().postDataJSON().submission_id; expect(new URL(route.request().url()).pathname).toContain("/api/v2/"); await held; return route.fulfill({ json: receipt(id) }); }
    return route.fulfill({ json: projection() });
  });
  await page.goto(`${url}?quick=1`); const send = page.getByRole("button", { name: "Send", exact: true });
  await editor(page).fill("Hello"); await expect(send).toBeEnabled(); await send.click(); await expect.poll(() => posted).toBe(true);
  await expect(editor(page)).toHaveValue("Hello"); await editor(page).clear(); await editor(page).fill(later); release(); await expect(send).toBeEnabled();
  await expect(editor(page)).toHaveValue(later); expect(await page.evaluate(() => window.submissionUI.pending())).toBeUndefined();
});

test("an updated policy requires a new review instead of approving unseen terms", async ({ page }) => {
  let version = "2"; const approved: string[] = []; let granted = false;
  await page.route("**/cheers/api/**", async (route) => {
    const request = route.request();
    if (request.url().endsWith("/ai-consent")) {
      approved.push(request.postDataJSON().policy_version);
      if (version === "2") { version = "3"; return route.fulfill({ status: 409, json: { detail: "Policy changed" } }); }
      granted = true; return route.fulfill({ json: { consented: true } });
    }
    if (request.method() === "POST") return granted ? route.fulfill({ json: receipt(request.postDataJSON().submission_id) }) : route.fulfill({ status: 428, json: { error: { code: "AI_CONSENT_REQUIRED", message: "Review sharing", ai_disclosures: [{ bot_id: "00000000-0000-4000-8000-000000000002", bot_name: "Helper", provider_name: "Provider", policy_version: version }] } } });
    if (request.url().includes("/submissions/")) return route.fulfill({ status: 404, json: { error: { code: "SUBMISSION_UNKNOWN", message: "Unknown" } } });
    return route.fulfill({ json: projection() });
  });
  await open(page); await editor(page).fill("Hello"); await expect(submit(page)).toBeEnabled(); await submit(page).click();
  const review = page.getByRole("button", { name: "Review AI sharing for the original send" }); await expect(review).toBeEnabled();
  await review.click(); await expect(page.getByRole("dialog")).toContainText("Policy: 2"); await page.getByRole("button", { name: "Approve", exact: true }).click();
  await expect(page.getByRole("dialog")).toHaveCount(0); expect(approved).toEqual(["2"]);
  await review.click(); await expect(page.getByRole("dialog")).toContainText("Policy: 3"); await page.getByRole("button", { name: "Approve", exact: true }).click();
  await expect(page.getByLabel("Confirmed messages")).toHaveText("Hello"); expect(approved).toEqual(["2", "3"]);
});

test("deletion cleanup failure still reports the account as deleted", async ({ page }) => {
  await page.route("**/cheers/api/**", (route) => route.fulfill({ json: { deleted: true } }));
  await open(page); await page.evaluate(() => window.submissionUI.failErasure());
  expect(await page.evaluate(() => window.submissionUI.delete())).toEqual({ deleted: true, localCleanupFailed: true });
  expect(await page.evaluate(() => window.submissionUI.user())).toBeUndefined();
});

test("a late account-deletion response does not sign out a later login", async ({ page }) => {
  let requested = false; let release!: () => void; const held = new Promise<void>((resolve) => { release = resolve; });
  await page.route("**/cheers/api/**", async (route) => { requested = true; await held; return route.fulfill({ json: { deleted: true } }); });
  await open(page);
  const deletion = page.evaluate(() => window.submissionUI.delete());
  await expect.poll(() => requested).toBe(true); await page.evaluate(() => window.submissionUI.login("other")); release();
  expect(await deletion).toEqual({ deleted: true, identityChanged: true });
  expect(await page.evaluate(() => window.submissionUI.user())).toBe("other");
});

for (const auto of [false, true]) test(
  `D-043.5 ${auto ? "return to Auto" : "pin a session"} preserves timeline, anchor and draft`, async ({ page }, info) => {
  const target = "aaaaaaaa-0000-4000-8000-000000000001";
  const messages = Array.from({ length: 60 }, (_, i) => ({
    ...projection("channel", "History " + (i + 1), "row-" + (i + 1)),
    channel_seq: i + 1, created_at: "2026-01-01T10:00:00Z",
  }));
  await page.route("**/cheers/api/**", route => {
    const path = new URL(route.request().url()).pathname;
    if (path.endsWith("/members")) return route.fulfill({ json: [
      { member_id: "bot", member_type: "bot", username: "assistant", display_name: "Assistant", status: "active" },
    ] });
    if (path.endsWith("/session-controls")) return route.fulfill({ json: { config_options: [] } });
    if (path.endsWith("/sessions")) return route.fulfill({ json: { sessions: [
      { session_id: target, is_primary: false, status: "idle", workspace: { cwd: "/project-a" } },
      { session_id: "bbbbbbbb-0000-4000-8000-000000000002", is_primary: true, status: "idle", workspace: { cwd: "/project-b" } },
    ] } });
    if (path.endsWith("/messages")) {
      if (route.request().method() === "POST") return route.fulfill({ json: receipt(route.request().postDataJSON().submission_id) });
      return route.fulfill({ json: { messages, meta: {} } });
    }
    return route.fulfill({ json: [] });
  });
  await page.routeWebSocket("**/ws*", socket => socket.close());
  await page.goto("/e2e/fixtures/sessionTimeline.html");
  const anchor = page.locator('[data-msg-id="row-31"]');
  const order = () => page.locator("[data-msg-id]").evaluateAll(rows => rows.map(row => row.getAttribute("data-msg-id")));
  await expect(anchor).toBeAttached();
  await editor(page).fill("Original");
  await page.evaluate(() => document.fonts.ready);
  await anchor.evaluate(node => node.scrollIntoView({ block: "center", behavior: "instant" }));
  await expect(anchor).toBeInViewport();
  const before = await order();
  expect(before).toEqual(messages.map(row => row.msg_id));
  const top = () => anchor.evaluate(node => node.getBoundingClientRect().top);
  // Wait for content-visibility rows to replace their intrinsic height estimates.
  await anchor.evaluate(node => new Promise<void>(resolve => {
    let y = node.getBoundingClientRect().top;
    let frames = 0;
    function measure() {
      const current = node.getBoundingClientRect().top;
      frames = current === y ? frames + 1 : 0;
      y = current;
      if (frames >= 3) resolve();
      else requestAnimationFrame(measure);
    }
    requestAnimationFrame(measure);
  }));
  const position = await top();
  await page.getByRole("button", { name: /session target: Auto/i }).click();
  await page.getByRole("option").filter({ hasText: "project-a" }).click();
  await expect(page.getByRole("button", { name: /Pinned to @/ })).toBeVisible();
  if (auto) {
    await page.getByRole("button", { name: /Pinned to @/ }).click();
    await page.getByRole("option").filter({ hasText: "Auto" }).click();
    await expect(page.getByRole("button", { name: /session target: Auto/i })).toBeVisible();
  }
  expect(await order()).toEqual(before);
  expect(Math.abs(await top() - position)).toBeLessThanOrEqual(1);
  await expect(editor(page)).toHaveValue("Original");
  if (auto) await editor(page).fill("D-043.5 admitted Auto target B");
  const post = page.waitForRequest(req => req.method() === "POST" && req.url().endsWith("/api/v2/channels/channel/messages"));
  await submit(page).click();
  const request = await post;
  if (auto) {
    expect(request.postDataJSON()).not.toHaveProperty("session_id");
    await writeFile(info.outputPath("d043-auto.json"), request.postDataBuffer()!);
  } else expect(request.postDataJSON().session_id).toBe(target);
});
