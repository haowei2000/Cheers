import { HelpLabel } from "./help-text";
import { useNearbyContentActions } from "./content-action-scope";
import { ButtonGroup } from "./button-group";
import { ChevronDown, ChevronRight } from "@/components/icons/actions/action-icons";
import { Children, useId, useRef, useState } from "react";
import type { ButtonHTMLAttributes, ComponentType, HTMLAttributes, MouseEventHandler, ReactNode } from "react";
import { ControlTrigger } from "./control-trigger";
import { cn } from "@/lib/cn";
import { selectedClasses, verticalTabSelectedClasses } from "./selection";
import {
  PresentationProvider,
  usePresentationLevel,
  type PresentationLevel,
} from "@/components/ui/presentation";
import {
  ControlSizeProvider,
  controlMinHeightClasses,
  controlTextClasses,
  useControlSize,
  type ControlSize,
} from "@/components/ui/control-size";

export type ItemKind =
  | "identity"
  | "navigation"
  | "conversation"
  | "context"
  | "operations"
  | "workbench"
  | "feedback";

interface ItemRowBaseProps
  extends Omit<ButtonHTMLAttributes<HTMLButtonElement>, "title" | "onClick" | "onDoubleClick"> {
  onDoubleClick?: MouseEventHandler<HTMLElement>;
  kind: ItemKind;
  title: ReactNode;
  leading?: ReactNode;
  subtitle?: ReactNode;
  metadata?: ReactNode;
  preview?: ReactNode;
  criticalStatus?: ReactNode;
  status?: ReactNode;
  trailing?: ReactNode;
  /** Interactive controls for a composite row. Composite rows cannot also be full-row buttons. */
  actions?: ReactNode;
  presentationLevel?: PresentationLevel;
  controlSize?: ControlSize;
  selected?: boolean;
  /** Use presentation only when an ItemGroup owns the surrounding listitem role. */
  containerRole?: "listitem" | "presentation";
}

export type ItemRowProps = ItemRowBaseProps & {
  /** Full-row activation. When actions are present, the row becomes a keyboard-accessible composite container. */
  onClick?: ButtonHTMLAttributes<HTMLButtonElement>["onClick"];
};

/**
 * Canonical anatomy for semantic list items across navigation, identity,
 * conversation, operations, and workbench surfaces.
 */
