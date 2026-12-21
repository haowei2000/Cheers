import { HelpLabel } from "@/components/ui/help-text";
import { Button as UiButton } from "@/components/ui/button";
import { AddContextIcon } from "@/components/icons";
import { IconButton } from "@/components/ui/icon-button";
import { useRef, useState } from "react";
import {
  Check,
  X,
  ListChecks,
  FileText,
  MessageSquare,
  MessageSquareText,
  Activity,
  Boxes,
  DollarSign,
  CornerDownRight,
  ArrowUpRight,
  PanelRight,
  FolderTree,
  type LucideIcon,
} from "@/components/icons/actions/action-icons";
import { PopoverPanel, usePopoverDismiss } from "@/components/ui/popover";
import { ItemChip } from "@/components/ui/item";
import { controlHeightClasses } from "@/components/ui/control-size";
import { MenuOption } from "@/components/ui/menu-option";
import { OverflowText } from "@/components/ui/overflow-text";
import { Tip } from "@/components/ui/tip";
import {
  contextItemLocator,
  messageContextItem,
  useContextPickStore,
  usePendingContext,
  useContextSuggestions,
  type ContextItem,
  type ReplyTargetLike,
  type FileRef,
} from "./contextPick";
import {
  ADD_CONTEXT_MENU,
  ADD_CONTEXT_MENU_TITLE,
  ADDED_TO_CONTEXT_TITLE,
} from "./contextLabels";

// Composer "add context" bar (docs/design/RESOURCE_CONTEXT.md, F1): renders the
// pending resource picks as removable chips and an "add context" menu. In-panel
// "attach" affordances (Viewboard / Workbench) push to the same store.

const KIND_ICON: Record<ContextItem["kind"], LucideIcon> = {
  plan: ListChecks,
  file: FileText,
  message: MessageSquare,
  activity: Activity,
  sessions: Boxes,
  cost: DollarSign,
  annotation: MessageSquareText,
};

function iconFor(kind: string): LucideIcon {
  return KIND_ICON[kind as ContextItem["kind"]] ?? FileText;
}

function ContextItemPreview({ item }: { item: ContextItem }) {
  const locator = contextItemLocator(item);
  const note = typeof item.params.note === "string" ? item.params.note : undefined;
  const path = typeof item.params.path === "string" ? item.params.path : undefined;

  if (item.kind === "annotation" && note) {
    return (
      <div className="max-w-64 space-y-1 text-left">
        <div className="font-utility text-compact font-semibold">{item.label}</div>
        <p className="whitespace-pre-wrap wrap-break-word font-reading text-compact opacity-90">
          {note}
        </p>
        {locator && <div className="truncate font-code text-minimal opacity-70">{locator}</div>}
      </div>
    );
  }

  return (
    <div className="max-w-72 space-y-1 text-left">
      <div className="font-utility text-compact font-semibold">{item.label}</div>
      {path && <div className="truncate font-code text-minimal opacity-80">{path}</div>}
      {locator && <div className="truncate font-code text-minimal opacity-70">{locator}</div>}
    </div>
  );
}

function ContextItemLabel({ item }: { item: ContextItem }) {
  const locator = contextItemLocator(item);
  const hasPreview = Boolean(locator || typeof item.params.note === "string" || typeof item.params.path === "string");
  if (!hasPreview) {
    return <OverflowText fullText={item.label} touchDisclosure={false} />;
  }
  return (
    <Tip content={<ContextItemPreview item={item} />} label={item.label}>
      <span className="truncate">{item.label}</span>
    </Tip>
  );
}

/** Read-only chips for a message's attached context (rendered in MessageItem).
 *  Two origins: a human's manual pick renders as plain chips; a bot@bot handoff
 *  (origin="handoff") renders a labeled "↪ Received handoff" card so the automatic
 *  context hand-off is visible in chat, not just delivered to the agent. */
