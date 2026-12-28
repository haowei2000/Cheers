import { authSessionGeneration, useAuthStore } from "@/stores/authStore";
import { serverConfigRevision } from "@/lib/serverConfig";
import { decodeSubmissionError } from "@/api/messageSubmissionContract";
import { onSubmissionConfirmed, publishConfirmation, submissionActive, submissionClient, type SubmissionConfirmation } from "./applicationSubmissions";
import { scopeKey, type PendingSubmission } from "./types";
import type { BrowserSubmissions } from "./browserSubmissions";

export interface RecoveryState {
  pending?: PendingSubmission;
  confirmation?: SubmissionConfirmation;
  error?: string;
  busy: boolean;
  active: boolean;
  editingID?: string;
}

/** A channel-scoped UI controller. Broadcast/focus hints only reread storage. */
export class ChannelRecovery {
  private state: RecoveryState = { busy: true, active: false };
  private listeners = new Set<() => void>();
  private client?: BrowserSubmissions;
  private abort?: AbortController;
  private stops: Array<() => void> = [];
  private alive = false;
  private epoch = 0;
  private reading = 0;
  private running = false;
  private last?: PendingSubmission;
  private seen = new Set<string>();
  constructor(private readonly channel?: string, private readonly binding?: { identity: string; server: number }) {}
  snapshot = (): RecoveryState => this.state;
  subscribe = (listener: () => void): (() => void) => { this.listeners.add(listener); return () => { this.listeners.delete(listener); }; };
  private update(patch: Partial<RecoveryState>): void {
    if (!this.alive) return;
    this.state = { ...this.state, ...patch }; for (const listener of this.listeners) listener();
  }
  start(): () => void {
    this.alive = true;
    const epoch = ++this.epoch;
    if (!this.channel) { this.update({ busy: false }); return () => { this.alive = false; }; }
    try {
      const auth = useAuthStore.getState();
      const identity = `${auth.user?.user_id ?? ""}:${authSessionGeneration()}:${Boolean(auth.token)}:${auth.sessionExpired}`;
      if (this.binding && (this.binding.identity !== identity || this.binding.server !== serverConfigRevision())) throw new Error("The signed-in account or server changed.");
      this.abort = new AbortController(); this.client = submissionClient(this.abort.signal);
      const client = this.client; const key = scopeKey(client.scope(this.channel));
      this.stops = [client.subscribe(() => { void this.refresh(); }), onSubmissionConfirmed((result) => {
        try { if (scopeKey(client.scope(this.channel!)) === key && scopeKey(result.pending.scope) === key) this.confirm(result); } catch { /* Stale channel/account. */ }
      })];
      void this.enter(epoch);
    } catch (error) { this.update({ busy: false, error: error instanceof Error ? error.message : "Pending sends could not be loaded." }); }
    return () => { this.alive = false; this.reading++; this.abort?.abort(); for (const stop of this.stops) stop(); this.stops = []; };
  }
  private confirm(result: SubmissionConfirmation): void {
    if (!this.alive || this.seen.has(result.pending.id)) return;
    this.seen.add(result.pending.id); this.last = undefined; this.reading++;
    this.update({ confirmation: result, pending: undefined, error: undefined, editingID: undefined });
    void this.refresh(false);
  }
  private async refresh(confirmRemoved = true): Promise<boolean> {
    const client = this.client; if (!client || !this.channel || !this.alive) return false;
    const revision = ++this.reading;
    try {
      const pending = await client.pending(this.channel);
      if (!this.alive || revision !== this.reading) return false;
      const active = submissionActive(client.scope(this.channel));
      const changed = pending?.id !== this.state.pending?.id || pending?.rejection?.envelope !== this.state.pending?.rejection?.envelope;
      if (pending) this.last = pending;
      this.update({ pending, active, ...(changed || (!pending && !this.last) ? { error: undefined } : {}), ...(this.state.editingID !== pending?.id ? { editingID: undefined } : {}) });
      // A different tab can acknowledge between notifications. Absence itself
      // is never confirmation; use the known ID in a lookup-only operation.
      if (!pending && this.last && !this.seen.has(this.last.id) && confirmRemoved && !this.running && !active) {
        const result = await client.confirmKnown(this.last);
        if (this.alive) { const recovered = { ...result, recovered: true }; publishConfirmation(client, recovered); this.confirm(recovered); }
      }
      return true;
    } catch (error) {
      if (this.alive && revision === this.reading) this.update({ error: error instanceof Error ? error.message : "Check the original send again." });
      return revision === this.reading;
    }
  }
  private async enter(epoch: number): Promise<void> {
    // Reconnect/focus can supersede the first read before it installs state.
    // Entry must observe an applied snapshot before deciding there is no send.
    while (!(await this.refresh(false))) { if (epoch !== this.epoch || !this.alive) return; }
    if (epoch !== this.epoch || !this.alive) return; this.update({ busy: false });
    const pending = this.state.pending;
    if (pending && !pending.rejection && !pending.terminalCode && !this.state.active) await this.check(false);
  }
  reconnect = (): void => {
    if (!this.running && !this.state.active && this.state.pending && !this.state.pending.rejection && !this.state.pending.terminalCode) void this.check(false);
    else void this.refresh();
  };
  private async run(action: (client: BrowserSubmissions) => Promise<SubmissionConfirmation | undefined>): Promise<void> {
    if (this.running || !this.client || !this.channel || !this.alive) return;
    this.running = true; this.update({ busy: true, error: undefined });
    try {
      const result = await action(this.client);
      if (result && this.alive) { const recovered = { ...result, recovered: true }; publishConfirmation(this.client, recovered); this.confirm(recovered); }
    } catch (error) {
      if (this.alive) this.update({ error: error instanceof Error ? error.message : "Check the original send again." });
    } finally { this.running = false; if (this.alive) { await this.refresh(false); this.update({ busy: false }); } }
  }
  check = async (reviewed = true): Promise<void> => {
    const pending = this.state.pending ?? this.last;
    if (!pending || this.state.active) return;
    const consent = pending.rejection && decodeSubmissionError(pending.rejection.status, pending.rejection.envelope).code === "AI_CONSENT_REQUIRED";
    await this.run((client) => this.state.pending
      ? client.recover(this.channel!, { reviewed: reviewed && !consent, expectedID: pending.id })
      : client.confirmKnown(pending));
  };
  approve = async (pending: PendingSubmission): Promise<void> => {
    if (!pending.rejection) return;
    await this.run((client) => client.approveConsent(this.channel!, pending.id, pending.rejection!.envelope));
  };
  edit = (): void => {
    const pending = this.state.pending;
    if (pending?.rejection && !pending.receipt && !pending.terminalCode && !this.running && !this.state.active) this.update({ editingID: pending.id });
  };
  dismiss = async (): Promise<void> => {
    const pending = this.state.pending; if (!pending) return;
    await this.run(async (client) => { await client.dismissTerminal(this.channel!, pending.id); this.last = undefined; return undefined; });
  };
}
