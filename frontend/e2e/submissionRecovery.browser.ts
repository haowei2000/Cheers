import { test, expect, type Page } from "@playwright/test";
import type { harness } from "./fixtures/submissionsHarness";

declare global { interface Window { submissionHarness: typeof harness; notices?: unknown[] } }
const fixture = "/e2e/fixtures/submissions.html";
async function open(page: Page) { await page.goto(fixture); await page.waitForFunction(() => Boolean(window.submissionHarness)); }
const receipt = (id: string) => ({ submission_id: id, message_id: "00000000-0000-4000-8000-000000000001", submission_status: "COMMITTED", accepted_at: "2026-12-28T00:00:00Z" });
const projection = () => ({ msg_id: "00000000-0000-4000-8000-000000000001", channel_id: "channel", content: "Hello", channel_seq: 1, sender_type: "user", sender_id: "viewer", msg_type: "text" });

test("real tabs coordinate one slot and recover the same intent after the owning tab closes", async ({ page, context }) => {
  await open(page); const other = await context.newPage(); await open(other);
  await page.evaluate(() => window.submissionHarness.startBlocked());
  await expect.poll(() => page.evaluate(() => window.submissionHarness.status().entered)).toBe(true);
  const saved = await other.evaluate(() => window.submissionHarness.rawPending());
  expect(saved?.draft).toBe("  Hello  ");
  expect(await other.evaluate(async () => { try { await window.submissionHarness.coreSend(undefined, "Edited"); } catch (e) { return (e as Error).message; } })).toContain("Another tab");
  // Another channel remains independent while the first lock is held.
  await other.evaluate(() => window.submissionHarness.coreSend({ ...window.submissionHarness.scope, channel: "independent" }));
  await expect.poll(() => other.evaluate(() => window.submissionHarness.status().hints)).toBeGreaterThan(0);
  await page.close(); // Lock release can follow the page-close acknowledgement.
  await expect.poll(() => other.evaluate(async () => (await navigator.locks.query()).held?.length)).toBe(0);
  expect(await other.evaluate(async () => { try { await window.submissionHarness.coreSend(undefined, "Edited"); } catch (e) { return (e as Error).message; } })).toContain("before sending an edited draft");
  const recovered = await other.evaluate(async () => (await window.submissionHarness.coreRecover())?.pending);
  expect(recovered?.id).toBe(saved?.id); expect(recovered?.request).toBe(saved?.request);
  expect(await other.evaluate(() => window.submissionHarness.status())).toMatchObject({ posts: 1, lookups: 1 }); // Only the independent channel POST.
});

test("lost POST response and reload retain commit proof until projection reconciliation", async ({ page }) => {
  let id = ""; let posts = 0; let ready = false; const paths: string[] = [];
  await page.route("**/cheers/api/**", async (route) => {
    const request = route.request(); const path = new URL(request.url()).pathname; paths.push(`${request.method()} ${path}`);
    expect(request.headers().authorization).toBe("Bearer access-1");
    if (request.method() === "POST") { posts++; id = request.postDataJSON().submission_id; await route.abort("failed"); }
    else if (path.includes("/submissions/")) await route.fulfill({ json: receipt(id) });
    else await route.fulfill(ready ? { json: projection() } : { status: 503, body: "Unavailable" });
  });
  await open(page);
  expect(await page.evaluate(async () => { try { await window.submissionHarness.send(); } catch (e) { return (e as Error).message; } })).toContain("committed");
  expect((await page.evaluate(() => window.submissionHarness.pending()))?.receipt).toBeDefined();
  await page.reload(); await page.waitForFunction(() => Boolean(window.submissionHarness)); ready = true;
  const recovered = await page.evaluate(() => window.submissionHarness.recover());
  expect(recovered?.pending.id).toBe(id); expect(recovered?.message.msg_id).toBe(projection().msg_id);
  expect(await page.evaluate(() => window.submissionHarness.pending())).toBeUndefined();
  expect(posts).toBe(1); expect(paths[1]).toContain("GET /cheers/api/v2/channels/channel/submissions/");
});

