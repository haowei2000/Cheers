import { createPortal } from "react-dom";
import { Plus, Search, X, ChevronRight } from "@/components/icons/actions/action-icons";
import { createContext, useContext, useEffect, useRef, useState, type ReactNode } from "react";
import type { AnnotationTarget, SavedAnnotation } from "@/api/annotations";
import { ActionButton } from "@/components/icons";
import { Button } from "@/components/ui/button";
import { CollectionManager } from "@/components/ui/collection-manager";
import { DropdownSelect } from "@/components/ui/dropdown-select";
import { FloatingPanel } from "@/components/ui/floating-panel";
import { EditorialIcon } from "@/components/icons";
import { ControlTrigger } from "@/components/ui/control-trigger";
import { IconButton } from "@/components/ui/icon-button";
import { SearchInput } from "@/components/ui/search-input";
import { EmptyState } from "@/components/ui/empty-state";
import { ItemGroup, WorkbenchItem } from "@/components/ui/item";
import { Textarea } from "@/components/ui/textarea";
import { Banner } from "@/components/ui/banner";
import { sameTarget, annotationFeedback, eventTarget } from "./model";
import { useChannelAnnotations } from "./useAnnotations";
import type { TraceEvent } from "@/types";

interface Selection {
  target?: AnnotationTarget;
  label?: string;
  reveal?: (item: SavedAnnotation) => void;
}
interface AnnotationContext {
  notes: SavedAnnotation[];
  activeTarget?: AnnotationTarget;
  revealed: SavedAnnotation | null;
  isOpen: boolean;
  open: (selection?: Selection) => void;
  close: () => void;
  toggle: () => void;
  panel: ReactNode;
}
const Context = createContext<AnnotationContext | null>(null);
export const useAnnotationSurface = () => useContext(Context);