export function MessageContextChips({
  bundle,
  className,
}: {
  bundle:
    | { origin?: string; items?: Array<{ label: string; kind: string }> }
    | null
    | undefined;
  className?: string;
}) {
  const items = bundle?.items ?? [];
  if (!items.length) return null;
  const isHandoff = bundle?.origin === "handoff";
  const chips = items.map((it, i) => {
    const Icon = iconFor(it.kind);
    return (
      <ItemChip
        key={`${it.kind}:${it.label}:${i}`}
        leading={<Icon className="w-3.5 h-3.5" />}
        label={it.label}
        className="max-w-56"
      />
    );
  });
  if (isHandoff) {
    return (
      <div
        className={`flex items-center flex-wrap gap-2 rounded-sm bg-indigo-600/10 px-2 py-1 ${className ?? ""}`}
      >
        <span className="inline-flex items-center gap-1 text-compact font-medium text-accent-300">
          <CornerDownRight className="w-3.5 h-3.5" />
          Received handoff
        </span>
        {chips}
      </div>
    );
  }
  return (
    <div className={`flex items-center flex-wrap gap-2 ${className ?? ""}`}>
      {chips}
    </div>
  );
}

// Quick attaches = the CHANNEL-SCOPED reads that need no target to pick (one click,
// no browsing): plan, recent decisions, sessions, cost. The remaining context kinds
// need a specific target — a file (Workbench), a message (reply), or a remote-
// workspace file (RemoteWorkspace dialog) — so they attach from their own panels,
// not this menu. (Keep in sync with the readable channel verbs in the resource
// registry + the sanitize allowlist.)
const QUICK: ContextItem[] = [
  { id: "plan", verb: "channel.plan.read", params: {}, label: "Plan", kind: "plan" },
  {
    id: "activity",
    verb: "channel.activity.read",
    params: {},
    label: "Recent decisions",
    kind: "activity",
  },
  { id: "sessions", verb: "channel.sessions.read", params: {}, label: "Sessions", kind: "sessions" },
  { id: "cost", verb: "channel.usage.read", params: {}, label: "Cost", kind: "cost" },
];

/** Which surface a pending context item can be jumped back to — a workbench
 *  file (`fs.read`) opens the Workbench focused on it; a bot's workspace file
 *  (`workspace.read`) opens the Remote workspace dialog at that path. Anything
 *  else (channel reads: plan/activity/sessions/cost) has no file to jump to. */
export function jumpTargetOf(it: ContextItem): "workbench" | "workspace" | null {
  if (["fs.read", "channel.artifacts.read", "channel.files.read"].includes(it.verb)) return "workbench";
  if (it.verb === "workspace.read") return "workspace";
  return null;
}

/** In-panel "attach this to my next message" button (Viewboard / Workbench /
 *  a message). Pushes one item to the channel's pending context; shows a check
 *  once added. `disabled` (e.g. an already-pinned file) blocks the attach. */
export function AttachContextButton({
  channelId,
  item,
  title,
  disabled,
  disabledTitle,
  className,
}: {
  channelId: string;
  item: ContextItem;
  title: string;
  disabled?: boolean;
  disabledTitle?: string;
  className?: string;
}) {
  const add = useContextPickStore((s) => s.add);
  const added = useContextPickStore((s) =>
    (s.byChannel[channelId] ?? []).some((i) => i.id === item.id)
  );
  return (
    <UiButton variant="ghost"
      type="button"
      content="icon"
      controlSize="compact"
      disabled={disabled || added}
      onClick={() => add(channelId, item)}
      title={disabled ? disabledTitle ?? "Unavailable" : added ? ADDED_TO_CONTEXT_TITLE : title}
      className={
 className ??
 "rounded-sm text-content-primary hover:text-accent-300 disabled:opacity-50 disabled:hover:text-content-primary"}
    >
      {added ? <Check className="w-3.5 h-3.5 text-success-400" /> : <AddContextIcon className="w-3.5 h-3.5" />}
    </UiButton>
  );
}

