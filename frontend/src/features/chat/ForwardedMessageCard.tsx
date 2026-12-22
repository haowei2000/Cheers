import { useNavigate, useParams } from "react-router-dom";
import { MarkdownRenderer } from "@/components/MarkdownRenderer";
import { CorrespondenceQuote, type CorrespondenceQuoteItem } from "@/components/ui/correspondence-quote";

export interface ForwardedMessageItem {
  msg_id: string;
  sender_id: string;
  sender_name: string;
  sender_type?: "user" | "bot" | "system";
  avatar_url?: string | null;
  content: string;
  created_at?: string;
}

export interface ForwardedPayload {
  source_workspace_id?: string;
  source_channel_id?: string;
  source_channel_name: string;
  source_channel_type?: string;
  items: ForwardedMessageItem[];
}

export function parseForwardPayload(data: unknown): ForwardedPayload | null {
  if (!data || typeof data !== "object") return null;
  // Older saved cards stored the payload directly.
  const payload = "forward" in data ? data.forward : data;
  if (!payload || typeof payload !== "object") return null;
  const raw = payload as Record<string, unknown>;
  if (typeof raw.source_channel_id !== "string" || !Array.isArray(raw.items) || raw.items.length === 0) {
    return null;
  }
  const items = raw.items.filter(
    (item): item is ForwardedMessageItem => {
      if (!item || typeof item !== "object") return false;
      const candidate = item as Record<string, unknown>;
      return (
        typeof candidate.msg_id === "string" &&
        typeof candidate.sender_id === "string" &&
        typeof candidate.sender_name === "string" &&
        typeof candidate.content === "string"
      );
    },
  );
  if (items.length === 0) return null;
  return {
    source_workspace_id: typeof raw.source_workspace_id === "string" ? raw.source_workspace_id : undefined,
    source_channel_id: raw.source_channel_id,
    source_channel_name:
      typeof raw.source_channel_name === "string" && raw.source_channel_name.trim()
        ? raw.source_channel_name
        : "channel",
    source_channel_type: typeof raw.source_channel_type === "string" ? raw.source_channel_type : undefined,
    items,
  };
}

/**
 * Fallback parser for historical forwarded messages stored as markdown
 * blockquotes before structured `content_data.forward` existed.
 */
export function parseLegacyForwardMarkdown(content: string): ForwardedPayload | null {
  const normalized = content.replace(/\r\n/g, "\n").trim();
  const lines = normalized.split("\n");
  if (lines.length < 2) return null;

  const headerMatch = lines[0].trim().match(/^\*{0,2}↪\s*Forwarded from\s+(.+?)\*{0,2}$/);
  if (!headerMatch) return null;

  const sourceRaw = headerMatch[1].trim();
  const isDm = sourceRaw.toLowerCase() === "a direct message";
  const source_channel_type = isDm ? "dm" : "channel";
  const source_channel_name = isDm
    ? "Direct Message"
    : sourceRaw.startsWith("#")
      ? sourceRaw.slice(1)
      : sourceRaw;

  const bodyLines = lines.slice(1);
  if (!bodyLines.some((line) => line.trimStart().startsWith(">"))) return null;

  const items: ForwardedMessageItem[] = [];
  let currentSender: string | null = null;
  let currentBody: string[] = [];

  const flush = () => {
    if (currentSender === null) return;
    items.push({
      msg_id: `legacy-${items.length}`,
      sender_id: "",
      sender_name: currentSender,
      content: currentBody.join("\n").trim(),
    });
    currentSender = null;
    currentBody = [];
  };

  for (const rawLine of bodyLines) {
    const trimmed = rawLine.trimStart();
    if (!trimmed.startsWith(">")) {
      if (currentSender !== null) currentBody.push(rawLine);
      continue;
    }
    const stripped = trimmed.slice(1).replace(/^ /, "");
    const senderMatch = stripped.match(/^\*\*(.+?)\*\*:\s*(.*)$/);
    if (senderMatch) {
      flush();
      currentSender = senderMatch[1].trim() || "Unknown";
      if (senderMatch[2]) currentBody.push(senderMatch[2]);
      continue;
    }
    if (stripped === "" && currentSender !== null && currentBody.length > 0) {
      currentBody.push("");
    } else if (currentSender !== null) {
      currentBody.push(stripped);
    }
  }
  flush();

  if (items.length === 0) return null;
  return {
    source_channel_name,
    source_channel_type,
    items,
  };
}

function summarizeLine(content: string): string {
  const safe = typeof content === "string" ? content : "";
  const clean = safe.replace(/<#file:[^>]+>/g, "").replace(/\s+/g, " ").trim();
  return clean || "(empty message)";
}

function fmtShortTime(iso?: string): string {
  if (!iso) return "";
  const d = new Date(iso);
  if (Number.isNaN(d.getTime())) return "";
  return d.toLocaleString(undefined, { month: "short", day: "numeric", hour: "2-digit", minute: "2-digit" });
}

export function ForwardedMessageCard({ payload }: { payload: ForwardedPayload }) {
  const navigate = useNavigate();
  const { workspaceId } = useParams<{ workspaceId?: string }>();

  const sourceLabel =
    payload.source_channel_type === "dm"
      ? payload.source_channel_name || "Direct Message"
      : `#${payload.source_channel_name}`;
  const canJump = Boolean(payload.source_channel_id);
  const firstMsgId = payload.items[0]?.msg_id;

  function jumpToSource(msgId?: string) {
    if (!payload.source_channel_id) return;
    if (msgId && !msgId.startsWith("legacy-")) {
      const target = document.querySelector<HTMLElement>(
        `[data-msg-id="${CSS.escape(msgId)}"]`,
      );
      if (target) {
        target.scrollIntoView({ block: "center", behavior: "smooth" });
        return;
      }
    }
    const resolvedWorkspaceId = payload.source_workspace_id || workspaceId;
    const targetPath = resolvedWorkspaceId
      ? `/chat/${resolvedWorkspaceId}/${payload.source_channel_id}`
      : `/chat`;
    navigate(targetPath);
  }

  const quoteItems: CorrespondenceQuoteItem[] = payload.items.map((item) => ({
    id: item.msg_id,
    senderId: item.sender_id,
    senderName: item.sender_name,
    avatarUrl: item.avatar_url,
    excerpt: summarizeLine(item.content),
    body: item.content,
    timestamp: fmtShortTime(item.created_at),
  }));

  return (
    <CorrespondenceQuote
      sourceLabel={sourceLabel}
      items={quoteItems}
      onJumpSource={canJump ? () => jumpToSource(firstMsgId) : undefined}
      onJumpItem={canJump ? (item) => jumpToSource(item.id) : undefined}
      renderBody={(item) => <MarkdownRenderer content={item.body || "(empty message)"} />}
    />
  );
}