test("401 refresh checks the original receipt and never invisibly replays a write", async ({ page }) => {
  let id = ""; const flow: string[] = [];
  await page.route("**/cheers/api/**", async (route) => {
    const request = route.request(); const path = new URL(request.url()).pathname; flow.push(`${request.method()} ${path}`);
    if (path.endsWith("/auth/refresh")) return route.fulfill({ json: { access_token: "access-2", user_id: "viewer", username: "viewer", role: "member" } });
    if (request.method() === "POST") {
      id = request.postDataJSON().submission_id;
      expect(request.headers().authorization).toBe("Bearer access-1");
      return route.fulfill({ status: 401, json: { error: { code: "UNAUTHENTICATED", message: "Refresh required" } } });
    }
    expect(request.headers().authorization).toBe("Bearer access-2");
    return route.fulfill({ json: path.includes("/submissions/") ? receipt(id) : projection() });
  });
  await open(page); expect((await page.evaluate(() => window.submissionHarness.send())).msg_id).toBe(projection().msg_id);
  expect(flow.map((path) => path.split(" ")[0])).toEqual(["POST", "POST", "GET", "GET"]);
  expect(flow[1]).toBe("POST /cheers/api/v1/auth/refresh"); expect(flow[2]).toContain(`/submissions/${id}`);
});

test("account switches fence late HTTP responses while the original account can recover", async ({ page }) => {
  let id = ""; let release!: () => void;
  const held = new Promise<void>((resolve) => { release = resolve; }); let posts = 0;
  await page.route("**/cheers/api/**", async (route) => {
    const request = route.request();
    if (request.method() === "POST") { posts++; id = request.postDataJSON().submission_id; await held; return route.fulfill({ status: 201, json: receipt(id) }); }
    return route.fulfill({ json: request.url().includes("/submissions/") ? receipt(id) : projection() });
  });
  await open(page); await page.evaluate(() => window.submissionHarness.startSend());
  await expect.poll(() => posts).toBe(1);
  await page.evaluate(() => window.submissionHarness.login("other", "other-token")); release();
  await expect.poll(() => page.evaluate(() => window.submissionHarness.status().outcome)).toContain("account or server changed");
  expect(await page.evaluate(() => window.submissionHarness.pending())).toBeUndefined();
  expect((await page.evaluate(() => window.submissionHarness.rawPending()))?.receipt).toBeUndefined();
  await page.evaluate(() => window.submissionHarness.login("viewer", "access-3"));
  expect((await page.evaluate(() => window.submissionHarness.recover()))?.pending.id).toBe(id); expect(posts).toBe(1);
});

test("server A to B to A changes invalidate an older scoped request", async ({ page }) => {
  let id = ""; let release!: () => void; const held = new Promise<void>((resolve) => { release = resolve; }); let posts = 0;
  await page.route("**/cheers/api/**", async (route) => {
    if (route.request().method() === "POST") { posts++; id = route.request().postDataJSON().submission_id; await held; return route.fulfill({ json: receipt(id) }); }
    return route.fulfill({ json: route.request().url().includes("/submissions/") ? receipt(id) : projection() });
  });
  await open(page); await page.evaluate(() => window.submissionHarness.startSend()); await expect.poll(() => posts).toBe(1);
  await page.evaluate(() => { window.submissionHarness.server("https://other.invalid"); window.submissionHarness.server(null); }); release();
  await expect.poll(() => page.evaluate(() => window.submissionHarness.status().outcome)).toContain("account or server changed");
  expect((await page.evaluate(() => window.submissionHarness.rawPending()))?.receipt).toBeUndefined();
  await page.evaluate(() => window.submissionHarness.attach());
  expect((await page.evaluate(() => window.submissionHarness.recover()))?.pending.id).toBe(id); expect(posts).toBe(1);
});

