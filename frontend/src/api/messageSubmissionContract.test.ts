import { describe, expect, it } from "vitest";
import { fromJsonString } from "@bufbuild/protobuf";
import { SendMessageRequestSchema } from "@cheers/contracts/chat/v2";
import { TurnProfile } from "./bots";
import {
  decodeSubmissionError, decodeSubmissionReceipt, encodeForwardSubmission,
  encodeTextSubmission, exactInputJSON,
} from "./messageSubmissionContract";

const id = "019b659f-bc00-7000-8000-000000000001";
const message = "00000000-0000-4000-8000-000000000002";
const receipt = () => ({ submission_id: id, message_id: message, submission_status: "COMMITTED", accepted_at: "2026-12-28T00:00:00Z" });

describe("Web v2 submission contract adapter", () => {
  it("uses generated field spellings and preserves optional presence", () => {
    const raw = encodeTextSubmission(id, " Hello ", { session_id: message, reply_to_msg_id: message, mention_names: ["@all"], file_ids: [message] });
    expect(JSON.parse(raw)).toMatchObject({ submission_id: id, text: { content: " Hello " }, session_id: message, reply_to_msg_id: message });
    const value = fromJsonString(SendMessageRequestSchema, raw);
    expect(value.mentionNames).toEqual(["@all"]);
    const absent = JSON.parse(encodeTextSubmission(id, "Hello"));
    expect(absent).not.toHaveProperty("session_id");
    expect(absent).not.toHaveProperty("turn_permissions");
    expect(JSON.parse(encodeTextSubmission(id, "Hello", { session_id: "" }))).toHaveProperty("session_id", "");
  });

  it("keeps absent and explicitly empty custom permission policies distinct", () => {
    expect(JSON.parse(encodeTextSubmission(id, "Hello", { turn_profile: TurnProfile.Custom, turn_permissions: {} })))
      .toHaveProperty("turn_permissions", {});
  });

  it("maps supplementary prompt/read refs and preserves raw 64-bit sequences", () => {
    const raw = encodeTextSubmission(id, "Read", { context_bundle: { origin: "human", prompt: "Extra background", items: [{
      verb: "channel.messages.by-seq", params: { min_seq: 9223372036854775807n, max_seq: 9223372036854775807n }, label: "Selection", kind: "message",
    }] } });
    const value = fromJsonString(SendMessageRequestSchema, raw);
    expect(value.contextPrompt).toBe("Extra background");
    const target = value.contextRefs[0].target;
    expect(target.case).toBe("read");
    if (target.case === "read") expect(target.value.paramsJson).toBe('{"min_seq":9223372036854775807,"max_seq":9223372036854775807}');
  });

  it("rejects already-rounded numbers and JSON values that would silently disappear", () => {
    for (const value of [{ seq: Number.MAX_SAFE_INTEGER + 1 }, { seq: NaN }, { value: undefined }, { value: () => 1 }, { [Symbol("hidden")]: "value" }, new Date(), [undefined]]) {
      expect(() => exactInputJSON(value)).toThrow();
    }
    const cyclic: Record<string, unknown> = {}; cyclic.self = cyclic;
    expect(() => exactInputJSON(cyclic)).toThrow(/cycle/);
    expect(exactInputJSON({ quote: '"', fractional: 0.5, nested: [true, null] })).toBe(JSON.stringify({ quote: '"', fractional: 0.5, nested: [true, null] }));
  });

  it("forwards original IDs for a Gateway-owned snapshot", () => {
    const value = fromJsonString(SendMessageRequestSchema, encodeForwardSubmission(id, {
      source_workspace_id: message, source_channel_id: message, items: [{ msg_id: message }],
    }));
    expect(value.body.case).toBe("forward");
    if (value.body.case === "forward") expect(value.body.value.messageIds).toEqual([message]);
  });

  it("preserves typed Interaction fields, source version and exact action input", () => {
    const value = fromJsonString(SendMessageRequestSchema, encodeTextSubmission(id, "Request", { context_bundle: { interaction: {
      v: 1, sourceUri: "cheers:desk/plan.md", sourceVersion: Number.MAX_SAFE_INTEGER, surfaceId: "form", componentId: "submit",
      actionId: "apply", botId: message, invocationId: message, input: { count: 9223372036854775807n },
    } } }));
    expect(value.interaction?.sourceVersion).toBe(BigInt(Number.MAX_SAFE_INTEGER));
    expect(value.interaction?.inputJson).toBe('{"count":9223372036854775807}');
    expect(JSON.parse(encodeTextSubmission(id, "Request", { context_bundle: { interaction: {
      v: 1, sourceUri: "cheers:desk/plan.md", sourceVersion: 1, surfaceId: "form", componentId: "submit",
      actionId: "apply", botId: message, invocationId: message, input: {},
    } } })).interaction.source_version).toBe("1");
  });

  it("refuses unsupported payloads instead of dropping content", () => {
    expect(() => encodeTextSubmission(message, "Hello")).toThrow(/UUIDv7/);
    expect(() => encodeTextSubmission(id, "Hello", { session_id: null } as unknown as Parameters<typeof encodeTextSubmission>[2])).toThrow(/null/);
    expect(() => encodeTextSubmission(id, "Hello", { msg_type: "forward", content_data: {} })).toThrow(/explicit v2/);
    for (const context_bundle of [null, { origin: "handoff" }, { items: [{ verb: "fs.read", params: {}, preview: "hidden content" }] }, { unsupported: true }]) {
      expect(() => encodeTextSubmission(id, "Hello", { context_bundle })).toThrow();
    }
  });

  it("accepts additive receipt fields but checks identity, commit state and target IDs", () => {
    expect(decodeSubmissionReceipt(JSON.stringify({ ...receipt(), future: true }), id).messageId).toBe(message);
    for (const invalid of [{ ...receipt(), submission_id: message }, { ...receipt(), submission_status: "RUNNING" }, { ...receipt(), accepted_at: null },
      { ...receipt(), message_id: "bad" }, { ...receipt(), accepted_targets: [{ bot_id: message, session_id: "bad", turn_id: message }] }]) {
      expect(() => decodeSubmissionReceipt(JSON.stringify(invalid), id)).toThrow();
    }
  });

  it("retains typed consent disclosures without treating them as authorization", () => {
    const error = decodeSubmissionError(428, JSON.stringify({ error: { code: "AI_CONSENT_REQUIRED", message: "Review sharing", ai_disclosures: [{ bot_id: message, bot_name: "Helper", provider_name: "Provider", policy_version: "2" }], future: true } }));
    expect(error.status).toBe(428);
    expect(error.code).toBe("AI_CONSENT_REQUIRED");
    expect(error.envelope.error?.aiDisclosures[0].providerName).toBe("Provider");
  });

  it("never surfaces raw proxy content or coerces numeric error codes", () => {
    for (const raw of ["<html>private proxy details</html>", "invalid", '{"error":{"code":123}}', "{}"]) {
      const error = decodeSubmissionError(503, raw);
      expect(error.code).toBe("UNEXPECTED_RESPONSE");
      expect(error.message).not.toContain(raw);
      expect(error.status).toBe(503);
    }
  });
});