/** Picks to list as chips: everything except the reply target, which the reply
 *  banner already shows. It stays attached and is sent with the reply. */
export function withoutReplyTarget(items: ContextItem[], replyTo?: ReplyTargetLike | null): ContextItem[] {
  const replyItemId = replyTo ? messageContextItem(replyTo)?.id : undefined;
  return replyItemId ? items.filter((item) => item.id !== replyItemId) : items;
}

export function ContextPickBar({
  channelId,
  replyTo,
  draftText,
  files,
  onJumpToSource,
}: {
  channelId: string;
  replyTo?: ReplyTargetLike | null;
  draftText?: string;
  files?: FileRef[];
  /** Jump to a pending item's source (Workbench file / workspace file). */
  onJumpToSource?: (item: ContextItem) => void;
}) {
  // The reply banner already shows the replied-to message, so it is never
  // offered as a suggestion and its pick is not listed again as a chip.
  const items = withoutReplyTarget(usePendingContext(channelId), replyTo);
  const suggestions = useContextSuggestions(channelId, { draftText, files });
  const add = useContextPickStore((s) => s.add);
  const remove = useContextPickStore((s) => s.remove);
  const removePick = (id: string) => {
    remove(channelId, id);
    window.dispatchEvent(new CustomEvent("cheers:context-pick-removed", { detail: { channelId, id } }));
  };
  const dismissSuggestion = useContextPickStore((s) => s.dismissSuggestion);

  if (!items.length && !suggestions.length) return null;

  return (
    <div className="flex min-h-9 min-w-0 items-center gap-1 overflow-x-auto pb-1 no-scrollbar">
      {/* Suggested context (F3): one-click to add, one-click to dismiss; never
          auto-committed. Rendered as dashed "ghost" chips, distinct from picks. */}
      {suggestions.map((sg) => {
        const Icon = KIND_ICON[sg.kind];
        return (
          <ItemChip
            key={`sg:${sg.id}`}
            label={<OverflowText fullText={sg.label} touchDisclosure={false} />}
            leading={<Icon className="w-3.5 h-3.5" />}
            controlSize="regular"
            presentationLevel="medium"
            className={`shrink-0 rounded-sm bg-control/30 text-content-muted ${controlHeightClasses.regular}`}
            actions={
              <>
                <IconButton
                  onClick={() => add(channelId, sg)}
                  label={`Add suggested context ${sg.label}`}
                  title="Add suggestion"
                  controlSize="compact"
                  className="hover:text-accent-300"
                >
                  <AddContextIcon className="w-3.5 h-3.5" />
                </IconButton>
                <IconButton
                  onClick={() => dismissSuggestion(channelId, sg.id)}
                  label={`Dismiss suggestion ${sg.label}`}
                  title="Dismiss suggestion"
                  controlSize="compact"
                  className="text-content-primary hover:bg-control hover:text-content-strong"
                >
                  <X className="w-3.5 h-3.5" />
                </IconButton>
              </>
            }
          />
        );
      })}

      {items.map((it) => {
        const Icon = KIND_ICON[it.kind];
        const jumpTo = onJumpToSource && jumpTargetOf(it);
        return (
          <ItemChip
            key={it.id}
            label={<ContextItemLabel item={it} />}
            leading={<Icon className="h-4 w-4 shrink-0 text-content-muted" />}
            presentationLevel="medium"
            controlSize="regular"
            className="rounded-sm bg-control/70 text-regular text-content-primary shadow-2xs transition-colors hover:bg-control/90"
            actions={
              <>
                {jumpTo && (
                  <IconButton
                    onClick={() => onJumpToSource(it)}
                    label={`Open ${it.label} in ${jumpTo === "workbench" ? "Artifacts" : "workspace"}`}
                    title={`Open in ${jumpTo === "workbench" ? "Artifacts" : "Remote workspace"}`}
                    controlSize="compact"
                    className="text-content-primary hover:bg-control hover:text-accent-300"
                  >
                    <ArrowUpRight className="h-3.5 w-3.5" />
                  </IconButton>
                )}
                <IconButton
                  onClick={() => removePick(it.id)}
                  label={`Remove ${it.label}`}
                  title="Remove"
                  controlSize="compact"
                  className="text-content-primary hover:bg-control hover:text-content-strong"
                >
                  <X className="h-3.5 w-3.5" />
                </IconButton>
              </>
            }
          />
        );
      })}
    </div>
  );
}