export function ItemRow({
  kind,
  title,
  leading,
  subtitle,
  metadata,
  preview,
  criticalStatus,
  status,
  trailing,
  actions,
  presentationLevel,
  controlSize,
  selected,
  containerRole = "listitem",
  className,
  onClick,
  onDoubleClick,
  disabled,
  ...buttonProps
}: ItemRowProps) {
  const level = usePresentationLevel(presentationLevel);
  const size = useControlSize(controlSize);
  const subtitleId = useId();
  const describeSubtitle = level === "medium" && typeof subtitle === "string" && Boolean(subtitle);
  const describedBy = [buttonProps["aria-describedby"], describeSubtitle ? subtitleId : undefined].filter(Boolean).join(" ") || undefined;
  const rowContent = (
    <>
      {leading && <span className="flex shrink-0 items-center">{leading}</span>}
      <span className="min-w-0 flex-1 text-left">
        <span className="flex min-w-0 items-center gap-2">
          <span
            className={cn(
              "truncate font-utility font-medium tracking-normal text-current",
              controlTextClasses[size]
            )}
          >
            {title}
          </span>
          {criticalStatus}
          {level !== "minimal" && status && (
            <span className={cn("shrink-0", kind === "operations" ? "text-compact text-content-secondary" : "text-compact text-content-muted")}>
              {status}
            </span>
          )}
        </span>
        {level === "max" && subtitle && (
          <span className="mt-1 block truncate text-caption">{subtitle}</span>
        )}
        {describeSubtitle && <span id={subtitleId} className="sr-only" aria-hidden="true">{subtitle}</span>}
        {level === "max" && metadata && (
          <span className="mt-1 block truncate text-caption">{metadata}</span>
        )}
        {level === "max" && preview && (
          <span className="mt-1 block line-clamp-2 text-message">
            {preview}
          </span>
        )}
      </span>
      {trailing && <span className="ml-auto flex shrink-0 items-center">{trailing}</span>}
    </>
  );
  const actionControls = actions && (
    <span
      className="ml-auto flex shrink-0 items-center gap-1 [&>button]:transition-colors [&>button]:duration-100 [&>button:hover]:bg-control-hover [&>button:hover]:text-content-strong [&>button:active]:bg-control-active [&>button:focus-visible]:ring-2 [&>button:focus-visible]:ring-zinc-700/60 dark:[&>button:focus-visible]:ring-zinc-300/60"
      data-item-actions=""
    >
      {actions}
    </span>
  );
  const classes = cn(
    "group/item flex w-full min-w-0 items-center gap-2 rounded-sm px-2 text-left transition-colors duration-150",
    controlMinHeightClasses[size],
    size === "compact" ? "py-1" : size === "regular" ? "py-1" : "py-2",
    selected
      ? verticalTabSelectedClasses
      : onClick
        ? "bg-transparent text-content-primary hover:bg-control-hover hover:text-content-strong active:bg-control-active"
        : "bg-transparent text-content-primary",
    disabled && "pointer-events-none opacity-50",
    className
  );

  if (onClick && !actions) {
    return (
      <button
        type="button"
        data-item-kind={kind}
        data-presentation-level={level}
        data-control-size={size}
        aria-current={kind === "navigation" && selected ? "page" : undefined}
        aria-pressed={kind !== "navigation" && selected ? true : undefined}
        className={cn(
          classes,
          "focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-zinc-700/60 dark:focus-visible:ring-zinc-300/60"
        )}
        onClick={onClick}
        onDoubleClick={onDoubleClick}
        disabled={disabled}
        {...buttonProps}
        aria-describedby={describedBy}
      >
        {rowContent}
      </button>
    );
  }

  if (onClick && actions) {
    return (
      <div
        role={containerRole}
        data-item-kind={kind}
        data-presentation-level={level}
        data-control-size={size}
        className={classes}
      >
        <ControlTrigger
          type="button"
          controlSize={size}
          controlWidth="fill"
          surface="transparent"
          className="min-w-0 flex-1 text-left focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-inset focus-visible:ring-zinc-700/60 dark:focus-visible:ring-zinc-300/60"
          onClick={onClick}
          onDoubleClick={onDoubleClick}
          disabled={disabled}
          {...buttonProps}
          aria-current={kind === "navigation" && selected ? "page" : undefined}
          aria-pressed={kind !== "navigation" && selected ? true : undefined}
          aria-describedby={describedBy}
          aria-label={buttonProps["aria-label"]}
        >
          {rowContent}
        </ControlTrigger>
        {actionControls}
      </div>
    );
  }

  return (
    <div
      role={containerRole}
      data-item-kind={kind}
      data-presentation-level={level}
      data-control-size={size}
      className={classes}
      aria-label={buttonProps["aria-label"]}
      aria-describedby={describedBy}
      onDoubleClick={onDoubleClick}
    >
      {rowContent}
      {actionControls}
    </div>
  );
}

type DistributiveOmit<T, K extends PropertyKey> = T extends unknown ? Omit<T, K> : never;
export type SemanticItemProps = DistributiveOmit<ItemRowProps, "kind">;

export function EntityItem(props: SemanticItemProps) {
  return <ItemRow kind="identity" {...props} />;
}

export function NavigationItem(props: SemanticItemProps) {
  return <ItemRow kind="navigation" {...props} />;
}

export function OperationsItem(props: SemanticItemProps) {
  return <ItemRow kind="operations" {...props} />;
}

export function WorkbenchItem(props: SemanticItemProps) {
  return <ItemRow kind="workbench" {...props} />;
}

