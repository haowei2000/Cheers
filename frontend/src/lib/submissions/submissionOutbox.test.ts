import { describe, expect, it, vi } from "vitest";
import { encodeTextSubmission, decodeSubmissionError } from "@/api/messageSubmissionContract";
import { SubmissionOutbox, newSubmissionID } from "./submissionOutbox";
import { accountKey, scopeKey, type PendingSubmission, type SubmissionScope, type SubmissionStore, type SubmissionTransport } from "./types";
import type { SubmissionGate } from "./browserCoordination";

const scope: SubmissionScope = { server: "https://example.test/mount/api/v1/", account: "viewer", channel: "channel" };
const messageID = "00000000-0000-4000-8000-000000000001";
const receipt = (id: string) => JSON.stringify({ submission_id: id, message_id: messageID, submission_status: "COMMITTED", accepted_at: "2026-12-28T00:00:00Z" });
const error = (code: string, status = 400) => decodeSubmissionError(status, JSON.stringify({ error: { code, message: code } }));
const prepared = (text = "Hello", target = scope) => ({ scope: target, draft: text, request: encodeTextSubmission(newSubmissionID(), text) });
const network = (): SubmissionTransport => ({ submit: vi.fn(async (value) => receipt(value.id)), lookup: vi.fn(async (value) => receipt(value.id)) });
const offline = (): SubmissionTransport => ({ submit: vi.fn(async () => { throw new TypeError("Offline"); }), lookup: vi.fn(async () => { throw new TypeError("Offline"); }) });
class MemoryStore implements SubmissionStore {
  records = new Map<string, PendingSubmission>(); erased = new Set<string>(); failWrites = false;
  async read(value: SubmissionScope) { return structuredClone(this.records.get(scopeKey(value))); }
  async write(value: PendingSubmission) {
    if (this.failWrites || this.erased.has(accountKey(value.scope.server, value.scope.account))) throw new Error("Storage refused");
    this.records.set(scopeKey(value.scope), structuredClone(value));
  }
  async remove(value: SubmissionScope, id: string) { if (this.records.get(scopeKey(value))?.id === id) this.records.delete(scopeKey(value)); }
  async eraseAccount(server: string, account: string) {
    this.erased.add(accountKey(server, account));
    for (const [key, value] of this.records) if (value.scope.server === server && value.scope.account === account) this.records.delete(key);
  }
}
const gate: SubmissionGate = { run: (_scope, action) => action() };
const deferred = <T>() => { let resolve!: (value: T) => void; const promise = new Promise<T>((done) => { resolve = done; }); return { promise, resolve }; };