export function AnnotationProvider({
  channelId,
  userId,
  canManage,
  canWrite = true,
  onReveal,
  onCompose,
  onOpenChange,
  externalHost = false,
  children,
}: {
  channelId: string;
  userId?: string;
  canManage?: boolean;
  canWrite?: boolean;
  onReveal: (item: SavedAnnotation) => void | Promise<void>;
  onCompose: (text: string, item: SavedAnnotation) => void;
  onOpenChange?: (open: boolean) => void;
  /** When true, the caller mounts `<AnnotationsWindow />` inside PanelWorkspace. */
  externalHost?: boolean;
  children: ReactNode;
}) {
  const store = useChannelAnnotations(channelId);
  const [selection, setSelection] = useState<Selection | null>(null);
  const [collapsed, setCollapsed] = useState(false);
  useEffect(() => {
    onOpenChange?.(Boolean(selection));
  }, [onOpenChange, selection]);
  const [query, setQuery] = useState("");
  const [searchOpen, setSearchOpen] = useState(false);
  const searchRef = useRef<HTMLInputElement>(null);
  useEffect(() => {
    if (searchOpen) searchRef.current?.focus();
  }, [searchOpen]);
  const [scope, setScope] = useState<"target" | "all" | "file" | "event">(
    "all",
  );
  const [mode, setMode] = useState<"browse" | "add" | "edit" | "delete">(
    "browse",
  );
  const [active, setActive] = useState<string | null>(null);
  const [draft, setDraft] = useState("");
  const [error, setError] = useState<string | null>(null);
  const [discard, setDiscard] = useState<"close" | "cancel" | null>(null);
  const [revealed, setRevealed] = useState<SavedAnnotation | null>(null);
  const open = (next: Selection = {}) => {
    if (selection && (mode === "add" || mode === "edit") && draft.trim()) {
      setError(
        "Save or cancel the current note before selecting another object.",
      );
      return;
    }
    setSelection(next);
    setScope(next.target ? "target" : "all");
    setQuery("");
    setMode("browse");
    setDraft("");
    setError(null);
    setActive(null);
  };
  const close = () => {
    if (store.pending) return;
    if ((mode === "add" || mode === "edit") && draft.trim()) {
      setDiscard("close");
      return;
    }
    setSelection(null);
  };
  const handle = async (operation: () => Promise<unknown>) => {
    setError(null);
    try {
      await operation();
      setMode("browse");
      setDraft("");
    } catch (e) {
      setError(
        e instanceof Error ? e.message : "Could not save annotation. Retry.",
      );
    }
  };
  const selected = store.notes.find((n) => n.id === active);
  const isUnsupported =
    (store.error as { status?: number } | null | undefined)?.status === 404;
  const editable = (item: SavedAnnotation) =>
    canWrite && (item.author_id === userId || Boolean(canManage));
  const beginAdd = () => {
    setDraft("");
    setMode("add");
    setActive(null);
  };
  const needle = query.toLowerCase();
  const visible = store.notes.filter(
    (n) =>
      (scope === "all" ||
        (scope === "target" &&
          selection?.target &&
          sameTarget(n.target, selection.target)) ||
        n.target.kind === scope) &&
      `${n.label} ${n.note} ${n.target.kind === "file" ? n.target.path : n.target.msg_id}`
        .toLowerCase()
        .includes(needle),
  );
  const editor = (item?: SavedAnnotation) => (
    <div className="space-y-2 p-3">
      <span id="annotation-note-label" className="block text-regular text-content-secondary">
        {item
          ? `Edit: ${item.label}`
          : `Note on ${selection?.label ?? "selected object"}`}
      </span>
      <Textarea
        id="annotation-note"
        aria-labelledby="annotation-note-label"
        value={draft}
        onChange={(e) => setDraft(e.target.value)}
        rows={4}
        disabled={store.pending}
        maxLength={16384}
        aria-label="Annotation note"
        controlSize="regular"
        onKeyDown={(e) => {
          if (
            e.key === "Enter" &&
            (e.metaKey || e.ctrlKey) &&
            !e.nativeEvent.isComposing
          ) {
            e.preventDefault();
            submit(item);
          }
        }}
      />
      <div className="flex justify-end gap-2">
        <ActionButton
          action="cancel"
          context="inlineEdit"
          accessibleLabel="Cancel annotation edit"
          disabled={store.pending}
          onClick={() => {
            if (draft.trim()) setDiscard("cancel");
            else setMode("browse");
          }}
        />
        <ActionButton
          action="save"
          context="inlineEdit"
          accessibleLabel="Save annotation"
          disabled={store.pending || !draft.trim()}
          onClick={() => submit(item)}
        />
      </div>
    </div>
  );
  const submit = (item?: SavedAnnotation) => {
    if (!draft.trim() || store.pending) return;
    if (item) void handle(() => store.edit({ item, note: draft }));
    else if (selection?.target)
      void handle(() =>
        store.add({
          target: selection.target!,
          label: selection.label ?? "Annotation",
          note: draft,
        }),
      );
  };
  const panel = selection ? (
    <FloatingPanel
      title="Annotations"
      onClose={close}
      storageKey="cheers.float.annotations"
      open={Boolean(selection)}
      collapsed={collapsed}
      onToggleCollapsed={() => setCollapsed((v) => !v)}
      spawnKind={externalHost ? "annotations" : undefined}
      viewport={!externalHost}
      defaultPosClassName="top-2 right-2"
      className={
        externalHost
          ? "w-[min(960px,calc(100vw-2rem))] h-[min(840px,88%)]"
          : "h-[min(40rem,calc(100dvh-10rem))] w-96 max-w-[calc(100vw-2rem)]"
      }
      chromeTitle={
        selected
          ? undefined
          : <>Annotations <span className="font-normal tabular-nums text-content-muted">{visible.length}</span></>
      }
            panelContext={selected ? (
              <div className="flex min-w-0 items-center gap-1">
                <ActionButton
                  action="back"
                  context="windowChrome"
                  controlSize="compact"
                  accessibleLabel="Back to annotations"
                  disabled={mode !== "browse" || store.pending}
                  onClick={() => setActive(null)}
                />
                <span className="min-w-0 truncate font-utility text-compact font-medium text-content-primary">
                  {selected.label}
                </span>
              </div>
            ) : searchOpen ? (
              <SearchInput
                ref={searchRef}
                containerClassName="w-28"
                controlSize="compact"
                aria-label="Search annotations"
                value={query}
                onChange={(event) => setQuery(event.target.value)}
                placeholder="Search"
              />
            ) : (
              <DropdownSelect
                label={scope === "all" ? "Channel" : scope === "file" ? "Files" : scope === "event" ? "Events" : "This object"}
                content="text"
                controlSize="compact"
                controlWidth="slot"
                ariaLabel="Change annotation scope"
                value={scope}
                options={[
                  ...(selection.target ? [{ value: "target", label: "This object" }] : []),
                  { value: "all", label: "Channel" },
                  { value: "file", label: "Files" },
                  { value: "event", label: "Events" },
                ]}
                onSelect={(value) => setScope(value as typeof scope)}
              />
            )}
            panelActions={[
              {
                id: "search-annotations",
                label: searchOpen ? "Close search" : "Search annotations",
                priority: "primary",
                icon: searchOpen ? X : Search,
                onSelect: () => {
                  if (searchOpen) setQuery("");
                  setSearchOpen((open) => !open);
                },
              },
              {
                id: "add-annotation",
                label: "Add annotation",
                priority: "secondary",
                icon: Plus,
                disabled:
                  !canWrite ||
                  !selection.target ||
                  mode !== "browse" ||
                  store.pending ||
                  isUnsupported,
                onSelect: beginAdd,
              },
              {
                id: "refresh-annotations",
                label: "Refresh annotations",
                priority: "secondary",
                onSelect: () => void store.refetch(),
              },
            ]}
            bodyClassName="p-3"
          >
            <div
              aria-busy={store.pending || store.isLoading}
              className="space-y-3"
            >
              {discard ? (
                <Banner severity="warning">
                  <p>Discard the unsaved note?</p>
                  <div className="flex gap-2 mt-2">
                    <Button action="cancel" onClick={() => setDiscard(null)}>
                      Cancel
                    </Button>
                    <Button
                      action="discard"
                      onClick={() => {
                        setDraft("");
                        setMode("browse");
                        if (discard === "close") setSelection(null);
                        setDiscard(null);
                      }}
                    >
                      Discard
                    </Button>
                  </div>
                </Banner>
              ) : null}
              {store.importWarning && (
                <Banner severity="warning">{store.importWarning}</Banner>
              )}
              {(error || store.error) && (
                <Banner severity={isUnsupported ? "warning" : "error"}>
                  {error ??
                    (isUnsupported
                      ? "Annotations are not available on this server version."
                      : store.error?.message)}
                  <ActionButton
                    action="refresh"
                    context="windowChrome"
                    accessibleLabel="Reload annotations"
                    onClick={() => void store.refetch()}
                  />
                </Banner>
              )}
              {selected ? (
                <div className="space-y-4 py-1">
                  {mode === "edit" ? (
                    editor(selected)
                  ) : mode === "delete" ? (
                    <div className="space-y-3 p-1">
                      <p className="font-utility text-regular text-content-primary">
                        Delete this annotation?
                      </p>
                      <div className="flex gap-2">
                        <ActionButton
                          action="cancel"
                          context="confirmation"
                          disabled={store.pending}
                          onClick={() => setMode("browse")}
                        />
                        <ActionButton
                          action="delete"
                          context="confirmation"
                          disabled={store.pending}
                          onClick={() =>
                            void handle(() => store.remove(selected))
                          }
                        />
                      </div>
                    </div>
                  ) : (
                    <>
                      <p className="whitespace-pre-wrap wrap-break-word font-reading text-regular leading-reading text-content-primary">
                        {selected.note}
                      </p>
                      <p className="font-utility text-compact text-content-muted">
                        {selected.author_id === userId
                          ? "You"
                          : selected.author_id
                            ? "Channel member"
                            : "Author unavailable"}{" "}
                        · {new Date(selected.created_at).toLocaleDateString()} ·{" "}
                        <span className="font-code">
                          {selected.target.kind === "file"
                            ? selected.target.path
                            : `${selected.target.snapshot.phase} · ${selected.target.event_id.slice(0, 8)}`}
                        </span>
                      </p>
                      <div className="flex items-center gap-2 border-t border-control/60 pt-3">
                        <Button
                          action="send"
                          content="text"
                          variant="primary"
                          aria-label="Add annotation and source to message draft"
                          title="Adds the note and its source to your message draft for review."
                          onClick={() => {
                            onCompose(annotationFeedback(selected), selected);
                            setSelection(null);
                          }}
                        >
                          Send
                        </Button>
                        <Button
                          action="open"
                          content="text"
                          variant="secondary"
                          aria-label="Locate annotation source"
                          onClick={() => {
                            setRevealed({ ...selected });
                            setSelection(null);
                            void (
                              selected.target.kind === "file" &&
                                selection.reveal
                                ? selection.reveal
                                : onReveal
                            )(selected);
                          }}
                        >
                          Locate
                        </Button>
                        {editable(selected) && (
                          <div className="ml-auto flex items-center gap-1">
                            <ActionButton
                              action="edit"
                              context="inlineEdit"
                              accessibleLabel="Edit annotation"
                              onClick={() => {
                                setDraft(selected.note);
                                setMode("edit");
                              }}
                            />
                            <ActionButton
                              action="delete"
                              context="inlineEdit"
                              accessibleLabel="Delete annotation"
                              onClick={() => setMode("delete")}
                            />
                          </div>
                        )}
                      </div>
                    </>
                  )}
                </div>
              ) : (
                <CollectionManager
                  label="Annotations"
                  count={visible.length}
                  query={query}
                  onQueryChange={setQuery}
                  addLabel="Add annotation on selected object"
                  showHeader={false}
                  showSearch={false}
                  showAdd={false}
                  onAdd={beginAdd}
                  addDisabled={mode !== "browse" || store.pending || isUnsupported}
                >
                  {mode === "add" && <ItemGroup>{editor()}</ItemGroup>}
                  {store.isLoading && (
                    <WorkbenchItem title="Loading annotations…" />
                  )}
                  {!store.isLoading && visible.length === 0 && (
                    <EmptyState
                      title={
                        isUnsupported
                          ? "Annotations not supported"
                          : query
                            ? "No matching annotations"
                            : "No annotations in this scope"
                      }
                      hint={
                        isUnsupported
                          ? "The connected server does not support annotations. Upgrade the gateway to enable this feature."
                          : undefined
                      }
                      className="py-4"
                    />
                  )}
                  {visible.map((item) => (
                    <ItemGroup key={item.id}>
                      <WorkbenchItem
                        leading={<EditorialIcon name="annotation" />}
                        title={item.label}
                        status={item.target.kind === "file" ? "File" : "Event"}
                        trailing={<ChevronRight className="h-4 w-4 text-content-muted" aria-hidden="true" />}
                        onClick={() => {
                          if (mode !== "browse") return;
                          setActive(item.id);
                        }}
                      />
                    </ItemGroup>
                  ))}
                </CollectionManager>
              )}
              {mode === "browse" && selected && (
                <span className="sr-only" role="status">
                  Selected annotation: {selected.label}
                </span>
              )}
            </div>
    </FloatingPanel>
  ) : null;

  return (
    <Context.Provider
      value={{
        notes: store.notes,
        activeTarget: selection?.target,
        revealed,
        isOpen: Boolean(selection),
        open,
        close,
        toggle: () => (selection ? close() : open()),
        panel,
      }}
    >
      {children}
      {!externalHost && panel && createPortal(panel, document.body)}
    </Context.Provider>
  );
}