test("record transaction abort, unavailable storage and missing locks stop before POST", async ({ page, context }) => {
  await open(page);
  const aborted = await page.evaluate(async () => {
    const original = IDBObjectStore.prototype.put;
    IDBObjectStore.prototype.put = function (...args: Parameters<IDBObjectStore["put"]>) {
      const request = original.apply(this, args);
      if (this.name === "pending") request.addEventListener("success", () => this.transaction.abort(), { once: true });
      return request;
    };
    try { await window.submissionHarness.coreSend(); } catch (e) { return { error: (e as Error).message, posts: window.submissionHarness.status().posts }; }
    finally { IDBObjectStore.prototype.put = original; }
  });
  expect(aborted?.posts).toBe(0); expect(aborted?.error).toContain("browser storage");
  expect(await page.evaluate(() => window.submissionHarness.rawPending())).toBeUndefined();
  const noStorage = await context.newPage(); await noStorage.addInitScript(() => { Object.defineProperty(window, "indexedDB", { value: undefined }); }); await open(noStorage);
  expect(await noStorage.evaluate(async () => { try { await window.submissionHarness.coreSend(); } catch (e) { return (e as Error).message; } })).toContain("unavailable");
  expect(await noStorage.evaluate(() => window.submissionHarness.status().posts)).toBe(0);
  const noLocks = await context.newPage(); await noLocks.addInitScript(() => { Object.defineProperty(navigator, "locks", { value: undefined }); }); await open(noLocks);
  expect(await noLocks.evaluate(async () => { try { await window.submissionHarness.coreSend(); } catch (e) { return (e as Error).message; } })).toContain("coordinate");
  expect(await noLocks.evaluate(() => window.submissionHarness.status().posts)).toBe(0);
});

test("account erasure persists across tabs/reload and blocks late record recreation", async ({ page, context }) => {
  await open(page); const other = await context.newPage(); await open(other);
  await other.evaluate(() => window.submissionHarness.coreSend({ ...window.submissionHarness.scope, account: "other" }));
  await page.evaluate(() => window.submissionHarness.startBlocked()); await expect.poll(() => page.evaluate(() => window.submissionHarness.status().entered)).toBe(true);
  await other.evaluate(() => window.submissionHarness.erase()); await page.evaluate(() => window.submissionHarness.release());
  await expect.poll(() => page.evaluate(() => window.submissionHarness.status().outcome)).toContain("account was deleted");
  await page.reload(); await page.waitForFunction(() => Boolean(window.submissionHarness));
  expect(await page.evaluate(() => window.submissionHarness.rawPending())).toBeUndefined();
  expect(await page.evaluate(async () => { try { await window.submissionHarness.coreSend(); } catch (e) { return (e as Error).message; } })).toContain("account was deleted");
  expect((await page.evaluate(() => window.submissionHarness.rawPending({ ...window.submissionHarness.scope, account: "other" })))?.receipt).toBeDefined();
});

test("broadcasts are content-free invalidations and cannot forge a commit", async ({ page, context }) => {
  await open(page); const other = await context.newPage(); await open(other);
  await other.evaluate(() => {
    window.notices = []; const channel = new BroadcastChannel("cheers.message-submissions.changed.v1");
    channel.onmessage = (event) => window.notices!.push(event.data);
    // Keep the receiver live for the duration of this page.
    Object.assign(window, { observerChannel: channel });
  });
  await page.evaluate(() => window.submissionHarness.startBlocked());
  await expect.poll(() => other.evaluate(() => window.notices?.length ?? 0)).toBeGreaterThan(0);
  expect(await other.evaluate(() => window.notices)).toEqual(["changed"]);
  const saved = await other.evaluate(() => window.submissionHarness.rawPending());
  await page.evaluate(() => { const channel = new BroadcastChannel("cheers.message-submissions.changed.v1"); channel.postMessage({ receipt: "forged", content: "secret" }); channel.postMessage("changed"); channel.close(); });
  await expect.poll(() => other.evaluate(() => window.submissionHarness.status().hints)).toBeGreaterThan(1);
  expect(await other.evaluate(() => window.submissionHarness.rawPending())).toEqual(saved);
  expect(await other.evaluate(() => window.submissionHarness.status().posts)).toBe(0);
});

