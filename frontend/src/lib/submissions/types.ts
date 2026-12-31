import { fromJsonString } from "@bufbuild/protobuf";
import { SendMessageRequestSchema } from "@cheers/contracts/chat/v2";
import { decodeSubmissionError, decodeSubmissionReceipt } from "@/api/messageSubmissionContract";

export function definitiveRefusal(status: number, code: string): boolean {
  switch (code) {
    case "": case "UNEXPECTED_RESPONSE": return false;
    case "BOT_UNAVAILABLE": return status === 409;
    case "REPLY_UNAVAILABLE": return status === 404;
    case "REFERENCE_UNAVAILABLE": return status === 403;
    default: return [400, 413, 415, 422, 428].includes(status);
  }
}

export interface SubmissionScope { server: string; account: string; channel: string }
// Local-only metadata. These tokens never enter the Gateway payload.
export interface SubmissionOwners { textOwner?: string; policyOwner?: string }
export interface PendingSubmission extends SubmissionOwners {
  version: 1;
  scope: SubmissionScope;
  id: string;
  request: string;
  /** Original composer text; selected resource/attachment IDs stay in request. */
  draft: string;
  receipt?: string;
  terminalCode?: "SUBMISSION_DELETED" | "SUBMISSION_EXPIRED" | "IDEMPOTENCY_CONFLICT";
  rejection?: { status: number; envelope: string };
}
export interface SubmissionStore {
  read(scope: SubmissionScope): Promise<PendingSubmission | undefined>;
  write(value: PendingSubmission): Promise<void>;
  remove(scope: SubmissionScope, id: string): Promise<void>;
  eraseAccount(server: string, account: string): Promise<void>;
}
export interface SubmissionTransport {
  submit(value: PendingSubmission): Promise<string>;
  lookup(value: PendingSubmission): Promise<string>;
}
export interface SubmissionGuard { assertCurrent(): void; signal?: AbortSignal }
export const scopeKey = (scope: SubmissionScope): string => JSON.stringify([scope.server, scope.account, scope.channel]);
export const accountKey = (server: string, account: string): string => JSON.stringify([server, account]);
export const isSubmissionID = (value: string): boolean => /^[0-9a-f]{8}-[0-9a-f]{4}-7[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/.test(value);

export class SubmissionStateError extends Error {}

export function validateScope(scope: SubmissionScope): void {
  if (!scope || typeof scope.server !== "string" || typeof scope.account !== "string" || typeof scope.channel !== "string"
      || Object.keys(scope).some((key) => !["server", "account", "channel"].includes(key))) throw new SubmissionStateError("Invalid pending-send scope.");
  const url = new URL(scope.server);
  if (!["http:", "https:"].includes(url.protocol) || url.username || url.password || url.search || url.hash
      || !url.pathname.endsWith("/api/v1/") || url.href !== scope.server || !scope.account || !scope.channel) {
    throw new SubmissionStateError("The pending send has an invalid server, account or channel.");
  }
}

/** IndexedDB contents are untrusted local input; fail closed on corruption. */
export function validatePending(value: PendingSubmission, scope: SubmissionScope): PendingSubmission {
  validateScope(scope);
  if (!value || Object.keys(value).some((key) => !["version", "scope", "id", "request", "draft", "textOwner", "policyOwner", "receipt", "terminalCode", "rejection"].includes(key)) || value.version !== 1 || !value.scope || scopeKey(value.scope) !== scopeKey(scope)
      || [value.textOwner, value.policyOwner].some((id) => id !== undefined && (typeof id !== "string" || !isSubmissionID(id)))
      || typeof value.id !== "string" || !isSubmissionID(value.id) || typeof value.request !== "string" || typeof value.draft !== "string") {
    throw new SubmissionStateError("The saved send is inconsistent. Keep it for review.");
  }
  const request = fromJsonString(SendMessageRequestSchema, value.request);
  if (request.submissionId !== value.id || request.body.case === undefined) throw new SubmissionStateError("The saved request does not match its submission ID.");
  if (value.receipt !== undefined) {
    if (typeof value.receipt !== "string") throw new SubmissionStateError("The saved receipt is inconsistent.");
    decodeSubmissionReceipt(value.receipt, value.id);
  }
  if (value.terminalCode !== undefined && !["SUBMISSION_DELETED", "SUBMISSION_EXPIRED", "IDEMPOTENCY_CONFLICT"].includes(value.terminalCode)) {
    throw new SubmissionStateError("The saved send has an unknown terminal state.");
  }
  if (value.rejection !== undefined) {
    const rejection = value.rejection;
    if (!rejection || Object.keys(rejection).some((key) => !["status", "envelope"].includes(key)) || typeof rejection.envelope !== "string"
        || !definitiveRefusal(rejection.status, decodeSubmissionError(rejection.status, rejection.envelope).code) || value.receipt !== undefined) {
      throw new SubmissionStateError("The saved refusal is inconsistent.");
    }
  }
  return value;
}

export function uuidV7(now = Date.now()): string {
  if (!Number.isSafeInteger(now) || now < 0 || now > 0xffffffffffff) throw new SubmissionStateError("The device clock cannot create a submission ID.");
  const bytes = crypto.getRandomValues(new Uint8Array(16));
  for (let index = 0; index < 6; index++) bytes[index] = Number((BigInt(now) >> BigInt((5 - index) * 8)) & 255n);
  bytes[6] = (bytes[6] & 15) | 0x70; bytes[8] = (bytes[8] & 63) | 0x80;
  const hex = Array.from(bytes, (byte) => byte.toString(16).padStart(2, "0")).join("");
  return `${hex.slice(0, 8)}-${hex.slice(8, 12)}-${hex.slice(12, 16)}-${hex.slice(16, 20)}-${hex.slice(20)}`;
}
