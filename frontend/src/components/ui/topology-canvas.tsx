import { useCallback, useEffect, useMemo, useRef, useState, type MouseEvent as ReactMouseEvent, type ReactNode } from "react";
import {
  Background,
  BackgroundVariant,
  ConnectionLineType,
  ConnectionMode,
  Handle,
  MarkerType,
  NodeResizer,
  Position,
  ReactFlow,
  ReactFlowProvider,
  useNodesState,
  useReactFlow,
  type Connection,
  type Edge,
  type Node,
  type NodeProps,
  type OnConnectEnd,
} from "@xyflow/react";
import "@xyflow/react/dist/style.css";
import {
  GitBranch,
  Layers,
  LayoutGrid,
  RotateCcw,
  ZoomIn,
  ZoomOut,
  type LucideIcon,
} from "@/components/icons/actions/action-icons";
import { cn } from "@/lib/cn";
import type { BadgeTone } from "./badge";
import { Button } from "./button";
import { EmptyState } from "./empty-state";
import { IconButton } from "./icon-button";

export type TopologyNodeShape = "badge" | "card" | "outline";

export interface TopologyNode {
  id: string;
  label: string;
  tone?: BadgeTone;
  icon?: LucideIcon;
  /** Optional custom emoji or short text glyph when not using a Lucide icon. */
  customIcon?: string;
  shape?: TopologyNodeShape;
  /** Optional parent node ID for nested / sub-flow grouping. */
  parentId?: string;
  /** Renders the node as a container surface for child nodes. */
  isGroup?: boolean;
  /** Revealed when the node is resized to medium height (>= 56px). */
  subtitle?: string;
  /** Revealed when the node is resized to tall height (>= 96px). */
  summary?: string;
  x?: number;
  y?: number;
  w?: number;
  h?: number;
  hoverDetail?: ReactNode;
}

export interface TopologyEdge {
  id: string;
  sourceId: string;
  targetId: string;
  sourceHandle?: string;
  targetHandle?: string;
}

export interface TopologyCanvasProps {
  nodes: TopologyNode[];
  edges: TopologyEdge[];
  emptyTitle?: string;
  emptyHint?: string;
  onNodeClick?: (nodeId: string) => void;
  onNodeDoubleClick?: (nodeId: string) => void;
  onNodeContextMenu?: (
    nodeId: string,
    anchor: { x: number; y: number },
    selectedIds: string[],
  ) => void;
  onGroupSelected?: (nodeIds: string[]) => void | Promise<void>;
  onNodeMove?: (nodeId: string, pos: { x: number; y: number }) => void | Promise<void>;
  onNodeResize?: (nodeId: string, size: { w: number; h: number }) => void | Promise<void>;
  onAutoLayout?: (positions: Record<string, { x: number; y: number }>) => void | Promise<void>;
  onEdgeClick?: (edgeId: string) => void;
  onConnect?: (
    sourceId: string,
    targetId: string,
    handles?: { sourceHandle?: string | null; targetHandle?: string | null },
  ) => void | Promise<void>;
  /** Called when a connection is released on empty canvas instead of another node. */
  onConnectToCanvas?: (
    sourceId: string,
    position: { x: number; y: number },
    handles?: { sourceHandle?: string | null; targetHandle?: string | null },
  ) => void | Promise<void>;
  className?: string;
}

const NODE_W = 196;
const NODE_H = 38;
const GAP_X = 72;
const GAP_Y = 56;
const PAD_X = 28;
const PAD_Y = 28;
const COLS = 3;

const NODE_TONE_CLASSES: Record<BadgeTone, string> = {
  neutral: "bg-panel text-content-primary ring-1 ring-inset ring-control",
  accent: "bg-selected text-content-strong ring-1 ring-inset ring-accent-400/40",
  success: "bg-panel text-content-primary ring-1 ring-inset ring-success-400/45",
  warning: "bg-panel text-content-primary ring-1 ring-inset ring-warning-400/45",
  danger: "bg-panel text-content-primary ring-1 ring-inset ring-danger-400/45",
  info: "bg-panel text-content-primary ring-1 ring-inset ring-info-400/45",
  mention: "bg-panel text-content-primary ring-1 ring-inset ring-rose-400/45",
};

const NODE_DOT_CLASSES: Record<BadgeTone, string> = {
  neutral: "bg-content-muted",
  accent: "bg-accent-400",
  success: "bg-success-400",
  warning: "bg-warning-400",
  danger: "bg-danger-400",
  info: "bg-info-400",
  mention: "bg-rose-400",
};

