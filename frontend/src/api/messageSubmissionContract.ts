import { create, fromJsonString, toJsonString } from "@bufbuild/protobuf";
import {
  ContextReferenceSchema,
  ErrorEnvelopeSchema,
  ForwardContentSchema,
  InteractionSchema,
  ReadReferenceSchema,
  SendMessageRequestSchema,
  TextContentSchema,
  TurnPermissionsSchema,
  SubmissionReceiptSchema,
  type ErrorEnvelope,
  type SendMessageRequest,
  type SubmissionReceipt,
} from "@cheers/contracts/chat/v2";
import type { ForwardSource, SendMessageOptions } from "./messages";

const uuid = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/;
const uuidV7 = /^[0-9a-f]{8}-[0-9a-f]{4}-7[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/;

function object(value: unknown, name: string): Record<string, unknown> {
  if (!value || typeof value !== "object" || Array.isArray(value) || Object.getPrototypeOf(value) !== Object.prototype) {
    throw new Error(`${name} must be a JSON object.`);
  }
  return value as Record<string, unknown>;
}
function string(value: unknown, name: string): string {
  if (typeof value !== "string") throw new Error(`${name} must be text.`);
  return value;
}
function fields(value: Record<string, unknown>, allowed: readonly string[], name: string): void {
  if (Object.keys(value).some((key) => !allowed.includes(key))) throw new Error(`${name} contains unsupported fields.`);
}

/** Raw resource/action JSON must never round integer sequences through double.
 * BigInt is emitted as a JSON number; already-imprecise JS numbers are refused.
 * Unsupported values are rejected rather than silently removed by stringify. */
export function exactInputJSON(value: unknown): string {
  const ancestors = new Set<object>();
  function encode(item: unknown, depth: number): string {
    if (depth > 100) throw new Error("Input JSON is nested too deeply.");
    if (item === null) return "null";
    if (typeof item === "string" || typeof item === "boolean") return JSON.stringify(item);
    if (typeof item === "bigint") return item.toString();
    if (typeof item === "number") {
      if (!Number.isFinite(item) || (Number.isInteger(item) && !Number.isSafeInteger(item))) {
        throw new Error("Input contains an imprecise number. Preserve integer sequences before sending.");
      }
      return JSON.stringify(item);
    }
    if (typeof item !== "object" || item === undefined) throw new Error("Input contains a value that JSON cannot preserve.");
    if (Object.getOwnPropertySymbols(item).length) throw new Error("Input contains symbol keys that JSON cannot preserve.");
    if (ancestors.has(item)) throw new Error("Input JSON contains a cycle.");
    ancestors.add(item);
    try {
      if (Array.isArray(item)) return `[${Array.from(item, (entry) => encode(entry, depth + 1)).join(",")}]`;
      return `{${Object.entries(object(item, "Input")).map(([key, entry]) => `${JSON.stringify(key)}:${encode(entry, depth + 1)}`).join(",")}}`;
    } finally { ancestors.delete(item); }
  }
  return encode(value, 0);
}

function context(request: SendMessageRequest, value: unknown): void {
  const bundle = object(value, "Context");
  fields(bundle, ["origin", "items", "prompt", "interaction"], "Context");
  if (bundle.origin !== undefined && bundle.origin !== "human") throw new Error("Only human Context can be submitted here.");
  if (bundle.prompt !== undefined) request.contextPrompt = string(bundle.prompt, "Context prompt");
  if (bundle.items !== undefined) {
    if (!Array.isArray(bundle.items)) throw new Error("Context items must be an array.");
    request.contextRefs = bundle.items.map((entry) => {
      const item = object(entry, "Context reference");
      // kind is existing presentation metadata; Gateway derives resource kinds.
      fields(item, ["verb", "params", "label", "kind"], "Context reference");
      if (item.kind !== undefined) string(item.kind, "Context kind");
      return create(ContextReferenceSchema, {
        target: { case: "read", value: create(ReadReferenceSchema, {
          verb: string(item.verb, "Context verb"),
          paramsJson: exactInputJSON(object(item.params, "Context parameters")),
        }) },
        ...(item.label !== undefined ? { label: string(item.label, "Context label") } : {}),
      });
    });
  }
  if (bundle.interaction !== undefined) {
    const action = object(bundle.interaction, "Interaction");
    fields(action, ["v", "sourceUri", "sourceVersion", "surfaceId", "componentId", "actionId", "botId", "invocationId", "input"], "Interaction");
    if (action.v !== 1 || typeof action.sourceVersion !== "number" || !Number.isSafeInteger(action.sourceVersion)) {
      throw new Error("Interaction needs version 1 and an exact source version.");
    }
    request.interaction = create(InteractionSchema, {
      sourceUri: string(action.sourceUri, "Interaction source"),
      sourceVersion: BigInt(action.sourceVersion),
      surfaceId: string(action.surfaceId, "Interaction surface"),
      componentId: string(action.componentId, "Interaction component"),
      actionId: string(action.actionId, "Interaction action"),
      botId: string(action.botId, "Interaction Bot"),
      invocationId: string(action.invocationId, "Interaction invocation"),
      inputJson: exactInputJSON(object(action.input, "Interaction input")),
    });
  }
}

/** Pure adapter only. Caller owns durable IDs, scope, auth and recovery. */
export function encodeTextSubmission(id: string, content: string, options: SendMessageOptions = {}): string {
  if (!uuidV7.test(id)) throw new Error("A canonical submission UUIDv7 is required.");
  if (Object.values(options).some((value) => value === null)) throw new Error("Message options cannot contain explicit null fields.");
  fields(options, ["msg_type", "content_data", "file_ids", "mention_ids", "mention_names", "reply_to_msg_id", "session_id", "context_bundle", "turn_profile", "turn_permissions"], "Message options");
  if ((options.msg_type !== undefined && options.msg_type !== "text") || options.content_data !== undefined) {
    throw new Error("Structured content needs its explicit v2 adapter.");
  }
  const request = create(SendMessageRequestSchema, {
    submissionId: id,
    body: { case: "text", value: create(TextContentSchema, { content: string(content, "Message") }) },
    sessionId: options.session_id,
    replyToMsgId: options.reply_to_msg_id,
    fileIds: options.file_ids,
    mentionIds: options.mention_ids,
    mentionNames: options.mention_names,
    turnProfile: options.turn_profile,
    ...(options.turn_permissions !== undefined ? { turnPermissions: create(TurnPermissionsSchema, { entries: options.turn_permissions }) } : {}),
  });
  if (options.context_bundle !== undefined) context(request, options.context_bundle);
  return toJsonString(SendMessageRequestSchema, request);
}

export function encodeForwardSubmission(id: string, source: ForwardSource): string {
  if (!uuidV7.test(id)) throw new Error("A canonical submission UUIDv7 is required.");
  return toJsonString(SendMessageRequestSchema, create(SendMessageRequestSchema, {
    submissionId: id,
    body: { case: "forward", value: create(ForwardContentSchema, {
      sourceChannelId: source.source_channel_id,
      sourceWorkspaceId: source.source_workspace_id,
      messageIds: source.items.map((item) => item.msg_id),
    }) },
  }));
}

export function decodeSubmissionReceipt(raw: string, expectedID: string): SubmissionReceipt {
  const receipt = fromJsonString(SubmissionReceiptSchema, raw, { ignoreUnknownFields: true });
  if (!uuidV7.test(expectedID) || receipt.submissionId !== expectedID || receipt.submissionStatus !== "COMMITTED"
      || !uuid.test(receipt.messageId) || !receipt.acceptedAt
      || receipt.acceptedTargets.some((target) => ![target.botId, target.sessionId, target.turnId].every((id) => uuid.test(id)))) {
    throw new Error("The server returned an unexpected receipt. Check the original send again.");
  }
  return receipt;
}

export class SubmissionResponseError extends Error {
  readonly code: string;
  constructor(readonly status: number, readonly envelope: ErrorEnvelope) {
    super(envelope.error?.message || "The server could not confirm this send. Check the original send again.");
    this.code = envelope.error?.code || "UNEXPECTED_RESPONSE";
  }
}

export function decodeSubmissionError(status: number, raw: string): SubmissionResponseError {
  try {
    const envelope = fromJsonString(ErrorEnvelopeSchema, raw, { ignoreUnknownFields: true });
    if (envelope.error?.code) return new SubmissionResponseError(status, envelope);
  } catch { /* Proxy/malformed responses cannot establish a definite refusal. */ }
  // Retain HTTP status, but never render arbitrary proxy markup or raw bodies.
  return new SubmissionResponseError(status, create(ErrorEnvelopeSchema));
}
