import { useState } from "react";
import { useNavigate } from "react-router-dom";
import { ArrowUpRight, Forward, Maximize2 } from "@/components/icons/actions/action-icons";
import { ActionTargetChip } from "@/components/ui/action-target-chip";
import { Avatar } from "@/components/ui/avatar";
import { Button } from "@/components/ui/button";
import { Dialog } from "@/components/ui/dialog";
import { IconButton } from "@/components/ui/icon-button";
import { ItemList, OperationsItem } from "@/components/ui/item";
import { MarkdownRenderer } from "@/components/MarkdownRenderer";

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
  source_channel_id: string;
  source_channel_name: string;
  source_channel_type?: string;
  items: ForwardedMessageItem[];
}

export function parseForwardPayload(data: unknown): ForwardedPayload | null {
  if (!data || typeof data !== "object") return null;
  const raw = data as Record<string, unknown>;
  if (typeof raw.source_channel_id !== "string" || !Array.isArray(raw.items) || raw.items.length === 0) {
    return null;
  }
  const items = raw.items.filter(
    (item): item is ForwardedMessageItem =>
      Boolean(item && typeof item === "object" && typeof (item as ForwardedMessageItem).msg_id === "string"),
  );
  if (items.length === 0) return null;
  return {
    source_channel_id: raw.source_channel_id,
    source_channel_name:
      typeof raw.source_channel_name === "string" && raw.source_channel_name.trim()
        ? raw.source_channel_name
        : "channel",
    source_channel_type: typeof raw.source_channel_type === "string" ? raw.source_channel_type : undefined,
    items,
  };
}

function summarizeLine(content: string): string {
  const clean = content.replace(/<#file:[^>]+>/g, "").replace(/\s+/g, " ").trim();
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
  const [detailOpen, setDetailOpen] = useState(false);

  const sourceLabel =
    payload.source_channel_type === "dm"
      ? payload.source_channel_name || "Direct Message"
      : `#${payload.source_channel_name}`;
  const firstMsgId = payload.items[0]?.msg_id;
  const previewItems = payload.items.slice(0, 3);
  const overflow = payload.items.length - previewItems.length;

  function jumpToSource(msgId?: string) {
    const params = new URLSearchParams({ channel: payload.source_channel_id });
    if (msgId) params.set("msg", msgId);
    setDetailOpen(false);
    navigate(`/chat?${params.toString()}`);
  }

  return (
    <div className="space-y-2">
      <div className="flex flex-wrap items-center gap-2">
        <ActionTargetChip
          icon={Forward}
          actionLabel={`Forwarded from ${sourceLabel}`}
          onClick={() => jumpToSource(firstMsgId)}
        >
          {sourceLabel}
        </ActionTargetChip>
        <span className="text-minimal text-content-muted">
          {payload.items.length} message{payload.items.length === 1 ? "" : "s"}
        </span>
      </div>

      <div className="rounded-sm border-l-2 border-control bg-panel/60 px-3 py-2 space-y-2">
        <ItemList presentationLevel="minimal" controlSize="compact">
          {previewItems.map((item) => (
            <OperationsItem
              key={item.msg_id}
              title={`${item.sender_name}: ${summarizeLine(item.content)}`}
              onClick={() => setDetailOpen(true)}
            />
          ))}
        </ItemList>
        {overflow > 0 && (
          <div className="text-minimal text-content-muted">
            +{overflow} more message{overflow === 1 ? "" : "s"}
          </div>
        )}
        <div className="pt-1 flex items-center gap-2">
          <Button
            action="expand"
            content="iconText"
            controlWidth="content"
            controlSize="compact"
            variant="ghost"
            label="View details"
            onClick={() => setDetailOpen(true)}
          >
            <Maximize2 aria-hidden="true" />
          </Button>
          <Button
            action="open"
            content="iconText"
            controlWidth="content"
            controlSize="compact"
            variant="ghost"
            label="Jump to source"
            onClick={() => jumpToSource(firstMsgId)}
          >
            <ArrowUpRight aria-hidden="true" />
          </Button>
        </div>
      </div>

      {detailOpen && (
        <Dialog
          title={`Forwarded from ${sourceLabel}`}
          onClose={() => setDetailOpen(false)}
        >
          <ItemList presentationLevel="medium" controlSize="regular">
            {payload.items.map((item) => (
              <OperationsItem
                key={item.msg_id}
                leading={
                  <Avatar
                    name={item.sender_name}
                    src={item.avatar_url ?? null}
                    id={item.sender_id}
                    size="small"
                  />
                }
                title={item.sender_name}
                subtitle={fmtShortTime(item.created_at) || undefined}
                preview={
                  <div className="text-compact text-content-primary">
                    <MarkdownRenderer content={item.content || "(empty message)"} />
                  </div>
                }
                metadata={
                  <IconButton
                    label="Jump to original message"
                    controlSize="compact"
                    onClick={() => jumpToSource(item.msg_id)}
                  >
                    <ArrowUpRight className="size-3.5" />
                  </IconButton>
                }
              />
            ))}
          </ItemList>
        </Dialog>
      )}
    </div>
  );
}