interface ItemListProps extends HTMLAttributes<HTMLDivElement> {
  /** Information anatomy inherited by every semantic item in this list. */
  presentationLevel?: PresentationLevel;
  /** Physical rhythm inherited by every semantic item in this list. */
  controlSize?: ControlSize;
  /** Maximum items shown before rendering a "Show N more" toggle. */
  maxItems?: number;
}

export function ItemList({
  className,
  presentationLevel,
  controlSize,
  maxItems,
  children,
  ...props
}: ItemListProps) {
  const level = usePresentationLevel(presentationLevel);
  const size = useControlSize(controlSize);
  const [showAll, setShowAll] = useState(false);
  const footerRef = useRef<HTMLButtonElement>(null);

  const items = maxItems !== undefined && maxItems > 0 ? Children.toArray(children) : null;
  const hasOverflow = items !== null && items.length > maxItems!;
  const renderedChildren = hasOverflow && !showAll ? items.slice(0, maxItems) : children;

  function toggleShowAll() {
    const next = !showAll;
    setShowAll(next);
    if (next) {
      window.requestAnimationFrame(() => {
        footerRef.current?.scrollIntoView?.({ block: "nearest", behavior: "smooth" });
      });
    }
  }

  return (
    <PresentationProvider level={level} responsive={false}>
      <ControlSizeProvider size={size}>
        <div
          role="list"
          data-presentation-level={level}
          data-control-size={size}
          className={cn("min-w-0", className)}
          {...props}
        >
          {renderedChildren}
        </div>
        {hasOverflow && (
          <ControlTrigger
            ref={footerRef}
            type="button"
            controlWidth="content"
            controlSize="compact"
            aria-expanded={showAll}
            onClick={toggleShowAll}
            className="mt-1 gap-2 px-2 text-compact text-content-muted hover:text-content-primary"
          >
            {showAll ? (
              <ChevronDown className="h-3.5 w-3.5" aria-hidden="true" />
            ) : (
              <ChevronRight className="h-3.5 w-3.5" aria-hidden="true" />
            )}
            <span>{showAll ? "Show less" : `Show ${items.length - maxItems!} more`}</span>
          </ControlTrigger>
        )}
      </ControlSizeProvider>
    </PresentationProvider>
  );
}

/** One list position that owns a semantic summary row plus expandable detail. */
export function ItemGroup({ className, ...props }: HTMLAttributes<HTMLDivElement>) {
  return <div role="listitem" className={cn("min-w-0", className)} {...props} />;
}

export function ItemSection({
  label,
  icon: Icon,
  action,
  description,
  children,
  className,
  controlSize,
  headerControlSize = "compact",
  presentationLevel,
  maxItems,
}: {
  label: ReactNode;
  icon?: ComponentType<{ className?: string; "aria-hidden"?: boolean | "true" | "false" }>;
  action?: ReactNode;
  description?: ReactNode;
  children: ReactNode;
  className?: string;
  controlSize?: ControlSize;
  /** Section labels are typographic dividers, not list controls. */
  headerControlSize?: ControlSize;
  presentationLevel?: PresentationLevel;
  maxItems?: number;
}) {
  const nearbyActions = useNearbyContentActions();
  const size = useControlSize(controlSize);
  const level = usePresentationLevel(presentationLevel);
  return (
    <section
      data-presentation-level={level}
      data-control-size={size}
      className={cn("min-w-0 space-y-1", className)}
    >
      <header className={cn("flex items-center gap-2 px-1 text-section-label", controlMinHeightClasses[headerControlSize], nearbyActions && "flex-wrap")}>
        {Icon && <Icon className="h-3.5 w-3.5 shrink-0 text-content-muted" aria-hidden="true" />}
        <HelpLabel className={cn("min-w-0", !nearbyActions && "flex-1")} help={description}><span className="truncate">{label}</span></HelpLabel>
        {nearbyActions && action ? <ButtonGroup label="Section actions" controlSize={headerControlSize}>{action}</ButtonGroup> : action}
      </header>
      <ItemList presentationLevel={level} controlSize={size} maxItems={maxItems}>{children}</ItemList>
    </section>
  );
}

