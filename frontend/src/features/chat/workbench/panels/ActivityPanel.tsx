/**
 * Activity Stacks — unified Visio-style topology canvas for typed, human + AI
 * collaborative workstreams. Stack type management lives in Channel Settings.
 */

import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import toast from "react-hot-toast";
import { Activity, Bot, Check, CircleDot, Layers, Plus, Search, SlidersHorizontal, UserRound, X } from "@/components/icons/actions/action-icons";
import {
  attachActivityStackItem,
  createActivityStackCanvas,
  createActivityStack,
  deleteActivityStack,
  detachActivityStackItem,
  linkActivityStackNodes,
  listActivityStacks,
  unlinkActivityStackNodes,
  updateActivityStack,
  type ChannelStacksSnapshot,
} from "@/api/activityStacks";
import { AsyncContent } from "@/components/ui/async-content";
import { Avatar } from "@/components/ui/avatar";
import { Button as UiButton } from "@/components/ui/button";
import { DropdownSelect } from "@/components/ui/dropdown-select";
import { FloatingPanel, FloatingPanelActionPortal, type FloatingPanelAction } from "@/components/ui/floating-panel";
import { SearchInput } from "@/components/ui/search-input";
import { Input } from "@/components/ui/input";
import { PanelShell, usePanelTickRefetch } from "@/features/chat/panels/definePanel";
import type { PanelContext } from "@/features/chat/panels/registry";
import { useMembersIndex } from "../useMembersIndex";
import { ActivityStackTopology, stackTypeIcon } from "./ActivityStackTopology";

const STATUS_OPTIONS = [
  { value: "active", label: "Active", leading: <CircleDot className="h-3.5 w-3.5 text-accent-400" /> },
  { value: "blocked", label: "Blocked", leading: <CircleDot className="h-3.5 w-3.5 text-danger-400" /> },
  { value: "done", label: "Done", leading: <CircleDot className="h-3.5 w-3.5 text-success-400" /> },
  { value: "archived", label: "Archived", leading: <CircleDot className="h-3.5 w-3.5 text-content-muted" /> },
];

const PRIORITY_OPTIONS = [
  { value: "P0", label: "P0 · Urgent", leading: <CircleDot className="h-3.5 w-3.5 text-danger-400" /> },
  { value: "P1", label: "P1 · High", leading: <CircleDot className="h-3.5 w-3.5 text-warning-400" /> },
  { value: "P2", label: "P2 · Normal", leading: <CircleDot className="h-3.5 w-3.5 text-accent-400" /> },
  { value: "P3", label: "P3 · Low", leading: <CircleDot className="h-3.5 w-3.5 text-content-muted" /> },
];

const ACTOR_OPTIONS = [
  { value: "all", label: "All actors" },
  { value: "human", label: "Human", leading: <UserRound className="h-3.5 w-3.5 text-content-muted" /> },
  { value: "bot", label: "Bot", leading: <Bot className="h-3.5 w-3.5 text-accent-300" /> },
];

