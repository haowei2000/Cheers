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
} from "@xyflow/react";
import "@xyflow/react/dist/style.css";
import {
  GitBranch,
  LayoutGrid,
  RotateCcw,
  ZoomIn,
  ZoomOut,
  type LucideIcon,
} from "@/components/icons/actions/action-icons";
import { cn } from "@/lib/cn";
import type { BadgeTone } from "./badge";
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
}

export interface TopologyCanvasProps {
  nodes: TopologyNode[];
  edges: TopologyEdge[];
  emptyTitle?: string;
  emptyHint?: string;
  onNodeClick?: (nodeId: string) => void;
  onNodeDoubleClick?: (nodeId: string) => void;
  onNodeContextMenu?: (nodeId: string, anchor: { x: number; y: number }) => void;
  onNodeMove?: (nodeId: string, pos: { x: number; y: number }) => void | Promise<void>;
  onNodeResize?: (nodeId: string, size: { w: number; h: number }) => void | Promise<void>;
  onAutoLayout?: (positions: Record<string, { x: number; y: number }>) => void | Promise<void>;
  onEdgeClick?: (edgeId: string) => void;
  onConnect?: (sourceId: string, targetId: string) => void | Promise<void>;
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

function CheersTopologyNode({ data, selected }: NodeProps<CheersFlowNode>) {
  const { node, connectable, resizable, onResizeCommit } = data;
  const Icon = node.icon;
  const tone = node.tone ?? "neutral";
  const shape = node.shape ?? "badge";

  const surfaceClass =
    shape === "outline"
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
          "flex h-full w-full items-center gap-2 rounded-sm px-3 font-utility text-compact transition-colors",
          surfaceClass,
          selected && "ring-2 ring-inset ring-accent-400",
        )}
      >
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
    </div>
  );
}

const NODE_TYPES = { cheersNode: CheersTopologyNode };

function TopologyToolbar({
  onAutoLayout,
  nodeCount,
}: {
  onAutoLayout?: () => void;
  nodeCount: number;
}) {
  const { zoomIn, zoomOut, fitView } = useReactFlow();
  return (
    <div className="flex items-center justify-end gap-1 px-2 py-1">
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

function buildInitialNodes(
  nodes: TopologyNode[],
  connectable: boolean,
  resizable: boolean,
  onResizeCommit?: (nodeId: string, size: { w: number; h: number }) => void | Promise<void>,
): CheersFlowNode[] {
  return nodes.map((node, index) => {
    const col = index % COLS;
    const row = Math.floor(index / COLS);
    return {
      id: node.id,
      type: "cheersNode",
      position: {
        x: typeof node.x === "number" ? node.x : PAD_X + col * (NODE_W + GAP_X),
        y: typeof node.y === "number" ? node.y : PAD_Y + row * (NODE_H + GAP_Y),
      },
      width: typeof node.w === "number" ? node.w : NODE_W,
      height: typeof node.h === "number" ? node.h : NODE_H,
      data: {
        node,
        connectable,
        resizable,
        onResizeCommit,
      },
    };
  });
}

function TopologyCanvasInner({
  nodes,
  edges,
  emptyTitle = "No nodes yet",
  emptyHint = "Add items to start building a topology.",
  onNodeClick,
  onNodeDoubleClick,
  onNodeContextMenu,
  onNodeMove,
  onNodeResize,
  onAutoLayout,
  onEdgeClick,
  onConnect,
  className,
}: TopologyCanvasProps) {
  const [flowNodes, setFlowNodes, onNodesChange] = useNodesState<CheersFlowNode>([]);
  const [hoveredDetail, setHoveredDetail] = useState<{
    node: TopologyNode;
    x: number;
    y: number;
  } | null>(null);
  const { fitView } = useReactFlow();
  const initializedRef = useRef(false);

  const computedNodes = useMemo(
    () => buildInitialNodes(nodes, Boolean(onConnect), Boolean(onNodeResize), onNodeResize),
    [nodes, onConnect, onNodeResize],
  );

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

  const flowEdges: Edge[] = useMemo(
    () =>
      edges.map((edge) => ({
        id: edge.id,
        source: edge.sourceId,
        target: edge.targetId,
        type: "smoothstep",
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
      })),
    [edges],
  );

  const handleConnect = useCallback(
    (connection: Connection) => {
      if (!onConnect || !connection.source || !connection.target) return;
      if (connection.source === connection.target) return;
      void onConnect(connection.source, connection.target);
    },
    [onConnect],
  );

  const handleAutoLayout = useCallback(async () => {
    const next: Record<string, { x: number; y: number }> = {};
    nodes.forEach((node, index) => {
      const col = index % COLS;
      const row = Math.floor(index / COLS);
      next[node.id] = {
        x: PAD_X + col * (NODE_W + GAP_X),
        y: PAD_Y + row * (NODE_H + GAP_Y),
      };
    });
    setFlowNodes((prev) =>
      prev.map((n) => ({
        ...n,
        position: next[n.id] ?? n.position,
      })),
    );
    await onAutoLayout?.(next);
    requestAnimationFrame(() => void fitView({ padding: 0.2, duration: 200 }));
  }, [nodes, onAutoLayout, setFlowNodes, fitView]);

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
        onAutoLayout={onAutoLayout ? () => void handleAutoLayout() : undefined}
      />
      <div className="relative min-h-0 flex-1">
        <ReactFlow
          nodes={flowNodes}
          edges={flowEdges}
          nodeTypes={NODE_TYPES}
          connectionMode={ConnectionMode.Loose}
          connectionLineType={ConnectionLineType.SmoothStep}
          connectionLineStyle={{
            stroke: "rgb(var(--tone-accent-400, 129 140 248))",
            strokeWidth: 2,
          }}
          onNodesChange={onNodesChange}
          onConnect={onConnect ? handleConnect : undefined}
          onNodeClick={(_event: ReactMouseEvent, node: CheersFlowNode) => {
            onNodeClick?.(node.id);
          }}
          onNodeDoubleClick={(_event: ReactMouseEvent, node: CheersFlowNode) => {
            onNodeDoubleClick?.(node.id);
          }}
          onNodeContextMenu={(event: ReactMouseEvent, node: CheersFlowNode) => {
            if (!onNodeContextMenu) return;
            event.preventDefault();
            onNodeContextMenu(node.id, { x: event.clientX, y: event.clientY });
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
