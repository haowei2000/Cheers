import type { ReactNode } from "react";
import { X, type LucideIcon } from "@/components/icons/actions/action-icons";
import { cn } from "@/lib/cn";
import type { BadgeTone } from "./badge";
import { IconButton } from "./icon-button";

const toneClasses: Record<BadgeTone, string> = {
  neutral: "bg-control text-content-primary",
  accent: "bg-selected text-content-strong",
  success: "bg-emerald-950/60 text-success-300",
  warning: "bg-amber-950/60 text-warning-300",
  danger: "bg-red-950/60 text-danger-300",
  info: "bg-sky-950/60 text-info-300",
  mention: "bg-accent-400/15 text-accent-300",
};

const interactiveToneClasses: Record<BadgeTone, string> = {
  neutral: "hover:bg-control-hover active:bg-control-active",
  accent: "hover:bg-selected-hover active:bg-selected-active",
  success: "hover:bg-emerald-950/80 active:bg-emerald-950",
  warning: "hover:bg-amber-950/80 active:bg-amber-950",
  danger: "hover:bg-red-950/80 active:bg-red-950",
  info: "hover:bg-sky-950/80 active:bg-sky-950",
  mention: "hover:bg-accent-400/25 active:bg-accent-400/35",
};

export interface ActionTargetChipProps {
  /** Action icon representing the verb (e.g. Reply, TextQuote, ArrowRight, AtSign). */
  icon: LucideIcon;
  /** Accessible description of the action + target pair (e.g. "Replying to Alice"). */
  actionLabel: string;
  /** Optional leading visual for the target (Avatar or small icon). */
  targetLeading?: ReactNode;
  /** Target label text. */
  children: ReactNode;
  /** Semantic tone aligned with BadgeTone. */
  tone?: BadgeTone;
  /** Optional click handler for the action/target chip itself. */
  onClick?: (anchor: HTMLElement) => void;
  /** Optional dismiss/remove action rendered on the trailing edge. */
  onRemove?: () => void;
  removeLabel?: string;
  className?: string;
}

/**
 * Compact chip pairing an action icon with a target (text, icon, or avatar).
 * Lives in the Components layer of the UI Pyramid between non-interactive Badge
 * and composite Pattern banners/rows.
 */
export function ActionTargetChip({
  icon: Icon,
  actionLabel,
  targetLeading,
  children,
  tone = "neutral",
  onClick,
  onRemove,
  removeLabel = "Remove",
  className,
}: ActionTargetChipProps) {
  const interactive = Boolean(onClick);
  const content = (
    <>
      <Icon className="h-3.5 w-3.5 shrink-0 opacity-80" aria-hidden="true" />
      {targetLeading && <span className="flex shrink-0 items-center">{targetLeading}</span>}
      <span className="min-w-0 truncate font-utility text-compact font-medium">{children}</span>
    </>
  );

  return (
    <span
      data-action-target-chip=""
      data-tone={tone}
      className={cn(
        "inline-flex max-w-full items-center gap-1 rounded-sm px-2 py-1 align-middle transition-colors",
        toneClasses[tone],
        onRemove && "pe-1",
        className,
      )}
    >
      {interactive ? (
        <span
          role="button"
          tabIndex={0}
          aria-label={actionLabel}
          onClick={(event) => {
            event.stopPropagation();
            onClick?.(event.currentTarget);
          }}
          onKeyDown={(event) => {
            if (event.key === "Enter" || event.key === " ") {
              event.preventDefault();
              event.stopPropagation();
              onClick?.(event.currentTarget);
            }
          }}
          className={cn(
            "inline-flex min-w-0 flex-1 cursor-pointer items-center gap-1 rounded-sm transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent-400",
            interactiveToneClasses[tone],
          )}
        >
          {content}
        </span>
      ) : (
        <span aria-label={actionLabel} className="inline-flex min-w-0 flex-1 items-center gap-1">
          {content}
        </span>
      )}
      {onRemove && (
        <IconButton
          label={removeLabel}
          title={removeLabel}
          controlSize="compact"
          onClick={(event) => {
            event.stopPropagation();
            onRemove();
          }}
          className="shrink-0 opacity-70 transition-opacity hover:opacity-100"
        >
          <X className="h-3.5 w-3.5" aria-hidden="true" />
        </IconButton>
      )}
    </span>
  );
}