type CheersFlowNodeData = {
  node: TopologyNode;
  connectable: boolean;
  resizable: boolean;
  onResizeCommit?: (nodeId: string, size: { w: number; h: number }) => void | Promise<void>;
};

type CheersFlowNode = Node<CheersFlowNodeData, "cheersNode">;

const HANDLE_CLASS =
  "!rounded-sm !border-0 !bg-accent-400/90 !opacity-0 group-hover/node:!opacity-100 !transition-opacity";
const HANDLE_STYLE = { width: 10, height: 10 };

function CheersTopologyNode({ data, selected, height }: NodeProps<CheersFlowNode>) {
  const { node, connectable, resizable, onResizeCommit } = data;
  const Icon = node.icon;
  const tone = node.tone ?? "neutral";
  const shape = node.shape ?? "badge";
  const liveHeight = typeof height === "number" ? height : (node.h ?? NODE_H);
  const showSubtitle = liveHeight >= 56 && Boolean(node.subtitle);
  const showSummary = !node.isGroup && liveHeight >= 96 && Boolean(node.summary);

  const isGroup = Boolean(node.isGroup);
  const surfaceClass = isGroup
    ? "bg-panel/35 text-content-secondary ring-1 ring-inset ring-control/80"
    : shape === "outline"
      ? "bg-canvas text-content-secondary ring-1 ring-inset ring-control"
      : shape === "card"
        ? cn(NODE_TONE_CLASSES[tone], "bg-panel/95 elevation-raised")
        : NODE_TONE_CLASSES[tone];

  return (
    <div className="group/node relative h-full w-full">
      {resizable && (
        <NodeResizer
          isVisible={Boolean(selected)}
          minWidth={120}
          minHeight={32}
          lineClassName="!border-accent-400/60"
          handleClassName="!h-2 !w-2 !rounded-sm !border-0 !bg-accent-400"
          onResizeEnd={(_event, params) => {
            void onResizeCommit?.(node.id, {
              w: Math.round(params.width),
              h: Math.round(params.height),
            });
          }}
        />
      )}

      {connectable && (
        <>
          <Handle id="top" type="target" position={Position.Top} style={HANDLE_STYLE} className={HANDLE_CLASS} />
          <Handle id="right" type="target" position={Position.Right} style={HANDLE_STYLE} className={HANDLE_CLASS} />
          <Handle id="bottom" type="target" position={Position.Bottom} style={HANDLE_STYLE} className={HANDLE_CLASS} />
          <Handle id="left" type="target" position={Position.Left} style={HANDLE_STYLE} className={HANDLE_CLASS} />
          <Handle
            id="top"
            type="source"
            position={Position.Top}
            style={HANDLE_STYLE}
            className={cn(HANDLE_CLASS, selected && "!opacity-100")}
          />
          <Handle
            id="right"
            type="source"
            position={Position.Right}
            style={HANDLE_STYLE}
            className={cn(HANDLE_CLASS, selected && "!opacity-100")}
          />
          <Handle
            id="bottom"
            type="source"
            position={Position.Bottom}
            style={HANDLE_STYLE}
            className={cn(HANDLE_CLASS, selected && "!opacity-100")}
          />
          <Handle
            id="left"
            type="source"
            position={Position.Left}
            style={HANDLE_STYLE}
            className={cn(HANDLE_CLASS, selected && "!opacity-100")}
          />
        </>
      )}

      <div
        className={cn(
          "flex h-full w-full flex-col overflow-hidden rounded-sm font-utility text-compact transition-colors",
          isGroup
            ? "justify-start px-3 pt-2"
            : showSubtitle || showSummary
              ? "justify-start gap-1 px-3 py-2"
              : "justify-center px-3",
          surfaceClass,
          selected && "ring-2 ring-inset ring-accent-400",
        )}
      >
        <div className="flex min-w-0 items-center gap-2">
          <span
            className={cn("h-2 w-2 shrink-0 rounded-sm", NODE_DOT_CLASSES[tone])}
            aria-hidden="true"
          />
          {node.customIcon ? (
            <span className="shrink-0 leading-none" aria-hidden="true">
              {node.customIcon}
            </span>
          ) : Icon ? (
            <Icon className="h-3.5 w-3.5 shrink-0 text-content-muted" aria-hidden="true" />
          ) : null}
          <span className="min-w-0 flex-1 truncate">{node.label}</span>
        </div>
        {showSubtitle && (
          <div className="truncate pl-4 font-code text-minimal text-content-muted">
            {node.subtitle}
          </div>
        )}
        {showSummary && (
          <div className="mt-1 min-h-0 flex-1 overflow-hidden pl-4 font-reading text-minimal text-content-secondary">
            {node.summary}
          </div>
        )}
      </div>
    </div>
  );
}

