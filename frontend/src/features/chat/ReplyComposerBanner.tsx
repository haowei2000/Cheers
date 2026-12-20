/** @file Composer banner that identifies the message currently being replied to. */

import { Reply } from "@/components/icons/actions/action-icons";
import { ActionTargetChip } from "@/components/ui/action-target-chip";
import type { Message } from "@/types";
import { replyPreviewOf } from "./replyPreview";

/** Show a compact single-row reply chip: Reply icon + message snippet. */
export function ReplyComposerBanner({
  message,
  senderName,
  quote,
  onCancel,
}: {
  message: Message;
  senderName?: string;
  quote?: string;
  onCancel: () => void;
}) {
  const preview = replyPreviewOf(message, senderName);
  const snippet = quote?.trim() || preview.excerpt;

  return (
    <div
      role="status"
      aria-label={`Replying to ${preview.sender}`}
      className="flex min-w-0 items-center border-b border-control/80 px-3 py-2"
    >
      <ActionTargetChip
        icon={Reply}
        actionLabel={`Replying to ${preview.sender}`}
        tone="neutral"
        onRemove={onCancel}
        removeLabel="Cancel reply"
      >
        <span className="truncate">{snippet}</span>
      </ActionTargetChip>
    </div>
  );
}
