import type { TurnPolicy } from "./bots";
import { apiJson } from "./client";
import type { Message } from "@/types";
import { parseLocator } from "@/features/chat/locator";
import type { ResourceInteraction } from "@/features/chat/workbench/interaction";

interface MessagesResponse {
  messages: Message[];
  data: Message[];
  meta: {
    has_more_before: boolean;
    has_more_after: boolean;
    has_more: boolean;
    limit: number;
  };
}

export async function listMessages(
  channelId: string,
  opts: { before?: string; after?: string; since_seq?: number; limit?: number } = {}
): Promise<MessagesResponse> {
  const params = new URLSearchParams();
  if (opts.before) params.set("before", opts.before);
  if (opts.after) params.set("after", opts.after);
  if (opts.since_seq !== undefined) params.set("since_seq", String(opts.since_seq));
  if (opts.limit) params.set("limit", String(opts.limit));
  const qs = params.toString() ? `?${params}` : "";
  return apiJson<MessagesResponse>(
    `/channels/${channelId}/messages${qs}`
  );
}

export interface ForwardSource {
  source_workspace_id?: string;
  source_channel_id: string;
  items: Array<{ msg_id: string }>;
}

export function forwardMessages(channelId: string, forward: ForwardSource): Promise<Message> {
  return apiJson<Message>(`/channels/${channelId}/messages`, {
    method: "POST",
    body: JSON.stringify({ msg_type: "forward", content_data: { forward } }),
  });
}

export type SendMessageOptions = TurnPolicy & {
  file_ids?: string[];
  mention_ids?: string[];
  /** Group tokens (@all/@bots/@humans/@here) or names, resolved server-side. */
  mention_names?: string[];
  reply_to_msg_id?: string;
  // Route the prompt to a specific session in this channel (a bot's "other" or
  // primary session). Omit to use mention-based routing → the channel primary.
  session_id?: string;
  // Resource-context bundle (docs/design/RESOURCE_CONTEXT.md): refs to Cheers
  // resources the sender attached, delivered to any triggered bot.
  context_bundle?: unknown;
  msg_type?: string;
  content_data?: unknown;
};

export async function sendMessage(
  channelId: string,
  content: string,
  opts: SendMessageOptions = {}
): Promise<Message> {
  return apiJson<Message>(`/channels/${channelId}/messages`, {
    method: "POST",
    body: JSON.stringify({ content, ...opts }),
  });
}

export async function cancelMessage(
  channelId: string,
  msgId: string
): Promise<void> {
  await apiJson(`/channels/${channelId}/messages/${msgId}/cancel`, {
    method: "POST",
  });
}

/** Explicit user submission through the existing human message/ACP pipeline. */
export function sendResourceInteraction(channelId: string, event: ResourceInteraction): Promise<Message> {
  const source = parseLocator(event.sourceUri);
  if (source?.kind !== "desk" && !(source?.kind === "resource" && source.resourceKind==="desk")) return Promise.reject(new Error("A Desk resource is required."));
  const path = source.kind==="desk"?source.path:event.sourceUri;
  return sendMessage(channelId, `Resource request ${event.actionId}: ${JSON.stringify(event.input)}`, {
    mention_ids: [event.botId],
    context_bundle: {
      items: source.kind==="desk"?[{ verb: "fs.read", params: { channel_id: channelId, path }, label: path, kind: "file" }]:[],
      interaction: event,
    },
  });
}