/** Lane-hosted FloatingPanel for Annotations when rendered inside PanelWorkspace. */
export function AnnotationsWindow() {
  const surface = useAnnotationSurface();
  return <>{surface?.panel}</>;
}

export function AnnotationsLauncher({ showLabel = false }: { showLabel?: boolean } = {}) {
  const surface = useAnnotationSurface();
  if (!surface) return null;
  const accessible = `Annotations (${surface.notes.length})`;
  if (showLabel) {
    return (
      <ControlTrigger
        controlSize="compact"
        controlWidth="content"
        type="button"
        title={accessible}
        aria-label={accessible}
        selected={surface.isOpen}
        aria-pressed={surface.isOpen}
        onClick={surface.toggle}
        className="hidden md:inline-flex"
      >
        <EditorialIcon name="annotation" contentSize="small" />
        <span className="hidden text-compact font-utility lg:inline">Annotate</span>
      </ControlTrigger>
    );
  }
  return (
    <IconButton
      label={accessible}
      selected={surface.isOpen}
      aria-pressed={surface.isOpen}
      onClick={surface.toggle}
    >
      <EditorialIcon name="annotation" contentSize="small" />
    </IconButton>
  );
}
export function EventAnnotationButton({ event }: { event: TraceEvent }) {
  const surface = useAnnotationSurface();
  if (!surface) return null;
  const target = eventTarget(event);
  const count = surface.notes.filter((n) =>
    sameTarget(n.target, target),
  ).length;
  return (
    <IconButton
      label={`Annotations on ${event.title ?? event.phase} (${count})`}
      controlSize="comfortable"
      onClick={() =>
        surface.open({ target, label: event.title ?? event.phase })
      }
    >
      <EditorialIcon name="annotation" contentSize="small" />
      {count > 0 && <span className="text-compact">{count}</span>}
    </IconButton>
  );
}
