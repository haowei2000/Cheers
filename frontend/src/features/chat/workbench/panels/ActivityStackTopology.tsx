import { useEffect, useMemo, useState, type ReactNode } from "react";
import { cn } from "@/lib/cn";
import {
  AlertTriangle,
  Bot,
  Bug,
  CircleDot,
  ClipboardList,
  Code2,
  FileText,
  GitBranch,
  Layers,
  Link2,
  MessageSquare,
  Plus,
  Rocket,
  ShieldCheck,
  Sparkles,
  Square,
  Tag,
  Trash2,
  UserRound,
  Wrench,
  type LucideIcon,
} from "@/components/icons/actions/action-icons";
import type {
  ActivityStack,
  ActivityStackItem,
  ActivityStackLink,
  ActivityStackType,
} from "@/api/activityStacks";
import { MarkdownRenderer } from "@/components/MarkdownRenderer";
import { Badge, type BadgeTone } from "@/components/ui/badge";
import { Button as UiButton } from "@/components/ui/button";
import { pointRect, useContextActions } from "@/components/ui/context-actions";
import { DateTimePicker } from "@/components/ui/date-time-picker";
import { TagPickerDialog } from "@/features/tags/TagPickerDialog";
import toast from "react-hot-toast";
import { Dialog, TabbedDialog } from "@/components/ui/dialog";
import { DropdownSelect } from "@/components/ui/dropdown-select";
import { Field, PropertyRow } from "@/components/ui/field";
import { IconButton } from "@/components/ui/icon-button";
import { InlineEditActions } from "@/components/ui/inline-edit-actions";
import { SearchInput } from "@/components/ui/search-input";
import { Textarea } from "@/components/ui/textarea";
import { parseLocator } from "../../locator";
import { contextItemLocator, locatorToContextItem, useContextPickStore } from "../../context/contextPick";
import { hasCheersDragData, readCheersDragItem } from "../../context/dragUri";
import { makeArtifactClient, type Artifact } from "../../artifacts/client";
import type { SendResourceReq } from "../fsClient";
import { useAnnotationSurface } from "@/features/annotations/AnnotationProvider";
import { Input } from "@/components/ui/input";
import { ItemGroup, ItemList, OperationsItem } from "@/components/ui/item";
import {
  TopologyCanvas,
  type TopologyEdge,
  type TopologyNode,
  type TopologyNodeShape,
} from "@/components/ui/topology-canvas";

interface ActivityStackTopologyProps {
  channelId?: string;
  sendResourceReq?: SendResourceReq;
  stacks: ActivityStack[];
  allStacks?: ActivityStack[];
  types: ActivityStackType[];
  items: ActivityStackItem[];
  links: ActivityStackLink[];
  ownerOptions?: { value: string; label: string; leading?: ReactNode }[];
  creatingStack: boolean;
  onCloseCreateStack: () => void;
  onCreateStack: (input: {
    type_key: string;
    title: string;
    meta?: Record<string, unknown>;
  }) => Promise<ActivityStack | void>;
  onUpdateStack: (
    stackId: string,
    input: {
      title?: string;
      status?: string;
      type_key?: string;
      meta_patch?: Record<string, unknown>;
      expected_revision?: number;
    },
  ) => Promise<void>;
  onDeleteStack: (stackId: string) => Promise<void>;
  onAttachNode: (
    stackId: string,
    input: { node_kind: string; target_id: string; title_override?: string },
  ) => Promise<void>;
  onDetachNode: (stackId: string, itemId: string) => Promise<void>;
  onConnectStacks: (
    sourceStackId: string,
    targetStackId: string,
    handles?: { sourceHandle?: string | null; targetHandle?: string | null },
  ) => Promise<void>;
  onDeleteLink: (linkId: string) => Promise<void>;
}

const PRIORITY_OPTIONS = [
  { value: "P0", label: "P0 · Urgent", leading: <CircleDot className="h-3.5 w-3.5 text-danger-400" /> },
  { value: "P1", label: "P1 · High", leading: <CircleDot className="h-3.5 w-3.5 text-warning-400" /> },
  { value: "P2", label: "P2 · Normal", leading: <CircleDot className="h-3.5 w-3.5 text-accent-400" /> },
  { value: "P3", label: "P3 · Low", leading: <CircleDot className="h-3.5 w-3.5 text-content-muted" /> },
];

const SEVERITY_OPTIONS = [
  { value: "sev0", label: "sev0 · Critical", leading: <CircleDot className="h-3.5 w-3.5 text-danger-400" /> },
  { value: "sev1", label: "sev1 · Major", leading: <CircleDot className="h-3.5 w-3.5 text-warning-400" /> },
  { value: "sev2", label: "sev2 · Minor", leading: <CircleDot className="h-3.5 w-3.5 text-accent-400" /> },
  { value: "sev3", label: "sev3 · Low", leading: <CircleDot className="h-3.5 w-3.5 text-content-muted" /> },
];

const STATUS_OPTIONS = [
  { value: "active", label: "Active", leading: <CircleDot className="h-3.5 w-3.5 text-accent-400" /> },
  { value: "blocked", label: "Blocked", leading: <CircleDot className="h-3.5 w-3.5 text-danger-400" /> },
  { value: "done", label: "Done", leading: <CircleDot className="h-3.5 w-3.5 text-success-400" /> },
  { value: "archived", label: "Archived", leading: <CircleDot className="h-3.5 w-3.5 text-content-muted" /> },
];

const STEP_KIND_OPTIONS = [
  { value: "note", label: "Note", leading: <Layers className="h-3.5 w-3.5 text-content-muted" /> },
  { value: "message", label: "Message", leading: <MessageSquare className="h-3.5 w-3.5 text-content-muted" /> },
  { value: "artifact", label: "Artifact", leading: <FileText className="h-3.5 w-3.5 text-content-muted" /> },
  { value: "trace", label: "Trace", leading: <GitBranch className="h-3.5 w-3.5 text-content-muted" /> },
  { value: "discussion", label: "Discussion", leading: <MessageSquare className="h-3.5 w-3.5 text-content-muted" /> },
  { value: "session", label: "Session", leading: <Sparkles className="h-3.5 w-3.5 text-content-muted" /> },
];

type ModalTarget =
  | { kind: "stack"; id: string }
  | { kind: "link"; id: string }
  | null;

function statusToTone(status: string): BadgeTone {
  const s = status.trim().toLowerCase();
  if (s === "active" || s === "in_progress") return "accent";
  if (s === "done" || s === "completed" || s === "success") return "success";
  if (s === "blocked" || s === "failed" || s === "error") return "danger";
  if (s === "pending" || s === "review" || s === "warning") return "warning";
  return "neutral";
}

const STACK_ICONS: Record<string, LucideIcon> = {
  "clipboard-list": ClipboardList,
  "code-2": Code2,
  "message-square": MessageSquare,
  "shield-check": ShieldCheck,
  "alert-triangle": AlertTriangle,
  layers: Layers,
  sparkles: Sparkles,
  "git-branch": GitBranch,
  bug: Bug,
  "file-text": FileText,
  rocket: Rocket,
  wrench: Wrench,
};

export function stackTypeIcon(name?: string): LucideIcon | undefined {
  return name ? STACK_ICONS[name] : undefined;
}

const SHAPE_OPTIONS: { value: TopologyNodeShape; label: string; leading: ReactNode }[] = [
  { value: "badge", label: "Badge", leading: <Tag className="h-3.5 w-3.5 text-content-muted" /> },
  { value: "card", label: "Card", leading: <Square className="h-3.5 w-3.5 text-content-muted" /> },
  { value: "outline", label: "Outline", leading: <Square className="h-3.5 w-3.5 text-content-muted" /> },
];