const NODE_TYPES = { cheersNode: CheersTopologyNode };

function TopologyToolbar({
  onAutoLayout,
  nodeCount,
  selectedCount,
  onGroupSelected,
}: {
  onAutoLayout?: () => void;
  nodeCount: number;
  selectedCount: number;
  onGroupSelected?: () => void;
}) {
  const { zoomIn, zoomOut, fitView } = useReactFlow();
  return (
    <div className="flex items-center justify-end gap-1 px-2 py-1">
      {onGroupSelected && selectedCount >= 2 && (
        <Button
          type="button"
          action="add"
          variant="secondary"
          controlSize="compact"
          onClick={onGroupSelected}
        >
          <Layers className="h-3.5 w-3.5" />
          Group ({selectedCount})
        </Button>
      )}
      {onAutoLayout && nodeCount > 1 && (
        <IconButton
          label="Auto layout"
          controlSize="compact"
          onClick={onAutoLayout}
        >
          <LayoutGrid className="h-3.5 w-3.5" />
        </IconButton>
      )}
      <IconButton
        label="Zoom out"
        controlSize="compact"
        onClick={() => void zoomOut({ duration: 150 })}
      >
        <ZoomOut className="h-3.5 w-3.5" />
      </IconButton>
      <IconButton
        label="Zoom in"
        controlSize="compact"
        onClick={() => void zoomIn({ duration: 150 })}
      >
        <ZoomIn className="h-3.5 w-3.5" />
      </IconButton>
      <IconButton
        label="Fit view"
        controlSize="compact"
        onClick={() => void fitView({ padding: 0.2, duration: 200 })}
      >
        <RotateCcw className="h-3.5 w-3.5" />
      </IconButton>
    </div>
  );
}

function sortParentsFirst(nodes: TopologyNode[]): TopologyNode[] {
  const byId = new Map(nodes.map((n) => [n.id, n]));
  const visited = new Set<string>();
  const visiting = new Set<string>();
  const ordered: TopologyNode[] = [];

  const visit = (node: TopologyNode) => {
    if (visited.has(node.id) || visiting.has(node.id)) return;
    visiting.add(node.id);
    if (node.parentId && node.parentId !== node.id) {
      if (byId.has(node.parentId)) {
        visit(byId.get(node.parentId)!);
      }
    }
    visiting.delete(node.id);
    visited.add(node.id);
    ordered.push(node);
  };

  for (const node of nodes) {
    visit(node);
  }
  return ordered;
}

function buildInitialNodes(
  nodes: TopologyNode[],
  connectable: boolean,
  resizable: boolean,
  onResizeCommit?: (nodeId: string, size: { w: number; h: number }) => void | Promise<void>,
): CheersFlowNode[] {
  const ordered = sortParentsFirst(nodes);
  const validIds = new Set(ordered.map((n) => n.id));
  const parentIds = new Set(
    ordered
      .map((n) => n.parentId)
      .filter((id): id is string => Boolean(id && validIds.has(id))),
  );
  const childIndexByParent = new Map<string, number>();

  return ordered.map((node, index) => {
    const validParentId =
      node.parentId && node.parentId !== node.id && validIds.has(node.parentId)
        ? node.parentId
        : undefined;
    const isGroup = Boolean(node.isGroup || parentIds.has(node.id));
    const col = index % COLS;
    const row = Math.floor(index / COLS);
    const defaultChildIdx = validParentId
      ? (childIndexByParent.get(validParentId) ?? 0)
      : 0;
    if (validParentId) {
      childIndexByParent.set(validParentId, defaultChildIdx + 1);
    }
    const defaultX = validParentId
      ? 20
      : PAD_X + col * (NODE_W + GAP_X);
    const defaultY = validParentId
      ? 40 + defaultChildIdx * (NODE_H + 16)
      : PAD_Y + row * (NODE_H + GAP_Y);
    const defaultW = isGroup ? Math.max(NODE_W + 40, 260) : NODE_W;
    const defaultH = isGroup ? 160 : NODE_H;

    return {
      id: node.id,
      type: "cheersNode",
      ...(validParentId ? { parentId: validParentId } : {}),
      position: {
        x: typeof node.x === "number" ? node.x : defaultX,
        y: typeof node.y === "number" ? node.y : defaultY,
      },
      width: typeof node.w === "number" ? node.w : defaultW,
      height: typeof node.h === "number" ? node.h : defaultH,
      data: {
        node: { ...node, parentId: validParentId, isGroup },
        connectable,
        resizable,
        onResizeCommit,
      },
    };
  });
}