describe("browser submission recovery state", () => {
  it("persists before POST and recovers a lost response using one original ID", async () => {
    const store = new MemoryStore(); const outbox = new SubmissionOutbox(store, gate); const transport = network();
    transport.submit = vi.fn(async (value) => {
      expect(await store.read(scope)).toEqual(value);
      throw new TypeError("Lost response");
    });
    const confirmed = await outbox.send(prepared(), transport);
    expect(transport.submit).toHaveBeenCalledTimes(1); expect(transport.lookup).toHaveBeenCalledTimes(1);
    expect((await outbox.pending(scope))?.receipt).toBe(receipt(confirmed.pending.id));
  });

  it("a recreated coordinator looks up before retrying exactly the saved bytes", async () => {
    const store = new MemoryStore(); const first = new SubmissionOutbox(store, gate);
    await expect(first.send(prepared("  Hello  "), offline())).rejects.toThrow();
    const saved = (await first.pending(scope))!; const next = new SubmissionOutbox(store, gate); const transport = network();
    transport.lookup = vi.fn(async () => { throw error("SUBMISSION_UNKNOWN", 404); });
    const result = await next.recover(scope, transport);
    expect(result?.pending.id).toBe(saved.id);
    expect(transport.submit).toHaveBeenCalledWith(saved);
    expect(result?.pending.draft).toBe("  Hello  ");
  });

  it("blocks an edited uncertain send without overwriting its original intent", async () => {
    const store = new MemoryStore(); const outbox = new SubmissionOutbox(store, gate);
    await expect(outbox.send(prepared(), offline())).rejects.toThrow(); const saved = await outbox.pending(scope);
    await expect(outbox.send(prepared("Edited"), network())).rejects.toThrow(/original send/);
    expect(await outbox.pending(scope)).toEqual(saved);
  });

  it("preserves proof after missing/denied/invalid lookup and never reposts a commit", async () => {
    const outbox = new SubmissionOutbox(new MemoryStore(), gate); await outbox.send(prepared(), network());
    const transport = network();
    for (const [code, status] of [["SUBMISSION_UNKNOWN", 404], ["FORBIDDEN", 403], ["INVALID_ARGUMENT", 400]] as const) {
      transport.lookup = vi.fn(async () => { throw error(code, status); });
      await expect(outbox.recover(scope, transport)).rejects.toThrow();
      expect((await outbox.pending(scope))?.receipt).toBeDefined(); expect((await outbox.pending(scope))?.rejection).toBeUndefined();
    }
    expect(transport.submit).not.toHaveBeenCalled();
  });

  it("requires explicit review of a persisted refusal and keeps its ID on retry", async () => {
    const outbox = new SubmissionOutbox(new MemoryStore(), gate); const transport = network();
    transport.submit = vi.fn(async () => { throw error("AI_CONSENT_REQUIRED", 428); });
    await expect(outbox.send(prepared(), transport)).rejects.toThrow("AI_CONSENT_REQUIRED");
    const saved = (await outbox.pending(scope))!;
    await expect(outbox.recover(scope, transport)).rejects.toThrow("AI_CONSENT_REQUIRED");
    expect(transport.lookup).not.toHaveBeenCalled();
    transport.lookup = vi.fn(async () => { throw error("SUBMISSION_UNKNOWN", 404); });
    transport.submit = vi.fn(async (value) => receipt(value.id));
    expect((await outbox.recover(scope, transport, { reviewed: true, expectedID: saved.id }))?.pending.id).toBe(saved.id);
  });

  it("allows deliberate edited replacement only after definite refusal", async () => {
    const outbox = new SubmissionOutbox(new MemoryStore(), gate); const refused = network();
    refused.submit = vi.fn(async () => { throw error("INVALID_ARGUMENT"); });
    await expect(outbox.send(prepared(), refused)).rejects.toThrow(); const old = (await outbox.pending(scope))!;
    const next = await outbox.send(prepared("Edited"), network()); expect(next.pending.id).not.toBe(old.id);
    await expect(outbox.recover(scope, network(), { expectedID: old.id })).rejects.toThrow(/changed/);
    await outbox.acknowledge(scope, old.id); expect((await outbox.pending(scope))?.id).toBe(next.pending.id);
  });

  it.each([
    [409, "BOT_UNAVAILABLE", true], [404, "REPLY_UNAVAILABLE", true], [403, "REFERENCE_UNAVAILABLE", true],
    [409, "CONFLICT", false], [404, "NOT_FOUND", false], [403, "PERMISSION_DENIED", false],
    [404, "BOT_UNAVAILABLE", false],
  ] as const)("checks proof of refusal for %i %s", async (status, code, editable) => {
    const store = new MemoryStore();
    const refused = network();
    refused.submit = async () => { throw error(code, status); };
    await expect(new SubmissionOutbox(store, gate).send(prepared(), refused)).rejects.toThrow(code);
    const restarted = new SubmissionOutbox(store, gate);
    const pending = (await restarted.pending(scope))!;
    expect(Boolean(pending.rejection)).toBe(editable);
    const replacement = restarted.send(prepared("Edited"), network());
    if (editable) expect((await replacement).pending.id).not.toBe(pending.id);
    else {
      await expect(replacement).rejects.toThrow(/original send/);
      expect((await restarted.recover(scope, network()))?.pending.id).toBe(pending.id);
    }
  });

  it("does not treat arbitrary proxy 4xx responses as definitive refusals", async () => {
    const outbox = new SubmissionOutbox(new MemoryStore(), gate); const transport = network();
    transport.submit = vi.fn(async () => { throw decodeSubmissionError(400, "<html>Proxy details</html>"); });
    transport.lookup = vi.fn(async () => { throw new TypeError("Offline"); });
    await expect(outbox.send(prepared(), transport)).rejects.toThrow();
    expect((await outbox.pending(scope))?.rejection).toBeUndefined();
    await expect(outbox.send(prepared("Edited"), network())).rejects.toThrow(/original send/);
  });

  it("requires dismissal for deleted/expired sends and keeps conflicts blocked", async () => {
    for (const code of ["SUBMISSION_DELETED", "SUBMISSION_EXPIRED", "IDEMPOTENCY_CONFLICT"]) {
      const outbox = new SubmissionOutbox(new MemoryStore(), gate); const transport = network();
      transport.submit = vi.fn(async () => { throw error(code, code === "IDEMPOTENCY_CONFLICT" ? 409 : 410); });
      await expect(outbox.send(prepared(), transport)).rejects.toThrow(); const saved = (await outbox.pending(scope))!;
      expect(saved.terminalCode).toBe(code);
      await expect(outbox.dismissTerminal(scope, newSubmissionID())).rejects.toThrow();
      if (code === "IDEMPOTENCY_CONFLICT") await expect(outbox.dismissTerminal(scope, saved.id)).rejects.toThrow();
      else { await outbox.dismissTerminal(scope, saved.id); expect(await outbox.pending(scope)).toBeUndefined(); }
    }
  });

  it("keeps receipts until acknowledgement and ignores duplicate/late acknowledgements", async () => {
    const outbox = new SubmissionOutbox(new MemoryStore(), gate); const original = await outbox.send(prepared(), network());
    await outbox.acknowledge(scope, original.pending.id); await outbox.acknowledge(scope, original.pending.id);
    const next = await outbox.send(prepared(), network()); await outbox.acknowledge(scope, original.pending.id);
    expect((await outbox.pending(scope))?.id).toBe(next.pending.id);
  });

  it("rejects corruption and wrong receipts while retaining the record", async () => {
    const store = new MemoryStore(); const outbox = new SubmissionOutbox(store, gate); const transport = network();
    transport.submit = vi.fn(async () => receipt(newSubmissionID()));
    await expect(outbox.send(prepared(), transport)).rejects.toThrow(/receipt/);
    expect((await outbox.pending(scope))?.receipt).toBeUndefined();
    store.records.get(scopeKey(scope))!.id = newSubmissionID();
    await expect(outbox.pending(scope)).rejects.toThrow(/match/); expect(store.records.size).toBe(1);
  });

  it("storage failure stops before network and abort leaves durable intent", async () => {
    const store = new MemoryStore(); const outbox = new SubmissionOutbox(store, gate); const transport = network(); store.failWrites = true;
    await expect(outbox.send(prepared(), transport)).rejects.toThrow(); expect(transport.submit).not.toHaveBeenCalled();
    store.failWrites = false; const controller = new AbortController();
    transport.submit = vi.fn(async () => { controller.abort(); throw new DOMException("Aborted", "AbortError"); });
    await expect(outbox.send(prepared(), transport, { signal: controller.signal, assertCurrent() {} })).rejects.toThrow();
    expect(await outbox.pending(scope)).toBeDefined(); expect(transport.lookup).not.toHaveBeenCalled();
  });

  it("old-account/server completions cannot reconcile or overwrite a later login", async () => {
    const store = new MemoryStore(); const outbox = new SubmissionOutbox(store, gate); const started = deferred<void>(); const release = deferred<void>(); let current = true;
    const transport = network(); transport.submit = vi.fn(async (value) => { started.resolve(); await release.promise; return receipt(value.id); });
    const work = outbox.send(prepared(), transport, { assertCurrent() { if (!current) throw new Error("Identity changed"); } });
    const rejected = expect(work).rejects.toThrow("Identity changed"); await started.promise; current = false; release.resolve(); await rejected;
    expect((await outbox.pending(scope))?.receipt).toBeUndefined();
    expect(await outbox.pending({ ...scope, account: "other" })).toBeUndefined();
    expect(await outbox.pending({ ...scope, server: "https://other.test/api/v1/" })).toBeUndefined();
    expect((await outbox.recover(scope, network()))?.receipt.messageId).toBe(messageID);
  });

  it("erasure blocks late writes but preserves another account", async () => {
    const store = new MemoryStore(); const outbox = new SubmissionOutbox(store, gate); const other = { ...scope, account: "other" };
    await outbox.send(prepared("Other", other), network()); const started = deferred<void>(); const release = deferred<void>(); const transport = network();
    transport.submit = vi.fn(async (value) => { started.resolve(); await release.promise; return receipt(value.id); });
    const work = outbox.send(prepared(), transport); const rejected = expect(work).rejects.toThrow("Storage refused");
    await started.promise; await outbox.eraseAccount(scope.server, scope.account); release.resolve(); await rejected;
    expect(await outbox.pending(scope)).toBeUndefined(); expect(await outbox.pending(other)).toBeDefined();
  });

  it("UUIDv7 embeds the current millisecond and RFC variant", () => {
    const now = 1798416000000; const id = newSubmissionID(now);
    expect(id[14]).toBe("7"); expect(["8", "9", "a", "b"]).toContain(id[19]);
    expect(parseInt(id.slice(0, 8) + id.slice(9, 13), 16)).toBe(now);
  });
});
