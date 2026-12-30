import { equals, fromJsonString, toJsonString } from "@bufbuild/protobuf";
import { ErrorEnvelopeSchema, SendMessageRequestSchema, type SubmissionReceipt } from "@cheers/contracts/chat/v2";
import { decodeSubmissionError, decodeSubmissionReceipt, SubmissionResponseError } from "@/api/messageSubmissionContract";
import { BrowserSubmissionGate, SubmissionSignals, type SubmissionGate } from "./browserCoordination";
import { IndexedDBSubmissionStore } from "./indexedDBStore";
import { definitiveRefusal, uuidV7, validatePending, validateScope, SubmissionStateError, type PendingSubmission, type SubmissionOwners, type SubmissionGuard, type SubmissionScope, type SubmissionStore, type SubmissionTransport } from "./types";

export interface CommittedSubmission { pending: PendingSubmission; receipt: SubmissionReceipt }
export interface PreparedSubmission extends SubmissionOwners { scope: SubmissionScope; request: string; draft: string }
const terminal = new Set(["SUBMISSION_DELETED", "SUBMISSION_EXPIRED", "IDEMPOTENCY_CONFLICT"]);
const unguarded: SubmissionGuard = { assertCurrent() {} };

/** Platform-owned persistence/recovery shared by Web message-send callers. */
export class SubmissionOutbox {
  constructor(
    readonly store: SubmissionStore = new IndexedDBSubmissionStore(),
    private readonly gate: SubmissionGate = new BrowserSubmissionGate(),
    private readonly signals = new SubmissionSignals(),
  ) {}
  subscribe(listener: () => void): () => void { return this.signals.subscribe(listener); }
  close(): void { this.signals.close(); }
  notify(): void { this.signals.notify(); }
  private check(guard: SubmissionGuard): void { guard.signal?.throwIfAborted(); guard.assertCurrent(); }
  async pending(scope: SubmissionScope, guard: SubmissionGuard = unguarded): Promise<PendingSubmission | undefined> {
    this.check(guard); validateScope(scope);
    const value = await this.store.read(scope);
    this.check(guard);
    return value === undefined ? undefined : validatePending(value, scope);
  }
  private async persist(value: PendingSubmission, guard: SubmissionGuard): Promise<void> {
    this.check(guard); await this.store.write(value); this.signals.notify(); this.check(guard);
  }
  async send(prepared: PreparedSubmission, transport: SubmissionTransport, guard: SubmissionGuard = unguarded): Promise<CommittedSubmission> {
    validateScope(prepared.scope); this.check(guard);
    // Validate before touching an existing slot; the prepared UUID is retained
    // only for a new send, never substituted during recovery.
    const proposed: PendingSubmission = { scope: { server: prepared.scope.server, account: prepared.scope.account, channel: prepared.scope.channel }, request: prepared.request, draft: prepared.draft, textOwner: prepared.textOwner, policyOwner: prepared.policyOwner, id: fromJsonString(SendMessageRequestSchema, prepared.request).submissionId, version: 1 };
    validatePending(proposed, prepared.scope);
    return this.gate.run(prepared.scope, async () => {
      this.check(guard);
      const saved = await this.pending(prepared.scope, guard);
      if (saved) {
        const original = fromJsonString(SendMessageRequestSchema, saved.request);
        const candidate = fromJsonString(SendMessageRequestSchema, prepared.request); candidate.submissionId = saved.id;
        if (equals(SendMessageRequestSchema, original, candidate)) {
          const reviewed = { ...saved, rejection: undefined };
          await this.persist(reviewed, guard);
          return this.resolveWithRecovery(reviewed, true, transport, guard);
        }
        if (!saved.rejection || saved.receipt || saved.terminalCode) throw new SubmissionStateError("Check the original send before sending an edited draft.");
      }
      await this.persist(proposed, guard); // Transaction commits before any POST.
      return this.resolveWithRecovery(proposed, false, transport, guard);
    });
  }
  async recover(scope: SubmissionScope, transport: SubmissionTransport, options: { reviewed?: boolean; expectedID?: string } = {}, guard: SubmissionGuard = unguarded): Promise<CommittedSubmission | undefined> {
    validateScope(scope); this.check(guard);
    return this.gate.run(scope, async () => {
      let saved = await this.pending(scope, guard);
      if (!saved) return undefined;
      if (options.expectedID !== undefined && saved.id !== options.expectedID) throw new SubmissionStateError("The saved send changed. Review it before retrying.");
      if (saved.rejection && !options.reviewed) throw decodeSubmissionError(saved.rejection.status, saved.rejection.envelope);
      saved = { ...saved, rejection: undefined };
      await this.persist(saved, guard);
      return this.resolve(saved, true, transport, guard);
    });
  }
  async acknowledge(scope: SubmissionScope, id: string, guard: SubmissionGuard = unguarded): Promise<void> {
    validateScope(scope); this.check(guard);
    await this.gate.run(scope, async () => {
      const saved = await this.pending(scope, guard);
      if (!saved || saved.id !== id) return;
      if (!saved.receipt) throw new SubmissionStateError("A committed receipt is required before acknowledging this send.");
      this.check(guard); await this.store.remove(scope, id); this.signals.notify(); this.check(guard);
    }, true, guard.signal);
  }
  async dismissTerminal(scope: SubmissionScope, expectedID: string, guard: SubmissionGuard = unguarded): Promise<void> {
    validateScope(scope); this.check(guard);
    await this.gate.run(scope, async () => {
      const saved = await this.pending(scope, guard);
      if (!saved || saved.id !== expectedID || !["SUBMISSION_DELETED", "SUBMISSION_EXPIRED"].includes(saved.terminalCode ?? "")) {
        throw new SubmissionStateError("The original send is still unconfirmed or has changed.");
      }
      this.check(guard); await this.store.remove(scope, expectedID); this.signals.notify(); this.check(guard);
    });
  }
  async eraseAccount(server: string, account: string): Promise<void> {
    await this.store.eraseAccount(server, account); this.signals.notify();
  }
  private async resolveWithRecovery(saved: PendingSubmission, lookupFirst: boolean, transport: SubmissionTransport, guard: SubmissionGuard): Promise<CommittedSubmission> {
    try { return await this.resolve(saved, lookupFirst, transport, guard); }
    catch (error) {
      this.check(guard);
      const uncertain = error instanceof TypeError || (error instanceof SubmissionResponseError && (error.status >= 500 || error.status === 401 || error.code === "UNEXPECTED_RESPONSE"));
      if (!uncertain) throw error;
      const current = await this.pending(saved.scope, guard);
      if (!current || current.id !== saved.id) throw error;
      // The Web Lock stays held across POST failure and this lookup/retry.
      return this.resolve(current, true, transport, guard);
    }
  }
  private async resolve(saved: PendingSubmission, lookupFirst: boolean, transport: SubmissionTransport, guard: SubmissionGuard): Promise<CommittedSubmission> {
    this.check(guard);
    if (saved.terminalCode) throw new SubmissionStateError(`The original send needs attention (${saved.terminalCode}).`);
    let posted = false;
    const lookup = async () => { this.check(guard); const raw = await transport.lookup(saved); this.check(guard); return raw; };
    const post = async () => { this.check(guard); posted = true; const raw = await transport.submit(saved); this.check(guard); return raw; };
    try {
      if (saved.receipt !== undefined) {
        const raw = lookupFirst ? await lookup() : saved.receipt;
        return { pending: saved, receipt: decodeSubmissionReceipt(raw, saved.id) };
      }
      let raw: string;
      if (lookupFirst) {
        try { raw = await lookup(); }
        catch (error) {
          if (!(error instanceof SubmissionResponseError) || error.status !== 404 || error.code !== "SUBMISSION_UNKNOWN") throw error;
          raw = await post();
        }
      } else raw = await post();
      const receipt = decodeSubmissionReceipt(raw, saved.id);
      const committed = { ...saved, receipt: raw };
      await this.persist(committed, guard);
      return { pending: committed, receipt };
    } catch (error) {
      this.check(guard);
      if (error instanceof SubmissionResponseError) {
        if (terminal.has(error.code)) {
          await this.persist({ ...saved, terminalCode: error.code as PendingSubmission["terminalCode"] }, guard);
        } else if (posted && !saved.receipt && definitiveRefusal(error.status, error.code)) {
          await this.persist({ ...saved, rejection: { status: error.status, envelope: toJsonString(ErrorEnvelopeSchema, error.envelope) } }, guard);
        }
      }
      throw error;
    }
  }
}

/** UUID minting is separate so the exact encoded payload can be stored once. */
export const newSubmissionID = uuidV7;