type LayoutPoint = { x: number; y: number };

/**
 * Arrange nodes by dependency depth.  Parent groups are treated as the
 * workflow unit for ranking, while their children stay in a compact local
 * grid inside the group.
 */
function buildWorkflowLayout(nodes: TopologyNode[], edges: TopologyEdge[]): Record<string, LayoutPoint> {
  const byId = new Map(nodes.map((node) => [node.id, node]));
  const rootId = (id: string): string => {
    let current = byId.get(id);
    const seen = new Set<string>();
    while (current?.parentId && byId.has(current.parentId) && !seen.has(current.id)) {
      seen.add(current.id);
      current = byId.get(current.parentId);
    }
    return current?.id ?? id;
  };
  const roots = nodes.filter((node) => !node.parentId || !byId.has(node.parentId));
  const rootIds = new Set(roots.map((node) => node.id));
  const adjacency = new Map<string, Set<string>>();
  const indegree = new Map<string, number>();
  for (const id of rootIds) {
    adjacency.set(id, new Set());
    indegree.set(id, 0);
  }
  for (const edge of edges) {
    const source = rootId(edge.sourceId);
    const target = rootId(edge.targetId);
    if (source === target || !rootIds.has(source) || !rootIds.has(target)) continue;
    const targets = adjacency.get(source)!;
    if (targets.has(target)) continue;
    targets.add(target);
    indegree.set(target, (indegree.get(target) ?? 0) + 1);
  }

  const rank = new Map<string, number>();
  const queue = [...rootIds].filter((id) => (indegree.get(id) ?? 0) === 0);
  for (const id of queue) rank.set(id, 0);
  let cursor = 0;
  while (cursor < queue.length) {
    const source = queue[cursor++];
    const nextRank = (rank.get(source) ?? 0) + 1;
    for (const target of adjacency.get(source) ?? []) {
      rank.set(target, Math.max(rank.get(target) ?? 0, nextRank));
      indegree.set(target, (indegree.get(target) ?? 0) - 1);
      if (indegree.get(target) === 0) queue.push(target);
    }
  }
  // Cycles have no topological order. Keep them deterministic after the
  // acyclic portion instead of producing unstable positions on every click.
  const maxRank = Math.max(0, ...rank.values());
  [...rootIds].forEach((id, index) => {
    if (!rank.has(id)) rank.set(id, maxRank + 1 + index);
  });

  const columns = new Map<number, TopologyNode[]>();
  for (const node of roots) {
    const column = columns.get(rank.get(node.id) ?? 0) ?? [];
    column.push(node);
    columns.set(rank.get(node.id) ?? 0, column);
  }
  const positions: Record<string, LayoutPoint> = {};
  for (const [columnRank, column] of [...columns.entries()].sort(([a], [b]) => a - b)) {
    column.sort((a, b) => a.id.localeCompare(b.id));
    column.forEach((node, row) => {
      positions[node.id] = {
        x: PAD_X + columnRank * (NODE_W + GAP_X),
        y: PAD_Y + row * (NODE_H + GAP_Y),
      };
    });
  }
  const childrenByParent = new Map<string, TopologyNode[]>();
  for (const node of nodes) {
    if (!node.parentId || !byId.has(node.parentId)) continue;
    const children = childrenByParent.get(node.parentId) ?? [];
    children.push(node);
    childrenByParent.set(node.parentId, children);
  }
  for (const [parentId, children] of childrenByParent) {
    children.sort((a, b) => a.id.localeCompare(b.id));
    children.forEach((child, index) => {
      const col = index % 2;
      const row = Math.floor(index / 2);
      positions[child.id] = {
        x: 20 + col * (NODE_W + 24),
        y: 44 + row * (NODE_H + 20),
      };
    });
  }
  return positions;
}

function chooseEdgeHandles(source: LayoutPoint, target: LayoutPoint) {
  const dx = target.x - source.x;
  const dy = target.y - source.y;
  if (Math.abs(dx) >= Math.abs(dy)) {
    return dx >= 0
      ? { sourceHandle: "right", targetHandle: "left" }
      : { sourceHandle: "left", targetHandle: "right" };
  }
  return dy >= 0
    ? { sourceHandle: "bottom", targetHandle: "top" }
    : { sourceHandle: "top", targetHandle: "bottom" };
}

