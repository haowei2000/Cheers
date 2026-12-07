/** @file Floating inspector for the durable metadata attached to a chat message. */

import { useEffect, type RefObject } from "react";
import { createPortal } from "react-dom";
import { ListTree } from "@/components/icons/actions/action-icons";
import { SectionHead } from "@/components/ui/field";
import { FloatPage } from "@/components/ui/float-page";
import type { Message } from "@/types";
import { BotTracePanel } from "./BotTracePanel";
import { MessageContextChips } from "./context/ContextPickBar";
import type { MessageDetailsMeta } from "./messageDetails";

interface MessageRecordInspectorProps {
  message: Message;
  channelId?: string;
  currentUserId?: string;
  pendingApprovals?: Message[];
  focusRequestId?: string | null;
  focusEventId?: string | null;
  meta: MessageDetailsMeta;
  triggerRef: RefObject<HTMLElement | null>;
  onClose: () => void;
}

const FILE_TOKEN_RE = /<#file:[^>]+>/g;

/**
 * A message's secondary record rendered inside the unified `FloatPage` shell.
 * Restores focus to the triggering element when closed.
 */
export function MessageRecordInspector({
  message,
  channelId,
  currentUserId,
  pendingApprovals,
  focusRequestId,
  focusEventId,
  meta,
  triggerRef,
  onClose,
}: MessageRecordInspectorProps) {
  useEffect(() => {
    const returnFocusTo = triggerRef.current;
    return () => {
      if (returnFocusTo?.isConnected) returnFocusTo.focus();
    };
  }, [triggerRef]);

  const sender = message.sender_name || (message.sender_type === "bot" ? "Bot" : "Member");
  const cleanContent = (message.content ?? "").replace(FILE_TOKEN_RE, "").trim();
  const messageText =
    cleanContent ||
    (message.files?.length ? message.files[0].original_filename || "Attachment" : "") ||
    sender;

  const panel = (
    <FloatPage
      title={messageText}
      icon={ListTree}
      onClose={onClose}
      storageKey="cheers.message-record"
      autoFit
      className="w-[min(92vw,34rem)]"
    >
      <div className="divide-y divide-control/70">
        {meta.contextCount > 0 && (
          <section className="pb-5 first:pt-0" aria-label="References">
            <div className="mb-3 flex items-baseline justify-between gap-3">
              <SectionHead>References</SectionHead>
              <span className="text-minimal tabular-nums text-content-muted">
                {String(meta.contextCount).padStart(2, "0")}
              </span>
            </div>
            <MessageContextChips bundle={message.context_bundle} className="gap-2" />
          </section>
        )}

        {meta.hasTrace && channelId && (
          <section className="pt-5 first:pt-0" aria-label="Agent record">
            <div className="mb-2 flex items-center justify-between gap-3">
              <SectionHead icon={ListTree}>Agent record</SectionHead>
              <span className="text-minimal tabular-nums text-content-muted">
                {String(meta.traceCount).padStart(2, "0")}
              </span>
            </div>
            <BotTracePanel
              channelId={channelId}
              msgId={message.msg_id}
              liveEvents={message._trace_events}
              pendingApprovals={pendingApprovals}
              currentUserId={currentUserId}
              streaming={Boolean(message._streaming || message.is_partial)}
              focusRequestId={focusRequestId}
              focusEventId={focusEventId}
              expanded
              showToggle={false}
              view="record"
            />
          </section>
        )}
      </div>
    </FloatPage>
  );

  if (typeof document === "undefined") {
    return panel;
  }

  return createPortal(panel, document.body);
}