function ActivityBody({ ctx }: { ctx: PanelContext }) {
  const [snapshot, setSnapshot] = useState<ChannelStacksSnapshot | null>(null);
  const [loading, setLoading] = useState(true);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [typeFilter, setTypeFilter] = useState<string>("all");
  const [statusFilter, setStatusFilter] = useState<string>("all");
  const [priorityFilter, setPriorityFilter] = useState<string>("all");
  const [ownerFilter, setOwnerFilter] = useState<string>("all");
  const [tagFilter, setTagFilter] = useState<string>("all");
  const [actorFilter, setActorFilter] = useState<string>("all");
  const [searchOpen, setSearchOpen] = useState(false);
  const [searchQuery, setSearchQuery] = useState("");
  const [filterOpen, setFilterOpen] = useState(false);
  const [creatingStack, setCreatingStack] = useState(false);
  const [selectedCanvasId, setSelectedCanvasId] = useState<string | null>(null);
  const [creatingCanvas, setCreatingCanvas] = useState(false);
  const [newCanvasTitle, setNewCanvasTitle] = useState("");
  const membersIndex = useMembersIndex(ctx.channelId);
  const loadSeqRef = useRef(0);

  const load = useCallback(async () => {
    const seq = ++loadSeqRef.current;
    setLoadError(null);
    try {
      const data = await listActivityStacks(ctx.channelId);
      if (loadSeqRef.current !== seq) return;
      setSnapshot(data);
    } catch (err) {
      if (loadSeqRef.current !== seq) return;
      setLoadError(err instanceof Error ? err.message : "Failed to load activity stacks");
    } finally {
      if (loadSeqRef.current === seq) {
        setLoading(false);
      }
    }
  }, [ctx.channelId]);

  useEffect(() => {
    setSnapshot(null);
    setLoading(true);
    void load();
  }, [load]);

  usePanelTickRefetch(ctx, "activity", load);

  const canvases = snapshot?.canvases ?? [];
  const types = snapshot?.types ?? [];
  const stacks = snapshot?.stacks ?? [];
  const items = snapshot?.items ?? [];
  const links = snapshot?.links ?? [];

  useEffect(() => {
    if (canvases.length === 0) {
      setSelectedCanvasId(null);
      return;
    }
    if (!selectedCanvasId || !canvases.some((canvas) => canvas.id === selectedCanvasId)) {
      setSelectedCanvasId(canvases[0].id);
    }
  }, [canvases, selectedCanvasId]);

  const activeCanvasId = selectedCanvasId ?? canvases[0]?.id ?? null;
  const canvasStacks = useMemo(
    () => (activeCanvasId ? stacks.filter((stack) => stack.canvas_id === activeCanvasId) : stacks),
    [activeCanvasId, stacks],
  );

  const typeMap = useMemo(() => new Map(types.map((t) => [t.key, t])), [types]);
  const stackTypeOptions = useMemo(
    () =>
      types.map((t) => {
        const Icon = stackTypeIcon(t.icon);
        return {
          value: t.key,
          label: t.label,
          leading: Icon ? <Icon className="h-3.5 w-3.5 text-content-muted" /> : undefined,
        };
      }),
    [types],
  );

  const ownerOptions = useMemo(() => {
    const map = new Map<string, { value: string; label: string; leading?: React.ReactNode }>();
    for (const m of membersIndex.values()) {
      const name = m.display_name || m.username || m.member_id.slice(0, 8);
      map.set(name, {
        value: name,
        label: `${name}${m.member_type === "bot" ? " (Bot)" : ""}`,
        leading: <Avatar name={name} src={m.avatar_url ?? undefined} id={m.member_id} size="small" />,
      });
    }
    for (const s of stacks) {
      const owner = typeof s.meta?.owner === "string" ? s.meta.owner.trim() : "";
      if (owner && !map.has(owner)) {
        map.set(owner, { value: owner, label: owner, leading: <Avatar name={owner} id={owner} size="small" /> });
      }
    }
    return Array.from(map.values());
  }, [membersIndex, stacks]);

  const tagOptions = useMemo(() => {
    const set = new Set<string>();
    for (const s of stacks) {
      if (Array.isArray(s.meta?.tags)) {
        for (const t of s.meta.tags) {
          if (typeof t === "string" && t.trim()) set.add(t.trim());
        }
      }
    }
    return Array.from(set)
      .sort()
      .map((t) => ({ value: t, label: `#${t}` }));
  }, [stacks]);

  const hasActiveFilters =
    typeFilter !== "all" ||
    statusFilter !== "all" ||
    priorityFilter !== "all" ||
    ownerFilter !== "all" ||
    tagFilter !== "all" ||
    actorFilter !== "all";

  const filteredStacks = useMemo(() => {
    const q = searchQuery.trim().toLowerCase();
    return canvasStacks.filter((s) => {
      const effectiveStatus = s.status;
      if (typeFilter !== "all" && s.type_key !== typeFilter) return false;
      if (statusFilter !== "all" && effectiveStatus !== statusFilter) return false;
      if (priorityFilter !== "all" && s.meta?.priority !== priorityFilter) return false;
      if (ownerFilter !== "all" && s.meta?.owner !== ownerFilter) return false;
      if (actorFilter !== "all" && s.updated_by_type !== actorFilter) return false;
      if (tagFilter !== "all") {
        const tags = Array.isArray(s.meta?.tags) ? s.meta.tags : [];
        if (!tags.includes(tagFilter)) return false;
      }
      if (
        q &&
        !s.title.toLowerCase().includes(q) &&
        !JSON.stringify(s.meta ?? {}).toLowerCase().includes(q)
      ) {
        return false;
      }
      return true;
    });
  }, [canvasStacks, typeFilter, statusFilter, priorityFilter, ownerFilter, tagFilter, actorFilter, searchQuery]);

  const searchAction = useMemo<FloatingPanelAction>(
    () => ({
      id: "activity-stacks-search",
      label: "Search stacks",
      icon: Search,
      priority: "primary",
      selected: searchOpen,
      onSelect: () => setSearchOpen((v) => !v),
    }),
    [searchOpen],
  );

  const filterAction = useMemo<FloatingPanelAction>(
    () => ({
      id: "activity-stacks-filter",
      label: "Filter stacks",
      icon: SlidersHorizontal,
      priority: "primary",
      selected: filterOpen || hasActiveFilters,
      onSelect: () => setFilterOpen((v) => !v),
    }),
    [filterOpen, hasActiveFilters],
  );

  const addAction = useMemo<FloatingPanelAction>(
    () => ({
      id: "activity-stacks-add",
      label: "New Stack",
      icon: Plus,
      priority: "primary",
      onSelect: () => setCreatingStack((v) => !v),
    }),
    [],
  );

  const canvasAction = useMemo<FloatingPanelAction>(
    () => ({
      id: "activity-stacks-canvas",
      label: "New canvas",
      icon: Layers,
      priority: "primary",
      selected: creatingCanvas,
      onSelect: () => setCreatingCanvas((value) => !value),
    }),
    [creatingCanvas],
  );

  const visibleStackIds = useMemo(
    () => new Set(filteredStacks.map((s) => s.id)),
    [filteredStacks],
  );
  const filteredItems = useMemo(
    () => items.filter((i) => visibleStackIds.has(i.stack_id)),
    [items, visibleStackIds],
  );
  const visibleItemIds = useMemo(
    () => new Set(filteredItems.map((i) => i.id)),
    [filteredItems],
  );
  const filteredLinks = useMemo(
    () =>
      links.filter(
        (l) => visibleItemIds.has(l.source_item_id) && visibleItemIds.has(l.target_item_id),
      ),
    [links, visibleItemIds],
  );

  const panelActive = ctx.visible !== false;

  return (
    <PanelShell
      title="Activity Stacks"
      icon={Activity}
      loading={loading}
      onRefresh={() => void load()}
      active={panelActive}
    >
      <FloatingPanelActionPortal action={searchAction} active={panelActive} />
      <FloatingPanelActionPortal action={filterAction} active={panelActive} />
      <FloatingPanelActionPortal action={addAction} active={panelActive} />
      <FloatingPanelActionPortal action={canvasAction} active={panelActive} />
      <div className="flex h-full flex-col">
        {(canvases.length > 0 || creatingCanvas) && (
          <div className="flex flex-wrap items-center gap-2 border-b border-control/50 px-3 py-2">
            {canvases.length > 0 && (
              <DropdownSelect
                controlSize="compact"
                controlWidth="content"
                ariaLabel="Activity canvas"
                label={canvases.find((canvas) => canvas.id === activeCanvasId)?.title ?? "Canvas"}
                value={activeCanvasId ?? ""}
                onSelect={setSelectedCanvasId}
                options={canvases.map((canvas) => ({
                  value: canvas.id,
                  label: canvas.title,
                  leading: <Layers className="h-3.5 w-3.5 text-content-muted" />,
                }))}
              />
            )}
            {creatingCanvas && (
              <>
                <Input
                  aria-label="New canvas title"
                  controlSize="compact"
                  value={newCanvasTitle}
                  onChange={(event) => setNewCanvasTitle(event.target.value)}
                  placeholder="Canvas title"
                  className="min-w-40 flex-1"
                />
                <UiButton
                  type="button"
                  action="create"
                  variant="secondary"
                  controlSize="compact"
                  disabled={!newCanvasTitle.trim()}
                  onClick={async () => {
                    try {
                      const result = await createActivityStackCanvas(ctx.channelId, { title: newCanvasTitle.trim() });
                      setNewCanvasTitle("");
                      setCreatingCanvas(false);
                      setSelectedCanvasId(result.canvas.id);
                      await load();
                    } catch (err) {
                      toast.error(err instanceof Error ? err.message : "Failed to create canvas");
                    }
                  }}
                >
                  <Check className="h-3.5 w-3.5" />
                  Create
                </UiButton>
                <UiButton
                  type="button"
                  action="clear"
                  variant="ghost"
                  controlSize="compact"
                  aria-label="Cancel new canvas"
                  onClick={() => {
                    setCreatingCanvas(false);
                    setNewCanvasTitle("");
                  }}
                >
                  <X className="h-3.5 w-3.5" />
                </UiButton>
              </>
            )}
          </div>
        )}
        {(searchOpen || filterOpen) && (
          <div className="flex flex-wrap items-center gap-2 border-b border-control/50 px-3 py-2">
            {searchOpen && (
              <SearchInput
                aria-label="Search stacks"
                controlSize="compact"
                value={searchQuery}
                onChange={(e) => setSearchQuery(e.target.value)}
                placeholder="Search stacks or metadata…"
                className="min-w-44 flex-1"
              />
            )}
            {filterOpen && (
              <div className="flex flex-wrap items-center gap-2">
                <DropdownSelect
                  controlSize="compact"
                  controlWidth="content"
                  ariaLabel="Filter by type"
                  label={typeFilter === "all" ? "All types" : (typeMap.get(typeFilter)?.label ?? typeFilter)}
                  value={typeFilter}
                  onSelect={setTypeFilter}
                  options={[{ value: "all", label: "All types" }, ...stackTypeOptions]}
                />
                <DropdownSelect
                  controlSize="compact"
                  controlWidth="content"
                  ariaLabel="Filter by status"
                  label={
                    statusFilter === "all"
                      ? "All statuses"
                      : (STATUS_OPTIONS.find((o) => o.value === statusFilter)?.label ?? statusFilter)
                  }
                  value={statusFilter}
                  onSelect={setStatusFilter}
                  options={[{ value: "all", label: "All statuses" }, ...STATUS_OPTIONS]}
                />
                <DropdownSelect
                  controlSize="compact"
                  controlWidth="content"
                  ariaLabel="Filter by priority"
                  label={priorityFilter === "all" ? "All priorities" : priorityFilter}
                  value={priorityFilter}
                  onSelect={setPriorityFilter}
                  options={[{ value: "all", label: "All priorities" }, ...PRIORITY_OPTIONS]}
                />
                {ownerOptions.length > 0 && (
                  <DropdownSelect
                    controlSize="compact"
                    controlWidth="content"
                    ariaLabel="Filter by owner"
                    label={ownerFilter === "all" ? "All owners" : ownerFilter}
                    value={ownerFilter}
                    onSelect={setOwnerFilter}
                    options={[{ value: "all", label: "All owners" }, ...ownerOptions]}
                  />
                )}
                {tagOptions.length > 0 && (
                  <DropdownSelect
                    controlSize="compact"
                    controlWidth="content"
                    ariaLabel="Filter by metadata label"
                    label={tagFilter === "all" ? "All labels" : `#${tagFilter}`}
                    value={tagFilter}
                    onSelect={setTagFilter}
                    options={[{ value: "all", label: "All labels" }, ...tagOptions]}
                  />
                )}
                <DropdownSelect
                  controlSize="compact"
                  controlWidth="content"
                  align="end"
                  ariaLabel="Filter by actor"
                  label={ACTOR_OPTIONS.find((o) => o.value === actorFilter)?.label ?? actorFilter}
                  value={actorFilter}
                  onSelect={setActorFilter}
                  options={ACTOR_OPTIONS}
                />
                {hasActiveFilters && (
                  <UiButton
                    type="button"
                    action="clear"
                    variant="ghost"
                    controlSize="compact"
                    onClick={() => {
                      setTypeFilter("all");
                      setStatusFilter("all");
                      setPriorityFilter("all");
                      setOwnerFilter("all");
                      setTagFilter("all");
                      setActorFilter("all");
                    }}
                  >
                    Clear
                  </UiButton>
                )}
              </div>
            )}
          </div>
        )}

        <div className="flex min-h-0 flex-1 flex-col p-3">
          <AsyncContent loading={loading && snapshot === null} error={loadError} onRetry={() => void load()}>
            <ActivityStackTopology
              channelId={ctx.channelId}
              sendResourceReq={ctx.sendResourceReq}
              stacks={filteredStacks}
              allStacks={canvasStacks}
              types={types}
              items={filteredItems}
              links={filteredLinks}
              ownerOptions={ownerOptions}
              creatingStack={creatingStack}
              onCloseCreateStack={() => setCreatingStack(false)}
              onCreateStack={async (input) => {
                try {
                  const res = await createActivityStack(ctx.channelId, {
                    ...input,
                    ...(activeCanvasId ? { canvas_id: activeCanvasId } : {}),
                  });
                  await load();
                  return res.stack;
                } catch (err) {
                  toast.error(err instanceof Error ? err.message : "Failed to create stack");
                  throw err;
                }
              }}
              onUpdateStack={async (stackId, input) => {
                try {
                  await updateActivityStack(ctx.channelId, stackId, input);
                  await load();
                } catch (err) {
                  toast.error(err instanceof Error ? err.message : "Failed to update stack");
                  await load();
                  throw err;
                }
              }}
              onDeleteStack={async (stackId) => {
                try {
                  await deleteActivityStack(ctx.channelId, stackId);
                  await load();
                } catch (err) {
                  toast.error(err instanceof Error ? err.message : "Failed to delete stack");
                  throw err;
                }
              }}
              onAttachNode={async (stackId, input) => {
                try {
                  await attachActivityStackItem(ctx.channelId, stackId, input);
                  await load();
                } catch (err) {
                  toast.error(err instanceof Error ? err.message : "Failed to add step");
                  throw err;
                }
              }}
              onDetachNode={async (stackId, itemId) => {
                try {
                  await detachActivityStackItem(ctx.channelId, stackId, itemId);
                  await load();
                } catch (err) {
                  toast.error(err instanceof Error ? err.message : "Failed to remove step");
                  throw err;
                }
              }}
              onConnectStacks={async (sourceStackId, targetStackId, handles) => {
                const itemStackMap = new Map(items.map((i) => [i.id, i.stack_id]));
                const alreadyLinked = links.some(
                  (l) =>
                    itemStackMap.get(l.source_item_id) === sourceStackId &&
                    itemStackMap.get(l.target_item_id) === targetStackId,
                );
                if (alreadyLinked) {
                  toast("Stacks are already connected");
                  return;
                }
                try {
                  let sourceItem = items.find((i) => i.stack_id === sourceStackId);
                  if (!sourceItem) {
                    const srcStack = stacks.find((s) => s.id === sourceStackId);
                    const res = await attachActivityStackItem(ctx.channelId, sourceStackId, {
                      node_kind: "note",
                      target_id: `anchor-${sourceStackId.slice(0, 8)}`,
                      title_override: srcStack?.title,
                    });
                    sourceItem = res.item;
                  }
                  let targetItem = items.find((i) => i.stack_id === targetStackId);
                  if (!targetItem) {
                    const dstStack = stacks.find((s) => s.id === targetStackId);
                    const res = await attachActivityStackItem(ctx.channelId, targetStackId, {
                      node_kind: "note",
                      target_id: `anchor-${targetStackId.slice(0, 8)}`,
                      title_override: dstStack?.title,
                    });
                    targetItem = res.item;
                  }
                  const linkMeta: Record<string, unknown> = {};
                  if (handles?.sourceHandle) linkMeta.source_handle = handles.sourceHandle;
                  if (handles?.targetHandle) linkMeta.target_handle = handles.targetHandle;
                  await linkActivityStackNodes(ctx.channelId, {
                    source_item_id: sourceItem.id,
                    target_item_id: targetItem.id,
                    relation: "references",
                    ...(Object.keys(linkMeta).length > 0 ? { meta: linkMeta } : {}),
                  });
                  await load();
                } catch (err) {
                  toast.error(err instanceof Error ? err.message : "Failed to connect stacks");
                  await load();
                  throw err;
                }
              }}
              onDeleteLink={async (linkId) => {
                try {
                  await unlinkActivityStackNodes(ctx.channelId, linkId);
                  await load();
                } catch (err) {
                  toast.error(err instanceof Error ? err.message : "Failed to remove link");
                  throw err;
                }
              }}
            />
          </AsyncContent>
        </div>
      </div>
    </PanelShell>
  );
}

/** Standalone FloatingPanel window for Activity Stacks (outside ViewBoard). */
export function ActivityStacksWindow({
  open,
  onClose,
  channelId,
  sendResourceReq,
  boardTick,
}: {
  open: boolean;
  onClose: () => void;
  channelId: string;
  sendResourceReq: PanelContext["sendResourceReq"];
  boardTick?: PanelContext["tick"];
}) {
  const [collapsed, setCollapsed] = useState(false);
  if (!open) return null;
  return (
    <FloatingPanel
      title="Activity Stacks"
      chromeTitle="Activity Stacks"
      icon={Activity}
      onClose={onClose}
      storageKey="cheers.float.activity"
      open={open}
      collapsed={collapsed}
      onToggleCollapsed={() => setCollapsed((v) => !v)}
      spawnKind="activity"
      defaultPosClassName="top-2 right-2"
      bodyClassName="flex flex-col overflow-hidden p-0 space-y-0"
      className="w-[min(960px,calc(100vw-2rem))] h-[min(840px,88%)]"
    >
      <ActivityBody
        ctx={{
          channelId,
          visible: open && !collapsed,
          sendResourceReq,
          tick: boardTick,
        }}
      />
    </FloatingPanel>
  );
}