test("same-account re-login fences an old operation but retains its durable submission", async ({ page }) => {
  let id = ""; let release!: () => void; const held = new Promise<void>((resolve) => { release = resolve; }); let posts = 0;
  await page.route("**/cheers/api/**", async (route) => {
    if (route.request().method() === "POST") { posts++; id = route.request().postDataJSON().submission_id; await held; return route.fulfill({ json: receipt(id) }); }
    expect(route.request().headers().authorization).toBe("Bearer new-login-token");
    return route.fulfill({ json: route.request().url().includes("/submissions/") ? receipt(id) : projection() });
  });
  await open(page); await page.evaluate(() => window.submissionHarness.startSend()); await expect.poll(() => posts).toBe(1);
  await page.evaluate(() => window.submissionHarness.login("viewer", "new-login-token")); release();
  await expect.poll(() => page.evaluate(() => window.submissionHarness.status().outcome)).toContain("account or server changed");
  expect((await page.evaluate(() => window.submissionHarness.pending()))?.receipt).toBeUndefined();
  expect((await page.evaluate(() => window.submissionHarness.recover()))?.pending.id).toBe(id); expect(posts).toBe(1);
});

test("corrupt IndexedDB records block recovery without erasing or resending them", async ({ page }) => {
  await open(page); await page.evaluate(() => window.submissionHarness.coreSend());
  await page.evaluate(async () => {
    const database = await new Promise<IDBDatabase>((resolve, reject) => {
      const request = indexedDB.open("cheers.message-submissions", 1);
      request.onsuccess = () => resolve(request.result); request.onerror = () => reject(request.error);
    });
    await new Promise<void>((resolve, reject) => {
      const transaction = database.transaction("pending", "readwrite");
      const records = transaction.objectStore("pending");
      const key = JSON.stringify([window.submissionHarness.scope.server, "viewer", "channel"]);
      const request = records.get(key);
      request.onsuccess = () => { const record = request.result; record.value.version = 2; records.put(record, key); };
      transaction.oncomplete = () => resolve(); transaction.onabort = () => reject(transaction.error);
    });
    database.close();
  });
  await page.reload(); await page.waitForFunction(() => Boolean(window.submissionHarness));
  expect(await page.evaluate(async () => { try { await window.submissionHarness.coreRecover(); } catch (e) { return (e as Error).message; } })).toContain("inconsistent");
  expect(await page.evaluate(() => window.submissionHarness.status())).toMatchObject({ posts: 0, lookups: 0 });
  expect(await page.evaluate(async () => {
    const database = await new Promise<IDBDatabase>((resolve) => { const request = indexedDB.open("cheers.message-submissions", 1); request.onsuccess = () => resolve(request.result); });
    const count = await new Promise<number>((resolve) => { const request = database.transaction("pending").objectStore("pending").count(); request.onsuccess = () => resolve(request.result); });
    database.close(); return count;
  })).toBe(1);
});


test("cancelling a queued acknowledgement keeps committed proof", async ({ page, context }) => {
  await open(page); const other = await context.newPage(); await open(other);
  const saved = await page.evaluate(async () => (await window.submissionHarness.coreSend()).pending);
  await page.evaluate(() => window.submissionHarness.startHeldLookup());
  await expect.poll(() => page.evaluate(() => window.submissionHarness.status().entered)).toBe(true);
  await other.evaluate((id) => window.submissionHarness.queueAcknowledgement(id), saved.id);
  await expect.poll(() => other.evaluate(async () => (await navigator.locks.query()).pending?.length ?? 0)).toBe(1);
  await other.evaluate(() => window.submissionHarness.abortAcknowledgement());
  await expect.poll(() => other.evaluate(() => window.submissionHarness.acknowledgementOutcome())).toBe("AbortError");
  expect((await other.evaluate(() => window.submissionHarness.rawPending()))?.receipt).toBe(saved.receipt);
  await page.evaluate(() => window.submissionHarness.release());
});
