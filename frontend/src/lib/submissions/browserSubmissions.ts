import { encodeForwardSubmission, encodeTextSubmission, decodeSubmissionError, decodeSubmissionReceipt } from "@/api/messageSubmissionContract";
import type { ForwardSource, SendMessageOptions } from "@/api/messages";
import { authSessionGeneration, useAuthStore } from "@/stores/authStore";
import { clientSessionGeneration } from "@/lib/clientSession";
import { apiBase, serverConfigRevision } from "@/lib/serverConfig";
import type { Message } from "@/types";
import { SubmissionOutbox, newSubmissionID, type CommittedSubmission } from "./submissionOutbox";
import { validateScope, SubmissionStateError, type PendingSubmission, type SubmissionOwners, type SubmissionGuard, type SubmissionScope, type SubmissionTransport } from "./types";

function serverRoot(): string {
  const root = new URL(`${apiBase().replace(/\/$/, "")}/`, location.href).href;
  validateScope({ server: root, account: "validation", channel: "validation" });
  return root;
}

/** Capture per user action/channel attachment, not once for the whole application.
 * All Web send surfaces share the application outbox through applicationSubmissions. */
export class BrowserSubmissions {
  private readonly account: string;
  private readonly server: string;
  private readonly authGeneration = authSessionGeneration();
  private readonly sessionGeneration = clientSessionGeneration();
  private readonly serverRevision = serverConfigRevision();
  private readonly guard: SubmissionGuard;
  constructor(private readonly outbox: SubmissionOutbox, signal?: AbortSignal) {
    const auth = useAuthStore.getState();
    if (!auth.user?.user_id || !auth.token || auth.sessionExpired) throw new SubmissionStateError("Sign in before checking pending sends.");
    this.account = auth.user.user_id; this.server = serverRoot();
    this.guard = { signal, assertCurrent: () => this.assertCurrent() };
  }
  private assertCurrent(): void {
    const auth = useAuthStore.getState();
    if (!auth.token || auth.sessionExpired || auth.user?.user_id !== this.account || authSessionGeneration() !== this.authGeneration
        || clientSessionGeneration() !== this.sessionGeneration || serverConfigRevision() !== this.serverRevision || serverRoot() !== this.server) {
      throw new SubmissionStateError("The signed-in account or server changed. Check this send from its original account.");
    }
  }
  scope(channel: string): SubmissionScope {
    this.assertCurrent(); const scope = { server: this.server, account: this.account, channel }; validateScope(scope); return scope;
  }
  pending(channel: string): Promise<PendingSubmission | undefined> { return this.outbox.pending(this.scope(channel), this.guard); }
  subscribe(listener: () => void): () => void {
    return this.outbox.subscribe(() => { try { this.assertCurrent(); } catch { return; } listener(); });
  }
  async sendText(channel: string, content: string, options: SendMessageOptions = {}, draft = content): Promise<Message> {
    return (await this.sendTextResult(channel, content, options, draft)).message;
  }
  async sendTextResult(channel: string, content: string, options: SendMessageOptions = {}, draft = content, owners: SubmissionOwners = {}): Promise<{ pending: PendingSubmission; message: Message }> {
    const scope = this.scope(channel);
    const committed = await this.outbox.send({ scope, request: encodeTextSubmission(newSubmissionID(), content, options), draft, textOwner: owners.textOwner, policyOwner: owners.policyOwner }, this.transport(), this.guard);
    return { pending: committed.pending, message: await this.materialize(committed) };
  }
  async forward(channel: string, source: ForwardSource): Promise<Message> {
    return (await this.forwardResult(channel, source)).message;
  }
  async forwardResult(channel: string, source: ForwardSource): Promise<{ pending: PendingSubmission; message: Message }> {
    const scope = this.scope(channel);
    const committed = await this.outbox.send({ scope, request: encodeForwardSubmission(newSubmissionID(), source), draft: "" }, this.transport(), this.guard);
    return { pending: committed.pending, message: await this.materialize(committed) };
  }
  async recover(channel: string, options: { reviewed?: boolean; expectedID?: string } = {}): Promise<{ pending: PendingSubmission; message: Message } | undefined> {
    const committed = await this.outbox.recover(this.scope(channel), this.transport(), options, this.guard);
    if (!committed) return undefined;
    return { pending: committed.pending, message: await this.materialize(committed) };
  }
  /** Another tab may already have acknowledged the record. This lookup never POSTs. */
  async confirmKnown(pending: PendingSubmission): Promise<{ pending: PendingSubmission; message: Message }> {
    this.match(pending);
    const raw = await this.transport().lookup(pending);
    const receipt = decodeSubmissionReceipt(raw, pending.id);
    return { pending, message: await this.materialize({ pending, receipt }) };
  }
  async approveConsent(channel: string, id: string, reviewedEnvelope: string): Promise<{ pending: PendingSubmission; message: Message } | undefined> {
    const saved = await this.pending(channel);
    if (!saved || saved.id !== id || saved.rejection?.envelope !== reviewedEnvelope) throw new SubmissionStateError("The sharing notice changed. Review it again.");
    const error = decodeSubmissionError(saved.rejection.status, reviewedEnvelope);
    const notices = error.envelope.error?.aiDisclosures ?? [];
    if (error.code !== "AI_CONSENT_REQUIRED" || !notices.length) throw new SubmissionStateError("A sharing notice is required before approval.");
    for (const notice of notices) {
      if (!notice.botId || !notice.policyVersion) throw new SubmissionStateError("The sharing notice is incomplete.");
      const response = await this.request("v1", ["channels", channel, "bots", notice.botId, "ai-consent"], {
        method: "POST", body: JSON.stringify({ policy_version: notice.policyVersion }),
      });
      if (!response.ok) {
        await response.body?.cancel();
        if (response.status === 409) return this.recover(channel, { reviewed: true, expectedID: id });
        throw new SubmissionStateError("Sharing approval could not be saved. Check the original send again.");
      }
      await response.body?.cancel();
    }
    return this.recover(channel, { reviewed: true, expectedID: id });
  }
  dismissTerminal(channel: string, expectedID: string): Promise<void> {
    return this.outbox.dismissTerminal(this.scope(channel), expectedID, this.guard);
  }
  private transport(): SubmissionTransport {
    const read = async (version: "v1" | "v2", segments: string[], init: RequestInit = {}) => {
      const response = await this.request(version, segments, init);
      const raw = await response.text(); this.assertCurrent(); this.guard.signal?.throwIfAborted();
      if (!response.ok) throw decodeSubmissionError(response.status, raw);
      return raw;
    };
    return {
      submit: (value) => {
        this.match(value);
        return read("v2", ["channels", value.scope.channel, "messages"], { method: "POST", body: value.request });
      },
      lookup: (value) => {
        this.match(value);
        return read("v2", ["channels", value.scope.channel, "submissions", value.id]);
      },
    };
  }
  private match(value: PendingSubmission): void {
    this.assertCurrent();
    if (value.scope.server !== this.server || value.scope.account !== this.account) throw new SubmissionStateError("The pending send belongs to another account or server.");
  }
  private async request(version: "v1" | "v2", segments: string[], init: RequestInit = {}, refreshed = false): Promise<Response> {
    this.assertCurrent(); this.guard.signal?.throwIfAborted();
    const root = version === "v2" ? this.server.replace(/v1\/$/, "v2/") : this.server;
    if (segments.some((segment) => !segment || segment === "." || segment === "..")) throw new SubmissionStateError("Invalid pending-send route.");
    const url = root + segments.map(encodeURIComponent).join("/");
    const response = await fetch(url, { ...init, signal: this.guard.signal, credentials: "include", redirect: "error", cache: "no-store",
      headers: { "Content-Type": "application/json", Authorization: `Bearer ${useAuthStore.getState().token}` } });
    this.assertCurrent(); this.guard.signal?.throwIfAborted();
    if (response.status === 401 && !refreshed) {
      const token = await useAuthStore.getState().restoreSession();
      this.assertCurrent(); this.guard.signal?.throwIfAborted();
      if (token && (init.method === undefined || init.method === "GET")) {
        await response.body?.cancel(); return this.request(version, segments, init, true);
      }
      // A POST is never replayed here. The outbox first queries its original ID.
      if (!token) useAuthStore.getState().markSessionExpired();
    }
    return response;
  }
  private async materialize(committed: CommittedSubmission): Promise<Message> {
    this.match(committed.pending);
    const response = await this.request("v1", ["channels", committed.pending.scope.channel, "messages", committed.receipt.messageId]);
    if (!response.ok) throw new SubmissionStateError("The message is committed. Check again to load its confirmed content.");
    const message = await response.json() as Message & { channel_id?: unknown };
    this.assertCurrent(); this.guard.signal?.throwIfAborted();
    if (message.msg_id !== committed.receipt.messageId || message.channel_id !== committed.pending.scope.channel || message.is_partial) {
      throw new SubmissionStateError("The server returned a different message. Keep the saved receipt.");
    }
    await this.outbox.acknowledge(committed.pending.scope, committed.pending.id, this.guard);
    return message;
  }
}
