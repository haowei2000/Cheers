import { scopeKey, SubmissionStateError, type SubmissionScope } from "./types";

export interface SubmissionGate {
  run<T>(scope: SubmissionScope, operation: () => Promise<T>, wait?: boolean, signal?: AbortSignal): Promise<T>;
}

/** No expiring localStorage leases: a suspended tab may still finish a POST. */
export class BrowserSubmissionGate implements SubmissionGate {
  constructor(private readonly locks: LockManager | undefined = globalThis.navigator?.locks) {}
  async run<T>(scope: SubmissionScope, operation: () => Promise<T>, wait = false, signal?: AbortSignal): Promise<T> {
    if (!this.locks || !globalThis.crypto?.subtle) throw new SubmissionStateError("This browser cannot safely coordinate pending sends across tabs. No new send was submitted.");
    signal?.throwIfAborted();
    const digest = await crypto.subtle.digest("SHA-256", new TextEncoder().encode(scopeKey(scope)));
    const key = Array.from(new Uint8Array(digest), (byte) => byte.toString(16).padStart(2, "0")).join("");
    return this.locks.request(`cheers.message-submission.${key}`, wait ? { mode: "exclusive", signal } : { mode: "exclusive", ifAvailable: true }, async (lock) => {
      if (!lock) throw new SubmissionStateError("Another tab is checking the original send. Try again after it finishes.");
      return operation();
    });
  }
}

/** A hint to reread IndexedDB, never a message/receipt/authentication channel. */
export class SubmissionSignals {
  private channel?: BroadcastChannel;
  private listeners = new Set<() => void>();
  private refresh = () => { for (const listener of this.listeners) { try { listener(); } catch { /* Observers cannot break committed storage. */ } } };
  private visible = () => { if (document.visibilityState === "visible") this.refresh(); };
  private connect(): void {
    if (!this.channel && typeof window !== "undefined" && typeof BroadcastChannel !== "undefined") {
      try {
        this.channel = new BroadcastChannel("cheers.message-submissions.changed.v1");
        this.channel.onmessage = (event) => { if (event.data === "changed") this.refresh(); };
      } catch { /* Entry/focus/reconnect rereads remain available. */ }
    }
  }
  subscribe(listener: () => void): () => void {
    if (!this.listeners.size && typeof window !== "undefined") {
      this.connect();
      window.addEventListener("focus", this.refresh);
      document.addEventListener("visibilitychange", this.visible);
    }
    this.listeners.add(listener);
    return () => { this.listeners.delete(listener); if (!this.listeners.size) this.close(); };
  }
  notify(): void {
    this.refresh(); this.connect();
    try { this.channel?.postMessage("changed"); } catch { /* Notifications are best effort; IndexedDB owns state. */ }
  }
  close(): void {
    this.channel?.close(); this.channel = undefined;
    if (typeof window !== "undefined") {
      window.removeEventListener("focus", this.refresh);
      document.removeEventListener("visibilitychange", this.visible);
    }
    this.listeners.clear();
  }
}