function TopologyCanvasInner({
  nodes,
  edges,
  emptyTitle = "No nodes yet",
  emptyHint = "Add items to start building a topology.",
  onNodeClick,
  onNodeDoubleClick,
  onNodeContextMenu,
  onGroupSelected,
  onNodeMove,
  onNodeResize,
  onAutoLayout,
  onEdgeClick,
  onConnect,
  onConnectToCanvas,
  className,
}: TopologyCanvasProps) {
  const computedNodes = useMemo(
    () => buildInitialNodes(nodes, Boolean(onConnect), Boolean(onNodeResize), onNodeResize),
    [nodes, onConnect, onNodeResize],
  );
  const [flowNodes, setFlowNodes, onNodesChange] = useNodesState<CheersFlowNode>(computedNodes);
  const [hoveredDetail, setHoveredDetail] = useState<{
    node: TopologyNode;
    x: number;
    y: number;
  } | null>(null);
  const { fitView, screenToFlowPosition } = useReactFlow();
  const initializedRef = useRef(computedNodes.length > 0);

  useEffect(() => {
    setFlowNodes((prev) => {
      const prevSelected = new Map(prev.map((n) => [n.id, n.selected]));
      return computedNodes.map((n) => ({
        ...n,
        selected: prevSelected.get(n.id) ?? false,
      }));
    });
    if (!initializedRef.current && computedNodes.length > 0) {
      initializedRef.current = true;
      requestAnimationFrame(() => void fitView({ padding: 0.2 }));
    }
  }, [computedNodes, setFlowNodes, fitView]);

  const flowEdges: Edge[] = useMemo(() => {
    const positionById = new Map<string, LayoutPoint>();
    const absolutePosition = (node: CheersFlowNode): LayoutPoint => {
      const cached = positionById.get(node.id);
      if (cached) return cached;
      const parent = node.parentId ? flowNodes.find((candidate) => candidate.id === node.parentId) : undefined;
      const parentPosition = parent ? absolutePosition(parent) : { x: 0, y: 0 };
      const result = { x: parentPosition.x + node.position.x, y: parentPosition.y + node.position.y };
      positionById.set(node.id, result);
      return result;
    };
    const centers = new Map(
      flowNodes.map((node) => {
        const position = absolutePosition(node);
        return [node.id, { x: position.x + (node.width ?? NODE_W) / 2, y: position.y + (node.height ?? NODE_H) / 2 }];
      }),
    );
    return edges.map((edge) => {
      const automatic = chooseEdgeHandles(
        centers.get(edge.sourceId) ?? { x: 0, y: 0 },
        centers.get(edge.targetId) ?? { x: 0, y: 0 },
      );
      return {
        id: edge.id,
        source: edge.sourceId,
        target: edge.targetId,
        // Routing follows the current workflow geometry so moving or laying
        // out a stack cannot leave an old persisted handle pointing backward.
        sourceHandle: automatic.sourceHandle,
        targetHandle: automatic.targetHandle,
        type: "smoothstep",
        pathOptions: { offset: 24, stepPosition: 0.5 },
        markerEnd: {
          type: MarkerType.ArrowClosed,
          width: 14,
          height: 14,
          color: "rgb(var(--tone-accent-400, 129 140 248))",
        },
        style: {
          stroke: "rgb(var(--tone-accent-400, 129 140 248))",
          strokeWidth: 1.6,
        },
      };
    });
  }, [edges, flowNodes]);

  const handleConnect = useCallback(
    (connection: Connection) => {
      if (!onConnect || !connection.source || !connection.target) return;
      if (connection.source === connection.target) return;
      void onConnect(connection.source, connection.target, {
        sourceHandle: connection.sourceHandle,
        targetHandle: connection.targetHandle,
      });
    },
    [onConnect],
  );

  const handleConnectEnd = useCallback<OnConnectEnd>(
    (event, connectionState) => {
      if (!onConnectToCanvas || !connectionState.fromNode || connectionState.toNode) return;
      const point = "changedTouches" in event
        ? event.changedTouches[0]
        : event;
      if (!point) return;
      const position = screenToFlowPosition({ x: point.clientX, y: point.clientY });
      void onConnectToCanvas(
        connectionState.fromNode.id,
        position,
        {
          sourceHandle: connectionState.fromHandle?.id ?? null,
          targetHandle: connectionState.toHandle?.id ?? null,
        },
      );
    },
    [onConnectToCanvas, screenToFlowPosition],
  );

  const handleAutoLayout = useCallback(async () => {
    const next = buildWorkflowLayout(nodes, edges);
    setFlowNodes((prev) =>
      prev.map((n) => ({
        ...n,
        position: next[n.id] ?? n.position,
      })),
    );
    await onAutoLayout?.(next);
    requestAnimationFrame(() => void fitView({ padding: 0.2, duration: 200 }));
  }, [nodes, edges, onAutoLayout, setFlowNodes, fitView]);

  const selectedIds = useMemo(
    () => flowNodes.filter((n) => n.selected).map((n) => n.id),
    [flowNodes],
  );

  if (nodes.length === 0) {
    return (
      <div className={cn("flex min-h-0 flex-1 items-center justify-center rounded-sm bg-canvas", className)}>
        <EmptyState icon={GitBranch} title={emptyTitle} hint={emptyHint} />
      </div>
    );
  }

  return (
    <div className={cn("relative flex min-h-0 flex-1 flex-col overflow-hidden rounded-sm bg-canvas", className)}>
      <TopologyToolbar
        nodeCount={nodes.length}
        selectedCount={selectedIds.length}
        onGroupSelected={
          onGroupSelected && selectedIds.length >= 2
            ? () => void onGroupSelected(selectedIds)
            : undefined
        }
        onAutoLayout={onAutoLayout ? () => void handleAutoLayout() : undefined}
      />
      <div className="relative min-h-0 flex-1">
        <ReactFlow
          nodes={flowNodes}
          edges={flowEdges}
          nodeTypes={NODE_TYPES}
          multiSelectionKeyCode={["Meta", "Control"]}
          connectionMode={ConnectionMode.Loose}
          connectionLineType={ConnectionLineType.SmoothStep}
          connectionLineStyle={{
            stroke: "rgb(var(--tone-accent-400, 129 140 248))",
            strokeWidth: 2,
          }}
          onNodesChange={onNodesChange}
          onConnect={onConnect ? handleConnect : undefined}
          onConnectEnd={onConnectToCanvas ? handleConnectEnd : undefined}
          onNodeClick={(_event: ReactMouseEvent, node: CheersFlowNode) => {
            onNodeClick?.(node.id);
          }}
          onNodeDoubleClick={(_event: ReactMouseEvent, node: CheersFlowNode) => {
            onNodeDoubleClick?.(node.id);
          }}
          onNodeContextMenu={(event: ReactMouseEvent, node: CheersFlowNode) => {
            if (!onNodeContextMenu) return;
            event.preventDefault();
            onNodeContextMenu(node.id, { x: event.clientX, y: event.clientY }, selectedIds);
          }}
          onNodeDragStop={(_event, node) => {
            void onNodeMove?.(node.id, {
              x: Math.round(node.position.x),
              y: Math.round(node.position.y),
            });
          }}
          onEdgeClick={(_event: ReactMouseEvent, edge: Edge) => {
            onEdgeClick?.(edge.id);
          }}
          onNodeMouseEnter={(event: ReactMouseEvent, node: CheersFlowNode) => {
            if (!node.data.node.hoverDetail) return;
            setHoveredDetail({
              node: node.data.node,
              x: event.clientX,
              y: event.clientY,
            });
          }}
          onNodeMouseLeave={() => setHoveredDetail(null)}
          deleteKeyCode={null}
          proOptions={{ hideAttribution: true }}
          fitView
        >
          <Background
            variant={BackgroundVariant.Dots}
            gap={20}
            size={1}
            color="rgba(148, 148, 154, 0.18)"
          />
        </ReactFlow>

        {hoveredDetail?.node.hoverDetail && (
          <div
            className="pointer-events-none fixed z-50 max-w-xs rounded-sm bg-panel px-3 py-2 text-minimal text-content-primary elevation-overlay"
            style={{ left: hoveredDetail.x + 12, top: hoveredDetail.y + 12 }}
          >
            {hoveredDetail.node.hoverDetail}
          </div>
        )}
      </div>
    </div>
  );
}

/**
 * Interactive topology canvas powered by `@xyflow/react` with Visio-style
 * 4-way loose magnetic handles, smooth-step edge routing, pan/zoom, and
 * full Cheers design-system theming.
 */
export function TopologyCanvas(props: TopologyCanvasProps) {
  return (
    <ReactFlowProvider>
      <TopologyCanvasInner {...props} />
    </ReactFlowProvider>
  );
}