export function FileTreeItem({
  depth,
  title,
  leading,
  disclosure,
  actions,
  selected,
  onClick,
  expanded,
  controlSize,
}: {
  depth: number;
  title: ReactNode;
  leading?: ReactNode;
  disclosure?: ReactNode;
  actions?: ReactNode;
  selected?: boolean;
  onClick?: ButtonHTMLAttributes<HTMLButtonElement>["onClick"];
  expanded?: boolean;
  controlSize?: ControlSize;
}) {
  const size = useControlSize(controlSize);
  const content = <>{disclosure}{leading}<span className="min-w-0 flex-1 truncate">{title}</span></>;
  return (
    <div
      role="treeitem"
      data-control-size={size}
      aria-selected={selected || undefined}
      className={cn(
        "group/item flex min-w-0 items-center gap-1 rounded-sm pr-2 font-utility text-regular text-content-primary hover:bg-control hover:text-content-strong",
        controlMinHeightClasses[size],
        selected && selectedClasses("ring")
      )}
      style={{ paddingLeft: depth * 12 + 8 }}
    >
      {onClick ? (
        <button
          type="button"
          onClick={onClick}
          aria-expanded={expanded}
          aria-current={selected ? "true" : undefined}
          className={cn("flex min-w-0 flex-1 items-center gap-1 rounded-sm text-left focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-inset focus-visible:ring-indigo-500", controlMinHeightClasses[size])}
        >
          {content}
        </button>
      ) : content}
      {actions && <span className="flex items-center gap-1">{actions}</span>}
    </div>
  );
}

/** One line of a diff. Read-only text, not a control: it keeps the code's line
 *  rhythm instead of the 28/36/44px touch-target rows. */
export function DiffLineItem({
  marker,
  content,
  tone = "context",
  lineNumber,
}: {
  marker?: ReactNode;
  content: ReactNode;
  tone?: "add" | "remove" | "context";
  lineNumber?: ReactNode;
}) {
  return (
    <div
      role="listitem"
      data-diff-tone={tone}
      className={cn(
        "flex whitespace-pre px-2 font-code text-compact leading-regular",
        tone === "add" && "bg-emerald-950/30 text-success-200",
        tone === "remove" && "bg-rose-950/30 text-removed-200",
        tone === "context" && "text-content-muted"
      )}
    >
      {lineNumber && <span className="mr-2 w-10 select-none text-right text-content-muted">{lineNumber}</span>}
      {marker && <span className="mr-2 shrink-0 select-none">{marker}</span>}
      <span>{content}</span>
    </div>
  );
}

export function ItemChip({
  label,
  leading,
  criticalStatus,
  actions,
  presentationLevel,
  controlSize,
  className,
}: {
  label: ReactNode;
  leading?: ReactNode;
  criticalStatus?: ReactNode;
  actions?: ReactNode;
  presentationLevel?: PresentationLevel;
  controlSize?: ControlSize;
  className?: string;
}) {
  const level = usePresentationLevel(presentationLevel);
  const size = useControlSize(controlSize);
  return (
    <span
      data-item-kind="context"
      data-presentation-level={level}
      data-control-size={size}
      className={cn(
        "inline-flex min-w-0 items-center rounded-sm bg-transparent font-utility tracking-display text-content-muted",
        controlMinHeightClasses[size],
        level === "max" ? "gap-2 px-2 text-compact" : level === "medium" ? "gap-1 px-2 text-compact" : "gap-1 px-1 text-minimal",
        className
      )}
    >
      {leading}
      <span className={cn("truncate", level === "max" ? "max-w-64" : "max-w-48")}>
        {label}
      </span>
      {criticalStatus}
      {actions && (
        <span data-item-actions className="ml-auto inline-flex shrink-0 items-center gap-1">
          {actions}
        </span>
      )}
    </span>
  );
}