const ICON_PRESET_OPTIONS: { value: string; label: string; icon: LucideIcon }[] = [
  { value: "clipboard-list", label: "Clipboard", icon: ClipboardList },
  { value: "code-2", label: "Code", icon: Code2 },
  { value: "message-square", label: "Discussion", icon: MessageSquare },
  { value: "shield-check", label: "Review", icon: ShieldCheck },
  { value: "alert-triangle", label: "Incident", icon: AlertTriangle },
  { value: "layers", label: "Layers", icon: Layers },
  { value: "sparkles", label: "Feature", icon: Sparkles },
  { value: "git-branch", label: "Branch", icon: GitBranch },
  { value: "bug", label: "Bug", icon: Bug },
  { value: "file-text", label: "Document", icon: FileText },
  { value: "rocket", label: "Release", icon: Rocket },
  { value: "wrench", label: "Ops", icon: Wrench },
];

function formatMetaValue(val: unknown): string {
  if (val === null || val === undefined) return "";
  if (typeof val === "string") return val;
  if (Array.isArray(val)) return val.map(String).join(", ");
  return JSON.stringify(val);
}

/**
 * Activity Stack topology workspace built on the standard `TopologyCanvas`,
 * `TabbedDialog`, and `PropertyRow` primitives.
 */
export function ActivityStackTopology({
  channelId,
  sendResourceReq,
  stacks,
  allStacks,
  types,
  items,
  links,
  ownerOptions = [],
  creatingStack,
  onCloseCreateStack,
  onCreateStack,
  onUpdateStack,
  onDeleteStack,
  onAttachNode,
  onDetachNode,
  onConnectStacks,
  onDeleteLink,
}: ActivityStackTopologyProps) {
  const [modal, setModal] = useState<ModalTarget>(null);
  const [stackTab, setStackTab] = useState<"content" | "overview" | "steps" | "meta">("content");
  const [contentEditing, setContentEditing] = useState(false);
  const [contentDraft, setContentDraft] = useState("");
  const [relatedQuery, setRelatedQuery] = useState("");
  const [relatedDropActive, setRelatedDropActive] = useState(false);
  const annotationSurface = useAnnotationSurface();
  const [pickerArtifacts, setPickerArtifacts] = useState<Artifact[]>([]);
  const [pickerLoading, setPickerLoading] = useState(false);
  const [confirmDeleteStackId, setConfirmDeleteStackId] = useState<string | null>(null);
  const [tagTargetUri, setTagTargetUri] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const { open: openContextMenu } = useContextActions();

  const [newStackType, setNewStackType] = useState("development");
  const [newStackTitle, setNewStackTitle] = useState("");
  const [newStackParentId, setNewStackParentId] = useState("");
  const [creatingChildOf, setCreatingChildOf] = useState<string | null>(null);

  const [stepKind, setStepKind] = useState("note");
  const [stepTarget, setStepTarget] = useState("");
  const [stepTitle, setStepTitle] = useState("");

  const [titleDraft, setTitleDraft] = useState<string | null>(null);
  const [iconDraft, setIconDraft] = useState<string | null>(null);
  const [metaDrafts, setMetaDrafts] = useState<Record<string, string>>({});
  const [newMetaKey, setNewMetaKey] = useState("");
  const [newMetaVal, setNewMetaVal] = useState("");

  const typeMap = useMemo(() => new Map(types.map((t) => [t.key, t])), [types]);

  useEffect(() => {
    if (types.length > 0 && !typeMap.has(newStackType)) {
      setNewStackType(types[0].key);
    }
  }, [types, typeMap, newStackType]);

  useEffect(() => {
    if (modal?.kind !== "stack" || stackTab !== "steps" || !channelId || !sendResourceReq) {
      return;
    }
    let cancelled = false;
    setPickerLoading(true);
    makeArtifactClient(sendResourceReq, channelId)
      .list()
      .then((page) => {
        if (!cancelled) setPickerArtifacts(page.artifacts ?? []);
      })
      .catch(() => {
        if (!cancelled) setPickerArtifacts([]);
      })
      .finally(() => {
        if (!cancelled) setPickerLoading(false);
      });
    return () => {
      cancelled = true;
    };
  }, [modal, stackTab, channelId, sendResourceReq]);

  async function runBusy(fn: () => Promise<unknown>): Promise<boolean> {
    if (busy) return false;
    setBusy(true);
    try {
      await fn();
      return true;
    } catch {
      return false;
    } finally {
      setBusy(false);
    }
  }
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

  const itemsByStack = useMemo(() => {
    const map = new Map<string, ActivityStackItem[]>();
    for (const item of items) {
      const list = map.get(item.stack_id) ?? [];
      list.push(item);
      map.set(item.stack_id, list);
    }
    return map;
  }, [items]);

  const itemToStack = useMemo(() => {
    const map = new Map<string, string>();
    for (const item of items) map.set(item.id, item.stack_id);
    return map;
  }, [items]);

  const edges: TopologyEdge[] = useMemo(() => {
    const seen = new Set<string>();
    const out: TopologyEdge[] = [];
    for (const link of links) {
      const s = itemToStack.get(link.source_item_id);
      const t = itemToStack.get(link.target_item_id);
      if (!s || !t || s === t) continue;
      const key = `${s}->${t}`;
      if (seen.has(key)) continue;
      seen.add(key);
      out.push({
        id: link.id,
        sourceId: s,
        targetId: t,
        sourceHandle:
          typeof link.meta?.source_handle === "string"
            ? link.meta.source_handle
            : undefined,
        targetHandle:
          typeof link.meta?.target_handle === "string"
            ? link.meta.target_handle
            : undefined,
      });
    }
    return out;
  }, [links, itemToStack]);

  const nodes: TopologyNode[] = useMemo(() => {
    const parentIds = new Set<string>();
    for (const stack of stacks) {
      if (typeof stack.meta?.parent_id === "string" && stack.meta.parent_id.trim()) {
        parentIds.add(stack.meta.parent_id.trim());
      }
    }
    return stacks.map((stack) => {
      const st = typeMap.get(stack.type_key);
      const stepCount = (itemsByStack.get(stack.id) ?? []).length;
      const rawIcon =
        typeof stack.meta?.icon === "string" && stack.meta.icon.trim()
          ? stack.meta.icon.trim()
          : st?.icon;
      const lucideIcon = stackTypeIcon(rawIcon);
      const customIcon = !lucideIcon && rawIcon ? rawIcon : undefined;
      const rawShape = stack.meta?.shape;
      const shape: TopologyNodeShape =
        rawShape === "card" || rawShape === "outline" ? rawShape : "badge";
      const parentId =
        typeof stack.meta?.parent_id === "string" && stack.meta.parent_id.trim()
          ? stack.meta.parent_id.trim()
          : undefined;
      const isGroup = stack.meta?.is_group === true || parentIds.has(stack.id);
      const effectiveStatus = stack.status;
      const subtitle = `${st?.label ?? stack.type_key} · ${effectiveStatus} · ${stepCount} related`;
      const rawContent =
        typeof stack.meta?.content === "string" && stack.meta.content.trim()
          ? stack.meta.content.trim()
          : typeof stack.meta?.summary === "string" && stack.meta.summary.trim()
            ? stack.meta.summary.trim()
            : undefined;
      return {
        id: stack.id,
        label: stack.title,
        tone: statusToTone(effectiveStatus),
        icon: lucideIcon ?? Layers,
        customIcon,
        shape,
        parentId,
        isGroup,
        subtitle,
        summary: rawContent,
        x: typeof stack.meta?.x === "number" ? stack.meta.x : undefined,
        y: typeof stack.meta?.y === "number" ? stack.meta.y : undefined,
        w: typeof stack.meta?.w === "number" ? stack.meta.w : undefined,
        h: typeof stack.meta?.h === "number" ? stack.meta.h : undefined,
        hoverDetail: (
          <>
            <div className="truncate font-medium text-content-primary">{stack.title}</div>
            <div className="mt-1 font-code text-content-muted">
              {st?.label ?? stack.type_key} · {effectiveStatus} · {stepCount} steps
            </div>
          </>
        ),
      };
    });
  }, [stacks, typeMap, itemsByStack]);

  const stackPool = allStacks ?? stacks;
  const activeStack = useMemo(
    () => (modal?.kind === "stack" ? stackPool.find((s) => s.id === modal.id) ?? null : null),
    [modal, stackPool],
  );
  const activeStackSteps = useMemo(
    () => (activeStack ? itemsByStack.get(activeStack.id) ?? [] : []),
    [activeStack, itemsByStack],
  );
  const activeEdge = useMemo(
    () => (modal?.kind === "link" ? edges.find((e) => e.id === modal.id) ?? null : null),
    [modal, edges],
  );

  const handleGroupSelected = async (selectedIds: string[]) => {
    const selectedSet = new Set(selectedIds);
    // Keep only nodes whose parent is not also selected so inner nesting stays intact.
    const candidates = selectedIds
      .map((id) => stackPool.find((s) => s.id === id))
      .filter((s): s is ActivityStack => Boolean(s))
      .filter((s) => {
        const pid = typeof s.meta?.parent_id === "string" ? s.meta.parent_id : null;
        return !pid || !selectedSet.has(pid);
      });
    if (candidates.length < 2) return;

    const parentIds = new Set(
      candidates.map((s) => (typeof s.meta?.parent_id === "string" ? s.meta.parent_id : "")),
    );
    const commonParent = parentIds.size === 1 ? [...parentIds][0] || undefined : undefined;

    let minX = Number.POSITIVE_INFINITY;
    let minY = Number.POSITIVE_INFINITY;
    let maxX = Number.NEGATIVE_INFINITY;
    let maxY = Number.NEGATIVE_INFINITY;
    const boxes = candidates.map((s, idx) => {
      const col = idx % 3;
      const row = Math.floor(idx / 3);
      const x = typeof s.meta?.x === "number" ? s.meta.x : 28 + col * (196 + 72);
      const y = typeof s.meta?.y === "number" ? s.meta.y : 28 + row * (38 + 56);
      const w = typeof s.meta?.w === "number" ? s.meta.w : 196;
      const h = typeof s.meta?.h === "number" ? s.meta.h : 38;
      minX = Math.min(minX, x);
      minY = Math.min(minY, y);
      maxX = Math.max(maxX, x + w);
      maxY = Math.max(maxY, y + h);
      return { stack: s, x, y };
    });

    const padSide = 20;
    const padTop = 44;
    const padBottom = 20;
    const groupX = Math.round(minX - padSide);
    const groupY = Math.round(minY - padTop);
    const groupW = Math.round(maxX - minX + padSide * 2);
    const groupH = Math.round(maxY - minY + padTop + padBottom);

    await runBusy(async () => {
      const created = await onCreateStack({
        type_key: candidates[0].type_key,
        title: "Group",
        meta: {
          is_group: true,
          x: groupX,
          y: groupY,
          w: groupW,
          h: groupH,
          ...(commonParent ? { parent_id: commonParent } : {}),
        },
      });
      if (!created?.id) return;
      await Promise.all(
        boxes.map(({ stack, x, y }) =>
          onUpdateStack(stack.id, {
            meta_patch: {
              parent_id: created.id,
              x: Math.round(x - groupX),
              y: Math.round(y - groupY),
            },
            expected_revision: stack.revision,
          }),
        ),
      );
      toast.success(`Grouped ${boxes.length} stacks`);
    });
  };

  return (
    <div className="flex flex-1 min-h-0 flex-col">
      <TopologyCanvas
        nodes={nodes}
        edges={edges}
        emptyTitle="No nodes on canvas yet"
        emptyHint="Click + New Stack to place your first node."
        onGroupSelected={handleGroupSelected}
        onNodeDoubleClick={(stackId) => {
          setTitleDraft(null);
          setIconDraft(null);
          setMetaDrafts({});
          setStackTab("overview");
          setModal({ kind: "stack", id: stackId });
        }}
        onNodeContextMenu={(stackId, anchor, selectedIds) => {
          const stack = stackPool.find((s) => s.id === stackId);
          if (!stack) return;
          const uri = `cheers:stack/${stack.id}`;
          const canGroupSelection =
            selectedIds.length >= 2 && selectedIds.includes(stackId);
          openContextMenu({
            anchor: pointRect(anchor.x, anchor.y),
            source: "pointer",
            actions: [
              ...(canGroupSelection
                ? [
                    {
                      id: "group-selected-stacks",
                      label: `Group ${selectedIds.length} selected`,
                      icon: <Layers className="h-4 w-4" />,
                      group: "primary" as const,
                      run: () => void handleGroupSelected(selectedIds),
                    },
                  ]
                : []),
              {
                id: "open-stack",
                label: "Open",
                icon: <Layers className="h-4 w-4" />,
                group: "primary",
                run: () => {
                  setTitleDraft(null);
                  setIconDraft(null);
                  setMetaDrafts({});
                  setStackTab("content");
                  setModal({ kind: "stack", id: stack.id });
                },
              },
              ...(channelId
                ? [
                    {
                      id: "add-stack-to-context",
                      label: "Add to context",
                      icon: <Plus className="h-4 w-4" />,
                      group: "primary" as const,
                      run: () => {
                        useContextPickStore.getState().add(channelId, {
                          id: `stack:${stack.id}`,
                          verb: "channel.stacks.get",
                          params: { channel_id: channelId, stack_id: stack.id },
                          label: stack.title,
                          kind: "activity",
                        });
                        toast.success(`Added "${stack.title}" to context`);
                      },
                    },
                  ]
                : []),
              {
                id: "add-child-stack",
                label: "Add child",
                icon: <Plus className="h-4 w-4" />,
                group: "primary",
                run: () => {
                  setNewStackTitle("");
                  setNewStackParentId(stack.id);
                  setCreatingChildOf(stack.id);
                },
              },
              {
                id: "toggle-group-stack",
                label: stack.meta?.is_group === true ? "Remove group" : "Make group",
                icon: <Layers className="h-4 w-4" />,
                group: "secondary",
                run: () => {
                  const nextIsGroup = stack.meta?.is_group !== true;
                  void runBusy(() =>
                    onUpdateStack(stack.id, {
                      meta_patch: {
                        is_group: nextIsGroup,
                        ...(nextIsGroup && typeof stack.meta?.h !== "number"
                          ? { w: 260, h: 160 }
                          : {}),
                      },
                      expected_revision: stack.revision,
                    }),
                  );
                },
              },
              {
                id: "copy-stack-link",
                label: "Copy link",
                icon: <Link2 className="h-4 w-4" />,
                group: "secondary",
                run: () => {
                  void navigator.clipboard?.writeText(uri);
                  toast.success(`Copied ${uri}`);
                },
              },
              {
                id: "tag-stack",
                label: "Manage tags",
                icon: <Tag className="h-4 w-4" />,
                group: "secondary",
                run: () => setTagTargetUri(uri),
              },
              {
                id: "delete-stack",
                label: "Delete",
                icon: <Trash2 className="h-4 w-4" />,
                group: "danger",
                run: () => {
                  setTitleDraft(null);
                  setIconDraft(null);
                  setMetaDrafts({});
                  setStackTab("overview");
                  setConfirmDeleteStackId(stack.id);
                  setModal({ kind: "stack", id: stack.id });
                },
              },
            ],
          });
        }}
        onNodeMove={async (stackId, pos) => {
          const stack = stacks.find((s) => s.id === stackId);
          await onUpdateStack(stackId, {
            meta_patch: { x: pos.x, y: pos.y },
            expected_revision: stack?.revision,
          });
        }}
        onNodeResize={async (stackId, size) => {
          const stack = stacks.find((s) => s.id === stackId);
          await onUpdateStack(stackId, {
            meta_patch: { w: size.w, h: size.h },
            expected_revision: stack?.revision,
          });
        }}
        onAutoLayout={async (positions) => {
          await Promise.all(
            Object.entries(positions).map(([stackId, pos]) => {
              const stack = stacks.find((s) => s.id === stackId);
              return onUpdateStack(stackId, {
                meta_patch: { x: pos.x, y: pos.y },
                expected_revision: stack?.revision,
              });
            }),
          );
        }}
        onEdgeClick={(edgeId) => setModal({ kind: "link", id: edgeId })}
        onConnect={async (sourceId, targetId, handles) => {
          await runBusy(() => onConnectStacks(sourceId, targetId, handles));
        }}
        onConnectToCanvas={async (sourceId, position, handles) => {
          await runBusy(async () => {
            const created = await onCreateStack({
              type_key: types[0]?.key ?? "development",
              title: "New stack",
              meta: { x: Math.round(position.x), y: Math.round(position.y) },
            });
            if (!created) return;
            await onConnectStacks(sourceId, created.id, handles);
            toast.success("Created and connected a new stack");
          });
        }}
      />

      {(creatingStack || creatingChildOf !== null) && (
        <Dialog
          title={creatingChildOf ? "New Child Stack" : "New Activity Stack"}
          onClose={() => {
            setCreatingChildOf(null);
            setNewStackParentId("");
            onCloseCreateStack();
          }}
        >
          <div className="space-y-4">
            <Field label="Type">
              <DropdownSelect
                controlWidth="fill"
                controlSize="regular"
                ariaLabel="Stack type"
                leading={stackTypeOptions.find((o) => o.value === newStackType)?.leading}
                label={typeMap.get(newStackType)?.label ?? newStackType}
                value={newStackType}
                onSelect={setNewStackType}
                options={stackTypeOptions}
              />
            </Field>
            <Field label="Title">
              <Input
                value={newStackTitle}
                onChange={(e) => setNewStackTitle(e.target.value)}
                placeholder="e.g. Auth v2 Rollout"
              />
            </Field>
            <Field label="Parent">
              {(() => {
                const parentOptions: { value: string; label: string; leading?: ReactNode }[] = [
                  { value: "", label: "None (top-level)" },
                  ...stackPool.map((s) => ({
                    value: s.id,
                    label: s.title,
                    leading: <Layers className="h-3.5 w-3.5 text-content-muted" />,
                  })),
                ];
                const selectedParent = parentOptions.find((o) => o.value === newStackParentId);
                return (
                  <DropdownSelect
                    controlWidth="fill"
                    controlSize="regular"
                    ariaLabel="Parent stack"
                    leading={selectedParent?.leading}
                    label={selectedParent?.label ?? "None (top-level)"}
                    value={newStackParentId}
                    onSelect={setNewStackParentId}
                    options={parentOptions}
                  />
                );
              })()}
            </Field>
            <div className="flex justify-end gap-2">
              <UiButton
                type="button"
                action="cancel"
                variant="ghost"
                disabled={busy}
                onClick={() => {
                  setCreatingChildOf(null);
                  setNewStackParentId("");
                  onCloseCreateStack();
                }}
              >
                Cancel
              </UiButton>
              <UiButton
                type="button"
                action="add"
                variant="primary"
                disabled={busy || !newStackTitle.trim()}
                onClick={async () => {
                  const ok = await runBusy(() =>
                    onCreateStack({
                      type_key: newStackType,
                      title: newStackTitle.trim(),
                      ...(newStackParentId ? { meta: { parent_id: newStackParentId } } : {}),
                    }),
                  );
                  if (ok) {
                    setNewStackTitle("");
                    setNewStackParentId("");
                    setCreatingChildOf(null);
                    onCloseCreateStack();
                  }
                }}
              >
                Create
              </UiButton>
            </div>
          </div>
        </Dialog>
      )}

      {activeStack && (
        <TabbedDialog
          title={activeStack.title}
          tabs={[
            { id: "content", label: "Content" },
            { id: "overview", label: "Overview" },
            { id: "steps", label: `Related (${activeStackSteps.length})` },
            { id: "meta", label: "Metadata" },
          ]}
          selectedTab={stackTab}
          onSelectTab={setStackTab}
          tabsAriaLabel="Node sections"
          onClose={() => {
            setContentEditing(false);
            setModal(null);
          }}
        >
          {stackTab === "content" && (() => {
            const rawContent =
              typeof activeStack.meta?.content === "string"
                ? activeStack.meta.content
                : "";
            const saveContent = async () => {
              const ok = await runBusy(() =>
                onUpdateStack(activeStack.id, {
                  meta_patch: { content: contentDraft },
                  expected_revision: activeStack.revision,
                }),
              );
              if (ok) setContentEditing(false);
            };
            return (
              <div className="space-y-3">
                <div className="flex items-center justify-between gap-2">
                  <span className="font-utility text-compact text-content-muted">
                    {contentEditing ? "Editing Markdown" : "Markdown"}
                  </span>
                  <InlineEditActions
                    label="content"
                    editing={contentEditing}
                    saving={busy}
                    onEdit={() => {
                      setContentDraft(rawContent);
                      setContentEditing(true);
                    }}
                    onCancel={() => {
                      setContentDraft(rawContent);
                      setContentEditing(false);
                    }}
                    onSave={() => void saveContent()}
                  />
                </div>
                {contentEditing ? (
                  <Textarea
                    value={contentDraft}
                    onChange={(e) => setContentDraft(e.target.value)}
                    rows={10}
                    autoFocus
                    disabled={busy}
                    placeholder="Write Markdown content…"
                    aria-label="Stack content"
                    controlSize="regular"
                    onKeyDown={(e) => {
                      if (e.key === "Escape" && !e.nativeEvent.isComposing) {
                        e.preventDefault();
                        setContentDraft(rawContent);
                        setContentEditing(false);
                        return;
                      }
                      if (
                        e.key === "Enter" &&
                        (e.metaKey || e.ctrlKey) &&
                        !e.nativeEvent.isComposing
                      ) {
                        e.preventDefault();
                        void saveContent();
                      }
                    }}
                  />
                ) : rawContent.trim() ? (
                  <div className="font-reading text-regular text-content-primary">
                    <MarkdownRenderer content={rawContent} />
                  </div>
                ) : (
                  <p className="font-utility text-compact text-content-muted">
                    No content yet. Click Edit to write Markdown.
                  </p>
                )}
              </div>
            );
          })()}

          {stackTab === "overview" && (
            <div className="space-y-4">
              <div className="space-y-2">
                <PropertyRow label="Title">
                  <Input
                    controlSize="compact"
                    value={titleDraft ?? activeStack.title}
                    onChange={(e) => setTitleDraft(e.target.value)}
                    onBlur={async () => {
                      const next = titleDraft?.trim();
                      if (next && next !== activeStack.title) {
                        const ok = await runBusy(() =>
                          onUpdateStack(activeStack.id, {
                            title: next,
                            expected_revision: activeStack.revision,
                          }),
                        );
                        if (ok) setTitleDraft(null);
                      } else {
                        setTitleDraft(null);
                      }
                    }}
                  />
                </PropertyRow>
                <PropertyRow label="Type">
                  <DropdownSelect
                    controlSize="compact"
                    controlWidth="content"
                    ariaLabel="Stack type"
                    leading={stackTypeOptions.find((o) => o.value === activeStack.type_key)?.leading}
                    label={typeMap.get(activeStack.type_key)?.label ?? activeStack.type_key}
                    value={activeStack.type_key}
                    onSelect={async (type_key) => {
                      await runBusy(() =>
                        onUpdateStack(activeStack.id, {
                          type_key,
                          expected_revision: activeStack.revision,
                        }),
                      );
                    }}
                    options={stackTypeOptions}
                  />
                </PropertyRow>
                <PropertyRow label="Status">
                  <DropdownSelect
                    controlSize="compact"
                    controlWidth="content"
                    ariaLabel="Stack status"
                    leading={STATUS_OPTIONS.find((o) => o.value === activeStack.status)?.leading}
                    label={activeStack.status}
                    value={activeStack.status}
                    onSelect={async (status) => {
                      await runBusy(() =>
                        onUpdateStack(activeStack.id, {
                          status,
                          meta_patch: { status },
                          expected_revision: activeStack.revision,
                        }),
                      );
                    }}
                    options={STATUS_OPTIONS}
                  />
                </PropertyRow>
                <PropertyRow label="Shape">
                  <DropdownSelect
                    controlSize="compact"
                    controlWidth="content"
                    ariaLabel="Node shape"
                    leading={
                      SHAPE_OPTIONS.find((o) => o.value === activeStack.meta?.shape)?.leading ??
                      SHAPE_OPTIONS[0].leading
                    }
                    label={
                      SHAPE_OPTIONS.find((o) => o.value === activeStack.meta?.shape)?.label ??
                      "Badge"
                    }
                    value={
                      typeof activeStack.meta?.shape === "string"
                        ? activeStack.meta.shape
                        : "badge"
                    }
                    onSelect={async (shape) => {
                      await runBusy(() =>
                        onUpdateStack(activeStack.id, {
                          meta_patch: { shape },
                          expected_revision: activeStack.revision,
                        }),
                      );
                    }}
                    options={SHAPE_OPTIONS}
                  />
                </PropertyRow>
                <PropertyRow label="Parent">
                  {(() => {
                    const currentParentId =
                      typeof activeStack.meta?.parent_id === "string"
                        ? activeStack.meta.parent_id
                        : "";
                    const excluded = new Set<string>([activeStack.id]);
                    const queue = [activeStack.id];
                    while (queue.length > 0) {
                      const curr = queue.pop()!;
                      for (const candidate of stackPool) {
                        if (
                          !excluded.has(candidate.id) &&
                          candidate.meta?.parent_id === curr
                        ) {
                          excluded.add(candidate.id);
                          queue.push(candidate.id);
                        }
                      }
                    }
                    const parentOptions: { value: string; label: string; leading?: ReactNode }[] = [
                      {
                        value: "",
                        label: "None (top-level)",
                      },
                      ...stackPool
                        .filter((s) => !excluded.has(s.id))
                        .map((s) => ({
                          value: s.id,
                          label: s.title,
                          leading: <Layers className="h-3.5 w-3.5 text-content-muted" />,
                        })),
                    ];
                    const selectedParent = parentOptions.find(
                      (o) => o.value === currentParentId,
                    );
                    return (
                      <DropdownSelect
                        controlSize="compact"
                        controlWidth="content"
                        ariaLabel="Parent stack"
                        leading={selectedParent?.leading}
                        label={selectedParent?.label ?? "None (top-level)"}
                        value={currentParentId}
                        onSelect={async (nextParentId) => {
                          await runBusy(() =>
                            onUpdateStack(activeStack.id, {
                              meta_patch: {
                                parent_id: nextParentId || null,
                                x: null,
                                y: null,
                              },
                              expected_revision: activeStack.revision,
                            }),
                          );
                        }}
                        options={parentOptions}
                      />
                    );
                  })()}
                </PropertyRow>
                <PropertyRow label="Icon">
                  {(() => {
                    const currentIcon =
                      typeof activeStack.meta?.icon === "string" ? activeStack.meta.icon : "";
                    const isPreset = ICON_PRESET_OPTIONS.some((o) => o.value === currentIcon);
                    const TypeDefaultIcon =
                      stackTypeIcon(typeMap.get(activeStack.type_key)?.icon) ?? Layers;
                    const presetOpt = ICON_PRESET_OPTIONS.find((o) => o.value === currentIcon);
                    const dropdownOptions = [
                      {
                        value: "",
                        label: "Default",
                        leading: <TypeDefaultIcon className="h-3.5 w-3.5 text-content-muted" />,
                      },
                      ...ICON_PRESET_OPTIONS.map((opt) => {
                        const Icon = opt.icon;
                        return {
                          value: opt.value,
                          label: opt.label,
                          leading: <Icon className="h-3.5 w-3.5 text-content-muted" />,
                        };
                      }),
                    ];
                    const activeLeading = presetOpt ? (
                      <presetOpt.icon className="h-3.5 w-3.5 text-content-primary" />
                    ) : currentIcon ? (
                      <span className="text-compact leading-none">{currentIcon}</span>
                    ) : (
                      <TypeDefaultIcon className="h-3.5 w-3.5 text-content-primary" />
                    );
                    return (
                      <div className="flex items-center gap-2">
                        <DropdownSelect
                          content="icon"
                          controlSize="compact"
                          ariaLabel={
                            presetOpt
                              ? `Icon: ${presetOpt.label}`
                              : currentIcon
                                ? `Icon: ${currentIcon}`
                                : "Icon: Default"
                          }
                          leading={activeLeading}
                          label={presetOpt?.label ?? "Default"}
                          value={isPreset ? currentIcon : ""}
                          onSelect={async (icon) => {
                            setIconDraft(null);
                            await runBusy(() =>
                              onUpdateStack(activeStack.id, {
                                meta_patch: { icon: icon || null },
                                expected_revision: activeStack.revision,
                              }),
                            );
                          }}
                          options={dropdownOptions}
                        />
                        <Input
                          controlSize="compact"
                          value={iconDraft ?? (isPreset ? "" : currentIcon)}
                          placeholder="Emoji"
                          aria-label="Custom emoji icon"
                          className="min-w-0 flex-1"
                          onChange={(e) => setIconDraft(e.target.value)}
                          onBlur={async () => {
                            if (iconDraft === null) return;
                            const next = iconDraft.trim();
                            const ok = await runBusy(() =>
                              onUpdateStack(activeStack.id, {
                                meta_patch: { icon: next || null },
                                expected_revision: activeStack.revision,
                              }),
                            );
                            if (ok) setIconDraft(null);
                          }}
                        />
                      </div>
                    );
                  })()}
                </PropertyRow>
                <PropertyRow label="Updated">
                  <span className="inline-flex items-center gap-1 text-compact text-content-secondary">
                    {activeStack.updated_by_type === "bot" ? (
                      <Bot className="h-3.5 w-3.5 text-accent-300" />
                    ) : (
                      <UserRound className="h-3.5 w-3.5 text-content-muted" />
                    )}
                    {activeStack.updated_by_type} · v{activeStack.revision}
                  </span>
                </PropertyRow>
              </div>

              <div className="flex items-center justify-between border-t border-control/50 pt-3">
                <Badge tone={statusToTone(activeStack.status)}>{activeStack.status}</Badge>
                {confirmDeleteStackId === activeStack.id ? (
                  <div className="flex items-center gap-2">
                    <span className="text-minimal text-danger-300">Delete this stack?</span>
                    <UiButton
                      type="button"
                      action="cancel"
                      variant="ghost"
                      controlSize="compact"
                      onClick={() => setConfirmDeleteStackId(null)}
                    >
                      Cancel
                    </UiButton>
                    <UiButton
                      type="button"
                      action="delete"
                      variant="danger"
                      controlSize="compact"
                      disabled={busy}
                      onClick={async () => {
                        const ok = await runBusy(() => onDeleteStack(activeStack.id));
                        if (ok) {
                          setConfirmDeleteStackId(null);
                          setModal(null);
                        }
                      }}
                    >
                      <Trash2 className="h-3.5 w-3.5" />
                      Confirm delete
                    </UiButton>
                  </div>
                ) : (
                  <UiButton
                    type="button"
                    action="delete"
                    variant="danger"
                    controlSize="compact"
                    onClick={() => setConfirmDeleteStackId(activeStack.id)}
                  >
                    <Trash2 className="h-3.5 w-3.5" />
                    Delete Stack
                  </UiButton>
                )}
              </div>
            </div>
          )}

          {stackTab === "steps" && (() => {
            const rawQuery = relatedQuery.trim();
            const q = rawQuery.toLowerCase();
            const attachedIds = new Set(activeStackSteps.map((s) => s.target_id));

            type PickerCandidate = {
              id: string;
              node_kind: string;
              target_id: string;
              title: string;
              badge: string;
              searchText: string;
            };

            const candidates: PickerCandidate[] = [];
            for (const artifact of pickerArtifacts) {
              if (attachedIds.has(artifact.uri)) continue;
              const title = artifact.title || artifact.path || artifact.artifact_id;
              candidates.push({
                id: `artifact:${artifact.artifact_id}`,
                node_kind: "artifact",
                target_id: artifact.uri,
                title,
                badge: "artifact",
                searchText: `${title} ${artifact.path ?? ""} ${artifact.uri}`.toLowerCase(),
              });
            }
            for (const note of annotationSurface?.notes ?? []) {
              const targetUri = `cheers:annotation/${note.id}`;
              if (attachedIds.has(targetUri)) continue;
              const title = note.label || note.note.trim().slice(0, 48) || `annotation:${note.id.slice(0, 8)}`;
              candidates.push({
                id: `annotation:${note.id}`,
                node_kind: "note",
                target_id: targetUri,
                title,
                badge: "annotation",
                searchText: `${title} ${note.note} ${targetUri}`.toLowerCase(),
              });
            }
            for (const stack of stackPool) {
              if (stack.id === activeStack.id) continue;
              const targetUri = `cheers:stack/${stack.id}`;
              if (attachedIds.has(targetUri)) continue;
              const typeLabel = typeMap.get(stack.type_key)?.label ?? stack.type_key;
              candidates.push({
                id: `stack:${stack.id}`,
                node_kind: "stack",
                target_id: targetUri,
                title: stack.title,
                badge: "stack",
                searchText: `${stack.title} ${typeLabel} ${stack.status} ${targetUri}`.toLowerCase(),
              });
            }

            const matchingCandidates = q
              ? candidates.filter((c) => c.searchText.includes(q)).slice(0, 12)
              : [];

            const inferFromInput = (raw: string): { node_kind: string; target_id: string; title_override?: string } => {
              const trimmed = raw.trim();
              if (trimmed.startsWith("cheers:")) {
                const body = trimmed.slice("cheers:".length);
                const [prefix, rest = ""] = body.split("/", 2);
                const loc = parseLocator(trimmed);
                if (loc?.kind === "artifact") {
                  return { node_kind: "artifact", target_id: trimmed, title_override: stepTitle.trim() || undefined };
                }
                if (loc?.kind === "desk") {
                  return { node_kind: "artifact", target_id: trimmed, title_override: stepTitle.trim() || loc.path };
                }
                if (loc?.kind === "msg") {
                  return { node_kind: "message", target_id: trimmed, title_override: stepTitle.trim() || undefined };
                }
                if (prefix === "annotation" && rest) {
                  return { node_kind: "note", target_id: trimmed, title_override: stepTitle.trim() || `annotation:${rest.slice(0, 8)}` };
                }
                if (prefix === "session" && rest) {
                  return { node_kind: "session", target_id: trimmed, title_override: stepTitle.trim() || `session:${rest.slice(0, 8)}` };
                }
                if (prefix === "discussion" && rest) {
                  return { node_kind: "discussion", target_id: trimmed, title_override: stepTitle.trim() || `discussion:${rest.slice(0, 8)}` };
                }
                return { node_kind: stepKind, target_id: trimmed, title_override: stepTitle.trim() || trimmed };
              }
              return {
                node_kind: stepKind,
                target_id: trimmed || `item-${Date.now()}`,
                title_override: stepTitle.trim() || (trimmed || undefined),
              };
            };

            const attachDropped = async (dataTransfer: DataTransfer) => {
              const item = readCheersDragItem(dataTransfer);
              if (!item) return;
              const uri =
                contextItemLocator(item) ??
                (item.kind === "annotation" && typeof item.params.annotation_id === "string"
                  ? `cheers:annotation/${item.params.annotation_id}`
                  : item.id);
              const kind =
                item.kind === "file"
                  ? "artifact"
                  : item.kind === "message"
                    ? "message"
                    : item.kind === "sessions"
                      ? "session"
                      : "note";
              await runBusy(() =>
                onAttachNode(activeStack.id, {
                  node_kind: kind,
                  target_id: uri,
                  title_override: item.label || undefined,
                }),
              );
            };

            return (
              <div
                className={cn(
                  "space-y-3 rounded-sm transition-colors",
                  relatedDropActive && "bg-selected/15 p-2 ring-1 ring-inset ring-accent-400/60",
                )}
                onDragOver={(e) => {
                  if (!hasCheersDragData(e.dataTransfer)) return;
                  e.preventDefault();
                  e.dataTransfer.dropEffect = "copy";
                  if (!relatedDropActive) setRelatedDropActive(true);
                }}
                onDragLeave={(e) => {
                  if (e.currentTarget.contains(e.relatedTarget as Node | null)) return;
                  setRelatedDropActive(false);
                }}
                onDrop={(e) => {
                  if (!hasCheersDragData(e.dataTransfer)) return;
                  e.preventDefault();
                  setRelatedDropActive(false);
                  void attachDropped(e.dataTransfer);
                }}
              >
                <SearchInput
                  controlSize="compact"
                  aria-label="Search resources to add"
                  placeholder="Search artifacts, annotations, stacks, or paste cheers: URI…"
                  value={relatedQuery}
                  onChange={(e) => setRelatedQuery(e.target.value)}
                  onKeyDown={(e) => {
                    if (e.key === "Enter" && rawQuery.startsWith("cheers:") && !busy) {
                      e.preventDefault();
                      const payload = inferFromInput(rawQuery);
                      void runBusy(() => onAttachNode(activeStack.id, payload)).then((ok) => {
                        if (ok) setRelatedQuery("");
                      });
                    }
                  }}
                />

                {q.length > 0 && (
                  <div className="space-y-2 rounded-sm bg-control/20 p-2">
                    <div className="flex items-center justify-between gap-2 px-1">
                      <span className="font-utility text-minimal text-content-muted">
                        {pickerLoading
                          ? "Searching resources…"
                          : matchingCandidates.length > 0
                            ? `${matchingCandidates.length} matching resource${matchingCandidates.length === 1 ? "" : "s"}`
                            : "No matching resources"}
                      </span>
                      {rawQuery.startsWith("cheers:") && !attachedIds.has(rawQuery) && (
                        <UiButton
                          type="button"
                          action="add"
                          variant="secondary"
                          controlSize="compact"
                          disabled={busy}
                          onClick={() => {
                            const payload = inferFromInput(rawQuery);
                            void runBusy(() => onAttachNode(activeStack.id, payload)).then((ok) => {
                              if (ok) setRelatedQuery("");
                            });
                          }}
                        >
                          <Plus className="h-3.5 w-3.5" />
                          Link URI
                        </UiButton>
                      )}
                    </div>
                    {matchingCandidates.length > 0 && (
                      <ItemList
                        presentationLevel="medium"
                        controlSize="compact"
                        aria-label="Matching resources"
                      >
                        {matchingCandidates.map((cand) => (
                          <OperationsItem
                            key={cand.id}
                            leading={
                              cand.node_kind === "artifact" ? (
                                <FileText className="h-3.5 w-3.5 text-content-muted" />
                              ) : cand.node_kind === "stack" ? (
                                <Layers className="h-3.5 w-3.5 text-content-muted" />
                              ) : (
                                <MessageSquare className="h-3.5 w-3.5 text-content-muted" />
                              )
                            }
                            title={cand.title}
                            trailing={
                              <div className="flex items-center gap-2">
                                <Badge tone="neutral">{cand.badge}</Badge>
                                <UiButton
                                  type="button"
                                  action="add"
                                  variant="secondary"
                                  controlSize="compact"
                                  disabled={busy}
                                  onClick={() => {
                                    void runBusy(() =>
                                      onAttachNode(activeStack.id, {
                                        node_kind: cand.node_kind,
                                        target_id: cand.target_id,
                                        title_override: cand.title,
                                      }),
                                    ).then((ok) => {
                                      if (ok) setRelatedQuery("");
                                    });
                                  }}
                                >
                                  <Plus className="h-3.5 w-3.5" />
                                  Add
                                </UiButton>
                              </div>
                            }
                          />
                        ))}
                      </ItemList>
                    )}
                  </div>
                )}

                {activeStackSteps.length === 0 ? (
                  <p className="font-utility text-compact text-content-muted">
                    No related items yet. Search above, paste a cheers: URI, or drag any item here.
                  </p>
                ) : (
                  <ItemList presentationLevel="medium" controlSize="compact" aria-label="Related items">
                    {activeStackSteps.map((step, idx) => (
                      <ItemGroup
                        key={step.id}
                        onContextMenu={(event) => {
                          event.preventDefault();
                          event.stopPropagation();
                          const contextItem = locatorToContextItem(
                            step.target_id,
                            step.title_override || undefined,
                          );
                          openContextMenu({
                            anchor: pointRect(event.clientX, event.clientY),
                            source: "pointer",
                            actions: [
                              ...(channelId && contextItem
                                ? [
                                    {
                                      id: "add-related-to-context",
                                      label: "Add to context",
                                      icon: <Plus className="h-4 w-4" />,
                                      group: "primary" as const,
                                      run: () => {
                                        useContextPickStore.getState().add(channelId, contextItem);
                                        toast.success(`Added "${contextItem.label}" to context`);
                                      },
                                    },
                                  ]
                                : []),
                              {
                                id: "copy-related-link",
                                label: "Copy link",
                                icon: <Link2 className="h-4 w-4" />,
                                group: "secondary",
                                run: () => {
                                  void navigator.clipboard?.writeText(step.target_id);
                                  toast.success(`Copied ${step.target_id}`);
                                },
                              },
                              {
                                id: "remove-related",
                                label: "Remove",
                                icon: <Trash2 className="h-4 w-4" />,
                                group: "danger",
                                disabled: busy,
                                run: () => {
                                  void runBusy(() => onDetachNode(activeStack.id, step.id));
                                },
                              },
                            ],
                          });
                        }}
                      >
                        <OperationsItem
                          containerRole="presentation"
                          leading={
                            <span className="font-code text-minimal text-content-muted">
                              {String(idx + 1).padStart(2, "0")}
                            </span>
                          }
                          title={step.title_override || step.target_id}
                          trailing={
                            <div className="flex items-center gap-2">
                              <Badge tone={step.attribution_source === "auto" ? "accent" : "neutral"}>
                                {step.node_kind}
                              </Badge>
                              <IconButton
                                label="Remove related item"
                                controlSize="compact"
                                disabled={busy}
                                onClick={() => void runBusy(() => onDetachNode(activeStack.id, step.id))}
                              >
                                <Trash2 className="h-3.5 w-3.5" />
                              </IconButton>
                            </div>
                          }
                        />
                      </ItemGroup>
                    ))}
                  </ItemList>
                )}

                <div className="flex flex-wrap items-center gap-2 border-t border-control/50 pt-3">
                  <Input
                    controlSize="compact"
                    value={stepTarget}
                    onChange={(e) => setStepTarget(e.target.value)}
                    placeholder="Paste cheers: URI or note…"
                    className="min-w-44 flex-1"
                    onKeyDown={(e) => {
                      if (e.key === "Enter" && (stepTarget.trim() || stepTitle.trim()) && !busy) {
                        e.preventDefault();
                        const payload = inferFromInput(stepTarget);
                        void runBusy(() => onAttachNode(activeStack.id, payload)).then((ok) => {
                          if (ok) {
                            setStepTarget("");
                            setStepTitle("");
                          }
                        });
                      }
                    }}
                  />
                  <UiButton
                    type="button"
                    action="add"
                    variant="secondary"
                    controlSize="compact"
                    disabled={busy || (!stepTarget.trim() && !stepTitle.trim())}
                    onClick={async () => {
                      const payload = inferFromInput(stepTarget);
                      const ok = await runBusy(() => onAttachNode(activeStack.id, payload));
                      if (ok) {
                        setStepTarget("");
                        setStepTitle("");
                      }
                    }}
                  >
                    <Plus className="h-3.5 w-3.5" />
                    Add
                  </UiButton>
                </div>
              </div>
            );
          })()}

          {stackTab === "meta" && (
            <div className="space-y-2">
              {Array.from(
                new Set([
                  "status",
                  "content",
                  "created_at",
                  "due_date",
                  ...(typeMap.get(activeStack.type_key)?.recommended_meta_keys ?? [
                    "owner",
                    "priority",
                    "tags",
                    "summary",
                  ]),
                  ...Object.keys(activeStack.meta ?? {}),
                ]),
              ).map((key) => {
                const rawExisting =
                  key === "status"
                    ? activeStack.status
                    : key === "created_at"
                      ? (activeStack.meta?.created_at ?? activeStack.created_at)
                      : activeStack.meta?.[key];
                const val = metaDrafts[key] ?? formatMetaValue(rawExisting);
                if (key === "created_at" || key === "due_date" || key === "datetime") {
                  const isoValue = typeof rawExisting === "string" ? rawExisting : null;
                  return (
                    <PropertyRow key={key} label={key}>
                      <DateTimePicker
                        controlSize="compact"
                        ariaLabel={`Metadata ${key}`}
                        placeholder={`Set ${key}…`}
                        value={isoValue}
                        disabled={busy}
                        onChange={(nextIso) => {
                          void runBusy(() =>
                            onUpdateStack(activeStack.id, {
                              meta_patch: { [key]: nextIso },
                              expected_revision: activeStack.revision,
                            }),
                          );
                        }}
                      />
                    </PropertyRow>
                  );
                }
                if (key === "status") {
                  const statusValue = val || activeStack.status;
                  return (
                    <PropertyRow key={key} label={key}>
                      <DropdownSelect
                        controlSize="compact"
                        controlWidth="content"
                        ariaLabel="Metadata status"
                        leading={STATUS_OPTIONS.find((o) => o.value === statusValue)?.leading}
                        label={statusValue}
                        value={statusValue}
                        onSelect={async (status) => {
                          await onUpdateStack(activeStack.id, {
                            status,
                            meta_patch: { status },
                            expected_revision: activeStack.revision,
                          });
                        }}
                        options={STATUS_OPTIONS}
                      />
                    </PropertyRow>
                  );
                }
                if (key === "priority") {
                  return (
                    <PropertyRow key={key} label={key}>
                      <DropdownSelect
                        controlSize="compact"
                        controlWidth="content"
                        ariaLabel="Metadata priority"
                        leading={PRIORITY_OPTIONS.find((o) => o.value === val)?.leading}
                        label={val || "Select priority"}
                        value={val}
                        onSelect={async (priority) => {
                          await onUpdateStack(activeStack.id, {
                            meta_patch: { priority },
                            expected_revision: activeStack.revision,
                          });
                        }}
                        options={PRIORITY_OPTIONS}
                      />
                    </PropertyRow>
                  );
                }
                if (key === "severity") {
                  return (
                    <PropertyRow key={key} label={key}>
                      <DropdownSelect
                        controlSize="compact"
                        controlWidth="content"
                        ariaLabel="Metadata severity"
                        leading={SEVERITY_OPTIONS.find((o) => o.value === val)?.leading}
                        label={val || "Select severity"}
                        value={val}
                        onSelect={async (severity) => {
                          await onUpdateStack(activeStack.id, {
                            meta_patch: { severity },
                            expected_revision: activeStack.revision,
                          });
                        }}
                        options={SEVERITY_OPTIONS}
                      />
                    </PropertyRow>
                  );
                }
                if ((key === "owner" || key === "reviewer") && ownerOptions.length > 0) {
                  return (
                    <PropertyRow key={key} label={key}>
                      <DropdownSelect
                        controlSize="compact"
                        controlWidth="content"
                        ariaLabel={`Metadata ${key}`}
                        leading={ownerOptions.find((o) => o.value === val)?.leading}
                        label={val || `Select ${key}`}
                        value={val}
                        onSelect={async (nextVal) => {
                          await onUpdateStack(activeStack.id, {
                            meta_patch: { [key]: nextVal },
                            expected_revision: activeStack.revision,
                          });
                        }}
                        options={ownerOptions}
                      />
                    </PropertyRow>
                  );
                }
                return (
                  <PropertyRow key={key} label={key}>
                    <Input
                      controlSize="compact"
                      value={val}
                      placeholder={key === "tags" ? "tag1, tag2" : `Set ${key}…`}
                      onChange={(e) =>
                        setMetaDrafts((d) => ({ ...d, [key]: e.target.value }))
                      }
                      onBlur={async () => {
                        const existingFormatted = formatMetaValue(rawExisting).trim();
                        if (metaDrafts[key] === undefined) return;
                        const raw = metaDrafts[key].trim();
                        if (raw === existingFormatted) return;
                        let parsed: unknown;
                        if (key === "tags") {
                          parsed = raw.split(",").map((s) => s.trim()).filter(Boolean);
                        } else if (!raw) {
                          parsed = null;
                        } else if (typeof rawExisting === "number") {
                          const num = Number(raw);
                          parsed = Number.isFinite(num) ? num : raw;
                        } else if (typeof rawExisting === "boolean") {
                          parsed = raw === "true" ? true : raw === "false" ? false : raw;
                        } else if (typeof rawExisting === "object" && rawExisting !== null) {
                          try {
                            parsed = JSON.parse(raw);
                          } catch {
                            parsed = raw;
                          }
                        } else {
                          parsed = raw;
                        }
                        const ok = await runBusy(() =>
                          onUpdateStack(activeStack.id, {
                            meta_patch: { [key]: parsed },
                            expected_revision: activeStack.revision,
                          }),
                        );
                        if (ok) {
                          setMetaDrafts((d) => {
                            const next = { ...d };
                            delete next[key];
                            return next;
                          });
                        }
                      }}
                    />
                  </PropertyRow>
                );
              })}

              <div className="flex flex-wrap items-center gap-2 border-t border-control/50 pt-3">
                <div className="w-28">
                  <Input
                    controlSize="compact"
                    value={newMetaKey}
                    onChange={(e) => setNewMetaKey(e.target.value)}
                    placeholder="Custom key"
                  />
                </div>
                <Input
                  controlSize="compact"
                  value={newMetaVal}
                  onChange={(e) => setNewMetaVal(e.target.value)}
                  placeholder="Value"
                  className="min-w-28 flex-1"
                />
                <UiButton
                  type="button"
                  action="add"
                  variant="secondary"
                  controlSize="compact"
                  disabled={busy || !newMetaKey.trim()}
                  onClick={async () => {
                    const key = newMetaKey.trim();
                    const ok = await runBusy(() =>
                      onUpdateStack(activeStack.id, {
                        meta_patch: { [key]: newMetaVal.trim() },
                        expected_revision: activeStack.revision,
                      }),
                    );
                    if (ok) {
                      setMetaDrafts((d) => {
                        const next = { ...d };
                        delete next[key];
                        return next;
                      });
                      setNewMetaKey("");
                      setNewMetaVal("");
                    }
                  }}
                >
                  Add KV
                </UiButton>
              </div>
            </div>
          )}
        </TabbedDialog>
      )}

      {activeEdge && (
        <Dialog title="Connection" onClose={() => setModal(null)}>
          <div className="space-y-4">
            <div className="flex flex-wrap items-center gap-2 text-compact text-content-primary">
              <span>
                {stackPool.find((s) => s.id === activeEdge.sourceId)?.title ?? activeEdge.sourceId}
              </span>
              <span className="text-content-muted">→</span>
              <span>
                {stackPool.find((s) => s.id === activeEdge.targetId)?.title ?? activeEdge.targetId}
              </span>
            </div>
            <div className="flex justify-end">
              <UiButton
                type="button"
                action="delete"
                variant="danger"
                controlSize="compact"
                disabled={busy}
                onClick={async () => {
                  const ok = await runBusy(() => onDeleteLink(activeEdge.id));
                  if (ok) setModal(null);
                }}
              >
                <Trash2 className="h-3.5 w-3.5" />
                Remove Link
              </UiButton>
            </div>
          </div>
        </Dialog>
      )}
      {tagTargetUri && (
        <TagPickerDialog
          targetUri={tagTargetUri}
          title="Tag activity stack"
          onClose={() => setTagTargetUri(null)}
        />
      )}
    </div>
  );
}