/** Composer-toolbar entry for picking new context. Pending and suggested items
 *  render separately above the editor through ContextPickBar. */
export function ContextPickerButton({
  channelId,
  onBrowseWorkbench,
  onBrowseWorkspace,
}: {
  channelId: string;
  /** Open the Workbench drawer so the user can pick a file to attach. */
  onBrowseWorkbench?: () => void;
  /** Open the Remote workspace dialog so the user can pick a workspace file. */
  onBrowseWorkspace?: () => void;
}) {
  const items = usePendingContext(channelId);
  const add = useContextPickStore((s) => s.add);
  const [open, setOpen] = useState(false);
  const rootRef = useRef<HTMLDivElement>(null);
  usePopoverDismiss(open, () => setOpen(false), rootRef);

  return (
    <div ref={rootRef} className="relative inline-flex shrink-0">
      <UiButton
        action="addContext"
        content="icon"
        variant="ghost"
        type="button"
        aria-label={ADD_CONTEXT_MENU}
        aria-haspopup="menu"
        aria-expanded={open}
        onClick={() => setOpen((v) => !v)}
        title={ADD_CONTEXT_MENU_TITLE}
        controlSize="regular"
      >
        <AddContextIcon className="h-4 w-4" />
      </UiButton>
      {open && (
        <PopoverPanel placement="up" align="start" className="w-56 p-1">
          <p className="px-2 py-1 text-minimal uppercase tracking-label text-content-muted">
            <HelpLabel help="Or attach a message from its reply action.">Add to context</HelpLabel>
          </p>
          {QUICK.map((q) => {
            const Icon = KIND_ICON[q.kind];
            const already = items.some((i) => i.id === q.id);
            return (
              <MenuOption
                key={q.id}
                disabled={already}
                onClick={() => {
                  add(channelId, q);
                  setOpen(false);
                }}
                controlSize="regular"
                label={q.label}
                leading={<Icon className="w-3.5 h-3.5 text-content-muted" />}
                trailing={already ? <Check className="h-3.5 w-3.5" /> : undefined}
              />
            );
          })}
          {(onBrowseWorkbench || onBrowseWorkspace) && (
            <>
              <p className="px-2 pt-2 pb-1 text-minimal uppercase tracking-label text-content-muted border-t border-zinc-800 mt-1">
                Browse &amp; attach
              </p>
              {onBrowseWorkbench && (
                <MenuOption
                  onClick={() => {
                    setOpen(false);
                    onBrowseWorkbench();
                  }}
                  title="Open Artifacts to pick an item for context"
                  controlSize="regular"
                  label="Artifacts"
                  leading={<PanelRight className="w-3.5 h-3.5 text-content-muted" />}
                  trailing={<ArrowUpRight className="w-3.5 h-3.5 text-content-muted" />}
                />
              )}
              {onBrowseWorkspace && (
                <MenuOption
                  onClick={() => {
                    setOpen(false);
                    onBrowseWorkspace();
                  }}
                  title="Open the Remote workspace to pick a file to attach"
                  controlSize="regular"
                  label="Workspace files"
                  leading={<FolderTree className="w-3.5 h-3.5 text-content-muted" />}
                  trailing={<ArrowUpRight className="w-3.5 h-3.5 text-content-muted" />}
                />
              )}
            </>
          )}

        </PopoverPanel>
      )}
    </div>
  );
}
