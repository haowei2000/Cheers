import { useState, type ReactNode } from "react";
import { ArrowUpRight, Forward } from "@/components/icons/actions/action-icons";
import { ActionTargetChip } from "./action-target-chip";
import { Avatar } from "./avatar";
import { Dialog } from "./dialog";
import { IconButton } from "./icon-button";
import { ItemList, OperationsItem } from "./item";

export interface CorrespondenceQuoteItem {
  id: string;
  senderId?: string;
  senderName: string;
  avatarUrl?: string | null;
  excerpt: string;
  body?: string;
  timestamp?: string;
}

export interface CorrespondenceQuoteProps {
  /** Human-readable source label, e.g. "#test" or "Direct Message". */
  sourceLabel: string;
  /** Optional jump handler for the source chip itself. */
  onJumpSource?: () => void;
  /** Optional jump handler for an individual quoted item inside the detail dialog. */
  onJumpItem?: (item: CorrespondenceQuoteItem) => void;
  /** Quoted/forwarded messages in display order. */
  items: CorrespondenceQuoteItem[];
  /** Maximum number of excerpt lines shown inline before "+N more". */
  previewLimit?: number;
  /** Optional rich renderer for full item bodies inside the detail dialog. */
  renderBody?: (item: CorrespondenceQuoteItem) => ReactNode;
}

/**
 * Editorial Correspondence quote/forward pattern:
 * - Clean `rounded-sm` subtle surface with ItemList dividers (no Markdown `border-l-2` bar)
 * - Utility sans for source/sender metadata, reading serif for message excerpts
 * - Clicking any row opens the full detail Dialog; no redundant bottom button bar
 */
export function CorrespondenceQuote({
  sourceLabel,
  onJumpSource,
  onJumpItem,
  items,
  previewLimit = 3,
  renderBody,
}: CorrespondenceQuoteProps) {
  const [detailOpen, setDetailOpen] = useState(false);

  const previewItems = items.slice(0, previewLimit);
  const overflow = items.length - previewItems.length;

  return (
    <div className="space-y-2">
      <div className="flex flex-wrap items-center gap-2">
        <ActionTargetChip
          icon={Forward}
          actionLabel={onJumpSource ? `Jump to ${sourceLabel}` : `Forwarded from ${sourceLabel}`}
          onClick={() => (onJumpSource ? onJumpSource() : setDetailOpen(true))}
        >
          {sourceLabel}
        </ActionTargetChip>
        <span className="font-utility text-minimal text-content-muted">
          {items.length} message{items.length === 1 ? "" : "s"}
        </span>
      </div>

      <div className="rounded-sm bg-panel/40 px-2 py-1">
        <ItemList presentationLevel="minimal" controlSize="compact">
          {previewItems.map((item) => (
            <OperationsItem
              key={item.id}
              leading={
                <Avatar
                  name={item.senderName}
                  src={item.avatarUrl ?? null}
                  id={item.senderId || item.id}
                  size="small"
                />
              }
              title={
                <span>
                  <span className="font-utility font-medium text-content-secondary">
                    {item.senderName}:{" "}
                  </span>
                  <span className="font-reading text-content-primary">
                    {item.excerpt}
                  </span>
                </span>
              }
              onClick={() => setDetailOpen(true)}
            />
          ))}
        </ItemList>
        {overflow > 0 && (
          <div className="px-2 pt-1 font-utility text-minimal text-content-muted">
            +{overflow} more message{overflow === 1 ? "" : "s"}
          </div>
        )}
      </div>

      {detailOpen && (
        <Dialog
          title={`Forwarded from ${sourceLabel}`}
          onClose={() => setDetailOpen(false)}
        >
          <ItemList presentationLevel="max" controlSize="regular">
            {items.map((item) => (
              <OperationsItem
                key={item.id}
                leading={
                  <Avatar
                    name={item.senderName}
                    src={item.avatarUrl ?? null}
                    id={item.senderId || item.id}
                    size="small"
                  />
                }
                title={item.senderName}
                subtitle={item.timestamp || undefined}
                preview={
                  <div className="font-reading text-compact text-content-primary">
                    {renderBody ? renderBody(item) : item.body || item.excerpt || "(empty message)"}
                  </div>
                }
                metadata={
                  onJumpItem ? (
                    <IconButton
                      label="Jump to original message"
                      controlSize="compact"
                      onClick={() => {
                        setDetailOpen(false);
                        onJumpItem(item);
                      }}
                    >
                      <ArrowUpRight className="size-3.5" />
                    </IconButton>
                  ) : undefined
                }
              />
            ))}
          </ItemList>
        </Dialog>
      )}
    </div>
  );
}
