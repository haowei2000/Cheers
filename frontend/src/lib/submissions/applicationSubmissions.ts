import { BrowserSubmissions } from "./browserSubmissions";
import { SubmissionOutbox } from "./submissionOutbox";
import { scopeKey, type PendingSubmission, type SubmissionOwners, type SubmissionScope } from "./types";
import type { Message } from "@/types";
import type { ForwardSource, SendMessageOptions } from "@/api/messages";

export interface SubmissionConfirmation { pending: PendingSubmission; message: Message; recovered?: boolean }
let shared: SubmissionOutbox | undefined;
const listeners = new Set<(result: SubmissionConfirmation) => void>();
const active = new Map<string, number>();
export const applicationOutbox = (): SubmissionOutbox => shared ??= new SubmissionOutbox();
export const submissionClient = (signal?: AbortSignal): BrowserSubmissions => new BrowserSubmissions(applicationOutbox(), signal);
export const submissionActive = (scope: SubmissionScope): boolean => (active.get(scopeKey(scope)) ?? 0) > 0;
export function onSubmissionConfirmed(listener: (result: SubmissionConfirmation) => void): () => void {
  listeners.add(listener); return () => { listeners.delete(listener); };
}
export function publishConfirmation(client: BrowserSubmissions, result: SubmissionConfirmation): void {
  client.scope(result.pending.scope.channel); // Revalidate before any caller UI state changes.
  for (const listener of listeners) { try { listener(result); } catch { /* One view cannot break a committed send. */ } }
}
async function send(channel: string, action: (client: BrowserSubmissions) => Promise<SubmissionConfirmation>): Promise<SubmissionConfirmation> {
  const client = submissionClient(); const key = scopeKey(client.scope(channel));
  active.set(key, (active.get(key) ?? 0) + 1);
  try { const result = await action(client); publishConfirmation(client, result); return result; }
  finally {
    const count = (active.get(key) ?? 1) - 1;
    if (count) active.set(key, count); else active.delete(key);
    // The last operation may have failed before writing anything. Wake status views.
    applicationOutbox().notify();
  }
}
export const submitText = (channel: string, content: string, options: SendMessageOptions, draft: string): Promise<Message> =>
  submitComposer(channel, content, options, draft, {}).then((result) => result.message);
export const submitComposer = (channel: string, content: string, options: SendMessageOptions, draft: string, owners: SubmissionOwners) =>
  send(channel, (client) => client.sendTextResult(channel, content, options, draft, owners));
export const submitForward = (channel: string, source: ForwardSource): Promise<Message> =>
  send(channel, (client) => client.forwardResult(channel, source)).then((result) => result.message);
