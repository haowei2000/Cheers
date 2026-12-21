import { useEffect, useMemo, useRef, useState, type PointerEvent as ReactPointerEvent, type ReactNode } from "react";
import { GitBranch, LayoutGrid, RotateCcw, ZoomIn, ZoomOut, type LucideIcon } from "@/components/icons/actions/action-icons";
import { cn } from "@/lib/cn";
import { whenPointerRests } from "@/lib/hoverIntent";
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

/** Purpose-built Visio-style node surface that fills its resizable w/h box cleanly. */
function TopologyNodeBox({
  node,
  selected,
  targetHover,
}: {
  node: TopologyNode;
  selected: boolean;
  targetHover: boolean;
}) {
  const Icon = node.icon;
  const tone = node.tone ?? "neutral";
  const shape = node.shape ?? "badge";

  const surfaceClass =
    shape === "outline"
      ? "bg-canvas text-content-secondary ring-1 ring-inset ring-control"
      : shape === "card"
        ? "bg-panel text-content-primary shadow-sm"
        : NODE_TONE_CLASSES[tone];

  return (
    <div
      data-topology-node={node.id}
      data-node-tone={tone}
      className={cn(
        "flex h-full w-full items-center gap-2 rounded-sm px-3 font-utility text-compact font-medium transition-shadow",
        surfaceClass,
        (selected || targetHover) && "ring-2 ring-accent-400",
      )}
    >
      <span
        aria-hidden="true"
        data-design-system-exempt="status-indicator"
        className={cn("h-2 w-2 shrink-0 rounded-sm", NODE_DOT_CLASSES[tone])}
      />
      {node.customIcon ? (
        <span className="shrink-0 leading-none">{node.customIcon}</span>
      ) : (
        Icon && <Icon className="h-3.5 w-3.5 shrink-0 text-content-muted" />
      )}
      <span className="min-w-0 flex-1 truncate">{node.label}</span>
    </div>
  );
}

const NODE_W = 196;
const NODE_H = 34;
const GAP_X = 72;
const GAP_Y = 56;
const PAD_X = 28;
const PAD_Y = 28;
const COLS = 3;

type PortSide = "top" | "right" | "bottom" | "left";

interface BoxRect {
  x: number;
  y: number;
  w: number;
  h: number;
}

function portPoint(box: BoxRect, side: PortSide): { x: number; y: number } {
  switch (side) {
    case "top":
      return { x: box.x + box.w / 2, y: box.y };
    case "right":
      return { x: box.x + box.w, y: box.y + box.h / 2 };
    case "bottom":
      return { x: box.x + box.w / 2, y: box.y + box.h };
    case "left":
      return { x: box.x, y: box.y + box.h / 2 };
  }
}

function nearestPort(box: BoxRect, pt: { x: number; y: number }): { side: PortSide; x: number; y: number } {
  const sides: PortSide[] = ["top", "right", "bottom", "left"];
  let bestSide: PortSide = "left";
  let bestDist = Number.POSITIVE_INFINITY;
  let bestPt = portPoint(box, "left");
  for (const side of sides) {
    const candidate = portPoint(box, side);
    const dist = Math.hypot(pt.x - candidate.x, pt.y - candidate.y);
    if (dist < bestDist) {
      bestDist = dist;
      bestSide = side;
      bestPt = candidate;
    }
  }
  return { side: bestSide, x: bestPt.x, y: bestPt.y };
}

function buildPreviewCurve(
  startX: number,
  startY: number,
  endX: number,
  endY: number,
  fromSide: PortSide,
  toSide?: PortSide,
): string {
  const dist = Math.max(36, Math.hypot(endX - startX, endY - startY) * 0.45);
  const offset = (side: PortSide) => {
    switch (side) {
      case "top":
        return { dx: 0, dy: -dist };
      case "bottom":
        return { dx: 0, dy: dist };
      case "left":
        return { dx: -dist, dy: 0 };
      case "right":
        return { dx: dist, dy: 0 };
    }
  };
  const c1 = offset(fromSide);
  const c2 = toSide ? offset(toSide) : { dx: (startX - endX) * 0.25, dy: (startY - endY) * 0.25 };
  return `M ${startX} ${startY} C ${startX + c1.dx} ${startY + c1.dy}, ${endX + c2.dx} ${endY + c2.dy}, ${endX} ${endY}`;
}

interface DragConnectState {
  fromId: string;
  fromSide: PortSide;
  startX: number;
  startY: number;
  curX: number;
  curY: number;
  snapSide?: PortSide;
}

interface DragNodeState {
  nodeId: string;
  startClientX: number;
  startClientY: number;
  origX: number;
  origY: number;
  curX: number;
  curY: number;
  moved: boolean;
}

interface ResizeNodeState {
  nodeId: string;
  startClientX: number;
  startClientY: number;
  origW: number;
  origH: number;
  curW: number;
  curH: number;
}

/**
 * Standard Visio-style topology canvas: renders each node as a standalone
 * single-line `Badge` with hover connection ports, free drag positioning,
 * node resizing, live SVG drag-to-connect arrows, and floating corner zoom controls.
 */
export function TopologyCanvas({
  nodes,
  edges,
  emptyTitle = "No nodes on canvas yet",
  emptyHint,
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
  const [zoom, setZoom] = useState(1);
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [dragConnect, setDragConnect] = useState<DragConnectState | null>(null);
  const [dragNode, setDragNode] = useState<DragNodeState | null>(null);
  const [resizeNode, setResizeNode] = useState<ResizeNodeState | null>(null);
  const [localOffsets, setLocalOffsets] = useState<Record<string, { x: number; y: number }>>({});
  const [localSizes, setLocalSizes] = useState<Record<string, { w: number; h: number }>>({});
  const [hoverTargetId, setHoverTargetId] = useState<string | null>(null);
  const [hoveredId, setHoveredId] = useState<string | null>(null);
  const [connectSourceId, setConnectSourceId] = useState<string | null>(null);
  const hoverStopRef = useRef<(() => void) | null>(null);
  const suppressClickRef = useRef(false);
  const canvasRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    return () => {
      hoverStopRef.current?.();
    };
  }, []);

  // Reconcile optimistic drag/resize offsets whenever server-authoritative nodes update.
  useEffect(() => {
    setLocalOffsets({});
    setLocalSizes({});
  }, [nodes]);

  const layout = useMemo(() => {
    const positions = new Map<string, { x: number; y: number; w: number; h: number }>();
    let maxX = 520;
    let maxY = 360;
    nodes.forEach((node, index) => {
      const col = index % COLS;
      const row = Math.floor(index / COLS);
      const baseX = typeof node.x === "number" ? node.x : PAD_X + col * (NODE_W + GAP_X);
      const baseY = typeof node.y === "number" ? node.y : PAD_Y + row * (NODE_H + GAP_Y);
      const baseW = typeof node.w === "number" ? node.w : NODE_W;
      const baseH = typeof node.h === "number" ? node.h : NODE_H;
      const posOverride =
        dragNode?.nodeId === node.id
          ? { x: dragNode.curX, y: dragNode.curY }
          : localOffsets[node.id];
      const sizeOverride =
        resizeNode?.nodeId === node.id
          ? { w: resizeNode.curW, h: resizeNode.curH }
          : localSizes[node.id];
      const x = posOverride ? posOverride.x : baseX;
      const y = posOverride ? posOverride.y : baseY;
      const w = sizeOverride ? sizeOverride.w : baseW;
      const h = sizeOverride ? sizeOverride.h : baseH;
      positions.set(node.id, { x, y, w, h });
      maxX = Math.max(maxX, x + w + PAD_X);
      maxY = Math.max(maxY, y + h + PAD_Y + 40);
    });
    return { positions, width: maxX, height: maxY };
  }, [nodes, dragNode, resizeNode, localOffsets, localSizes]);

  async function handleAutoLayout() {
    const next: Record<string, { x: number; y: number }> = {};
    nodes.forEach((node, index) => {
      const col = index % COLS;
      const row = Math.floor(index / COLS);
      next[node.id] = {
        x: PAD_X + col * (NODE_W + GAP_X),
        y: PAD_Y + row * (NODE_H + GAP_Y),
      };
    });
    const prevOffsets = localOffsets;
    setLocalOffsets((prev) => ({ ...prev, ...next }));
    try {
      await onAutoLayout?.(next);
    } catch {
      setLocalOffsets(prevOffsets);
    }
  }

  function toCanvasCoords(clientX: number, clientY: number) {
    const rect = canvasRef.current?.getBoundingClientRect();
    if (!rect) return { x: 0, y: 0 };
    return {
      x: (clientX - rect.left) / zoom,
      y: (clientY - rect.top) / zoom,
    };
  }

  function findNodeAtPoint(x: number, y: number, excludeId?: string): string | null {
    const pad = 24;
    for (const [id, box] of layout.positions.entries()) {
      if (id === excludeId) continue;
      if (
        x >= box.x - pad &&
        x <= box.x + box.w + pad &&
        y >= box.y - pad &&
        y <= box.y + box.h + pad
      ) {
        return id;
      }
    }
    return null;
  }

  function startPortDrag(
    event: ReactPointerEvent<HTMLSpanElement>,
    node: TopologyNode,
    side: PortSide,
  ) {
    if (!onConnect) return;
    event.stopPropagation();
    event.preventDefault();
    const pos = layout.positions.get(node.id);
    if (!pos) return;
    const anchor = portPoint(pos, side);
    const pt = toCanvasCoords(event.clientX, event.clientY);
    canvasRef.current?.setPointerCapture?.(event.pointerId);
    setDragConnect({
      fromId: node.id,
      fromSide: side,
      startX: anchor.x,
      startY: anchor.y,
      curX: pt.x,
      curY: pt.y,
    });
  }

  function startNodeDrag(event: ReactPointerEvent<HTMLElement>, node: TopologyNode) {
    if (event.button !== 0) return;
    const pos = layout.positions.get(node.id);
    if (!pos) return;
    event.stopPropagation();
    suppressClickRef.current = false;
    setDragNode({
      nodeId: node.id,
      startClientX: event.clientX,
      startClientY: event.clientY,
      origX: pos.x,
      origY: pos.y,
      curX: pos.x,
      curY: pos.y,
      moved: false,
    });
  }

  function startNodeResize(event: ReactPointerEvent<HTMLSpanElement>, node: TopologyNode) {
    if (event.button !== 0) return;
    const pos = layout.positions.get(node.id);
    if (!pos) return;
    event.stopPropagation();
    event.preventDefault();
    canvasRef.current?.setPointerCapture?.(event.pointerId);
    setResizeNode({
      nodeId: node.id,
      startClientX: event.clientX,
      startClientY: event.clientY,
      origW: pos.w,
      origH: pos.h,
      curW: pos.w,
      curH: pos.h,
    });
  }

  function handlePointerMove(event: ReactPointerEvent<HTMLDivElement>) {
    if (resizeNode) {
      const dx = (event.clientX - resizeNode.startClientX) / zoom;
      const dy = (event.clientY - resizeNode.startClientY) / zoom;
      setResizeNode((prev) =>
        prev
          ? {
              ...prev,
              curW: Math.min(420, Math.max(120, prev.origW + dx)),
              curH: Math.min(140, Math.max(28, prev.origH + dy)),
            }
          : null,
      );
      return;
    }
    if (dragNode) {
      const dx = (event.clientX - dragNode.startClientX) / zoom;
      const dy = (event.clientY - dragNode.startClientY) / zoom;
      const moved = dragNode.moved || Math.hypot(dx, dy) > 4;
      if (moved && !dragNode.moved) {
        canvasRef.current?.setPointerCapture?.(event.pointerId);
      }
      setDragNode((prev) =>
        prev
          ? {
              ...prev,
              curX: Math.max(8, prev.origX + dx),
              curY: Math.max(8, prev.origY + dy),
              moved,
            }
          : null,
      );
      return;
    }
    if (!dragConnect) return;
    const pt = toCanvasCoords(event.clientX, event.clientY);
    const targetId = findNodeAtPoint(pt.x, pt.y, dragConnect.fromId);
    const targetBox = targetId ? layout.positions.get(targetId) : undefined;
    const snapped = targetBox ? nearestPort(targetBox, pt) : null;
    setDragConnect((prev) =>
      prev
        ? {
            ...prev,
            curX: snapped ? snapped.x : pt.x,
            curY: snapped ? snapped.y : pt.y,
            snapSide: snapped?.side,
          }
        : null,
    );
    setHoverTargetId(targetId);
  }

  async function handlePointerUp(event: ReactPointerEvent<HTMLDivElement>) {
    if (resizeNode) {
      const finished = resizeNode;
      setResizeNode(null);
      const size = { w: Math.round(finished.curW), h: Math.round(finished.curH) };
      const prevSize = localSizes[finished.nodeId];
      setLocalSizes((prev) => ({ ...prev, [finished.nodeId]: size }));
      try {
        await onNodeResize?.(finished.nodeId, size);
      } catch {
        setLocalSizes((prev) => {
          const next = { ...prev };
          if (prevSize) next[finished.nodeId] = prevSize;
          else delete next[finished.nodeId];
          return next;
        });
      }
      return;
    }
    if (dragNode) {
      const finished = dragNode;
      setDragNode(null);
      if (finished.moved) {
        suppressClickRef.current = true;
        const pos = { x: Math.round(finished.curX), y: Math.round(finished.curY) };
        const prevPos = localOffsets[finished.nodeId];
        setLocalOffsets((prev) => ({ ...prev, [finished.nodeId]: pos }));
        try {
          await onNodeMove?.(finished.nodeId, pos);
        } catch {
          setLocalOffsets((prev) => {
            const next = { ...prev };
            if (prevPos) next[finished.nodeId] = prevPos;
            else delete next[finished.nodeId];
            return next;
          });
        }
      }
      return;
    }
    if (!dragConnect) return;
    const pt = toCanvasCoords(event.clientX, event.clientY);
    const targetId = findNodeAtPoint(pt.x, pt.y, dragConnect.fromId);
    const fromId = dragConnect.fromId;
    setDragConnect(null);
    setHoverTargetId(null);
    if (targetId && targetId !== fromId) {
      await onConnect?.(fromId, targetId);
    }
  }

  if (nodes.length === 0) {
    return (
      <div className={cn("flex flex-1 items-center justify-center rounded-sm bg-canvas/70 p-6", className)}>
        <EmptyState icon={GitBranch} title={emptyTitle} hint={emptyHint} />
      </div>
    );
  }

  return (
    <div
      className={cn("relative flex-1 min-h-0 overflow-auto rounded-sm bg-canvas/80", className)}
      style={{
        backgroundImage: "radial-gradient(rgb(var(--control-bg) / 0.55) 1px, transparent 1px)",
        backgroundSize: "16px 16px",
      }}
    >
      {/* eslint-disable-next-line jsx-a11y/no-static-element-interactions -- Visio drag-to-connect canvas */}
      <div
        ref={canvasRef}
        onPointerMove={handlePointerMove}
        onPointerUp={(e) => void handlePointerUp(e)}
        onClick={(e) => {
          if (e.target === canvasRef.current) setSelectedId(null);
        }}
        className="relative origin-top-left select-none transition-transform"
        style={{
          width: layout.width,
          height: layout.height,
          transform: `scale(${zoom})`,
        }}
      >
        <svg
          width={layout.width}
          height={layout.height}
          className={cn("absolute inset-0", dragConnect && "pointer-events-none")}
          aria-label="Topology connections"
        >
          <defs>
            <marker
              id="topology-arrow"
              viewBox="0 0 10 10"
              refX="8"
              refY="5"
              markerWidth="6"
              markerHeight="6"
              orient="auto-start-reverse"
            >
              <path d="M 0 1 L 10 5 L 0 9 z" className="fill-accent-400/85" />
            </marker>
          </defs>

          {edges.map((edge) => {
            const from = layout.positions.get(edge.sourceId);
            const to = layout.positions.get(edge.targetId);
            if (!from || !to) return null;
            const startX = from.x + from.w;
            const startY = from.y + from.h / 2;
            const endX = to.x;
            const endY = to.y + to.h / 2;
            const midX = (startX + endX) / 2;
            const d =
              startX <= endX
                ? `M ${startX} ${startY} C ${midX} ${startY}, ${midX} ${endY}, ${endX} ${endY}`
                : `M ${from.x} ${startY} C ${from.x - 40} ${startY}, ${to.x + to.w + 40} ${endY}, ${to.x + to.w} ${endY}`;
            return (
              <g
                key={edge.id}
                role="button"
                tabIndex={0}
                aria-label={`Connection from ${edge.sourceId} to ${edge.targetId}`}
                className="group/edge cursor-pointer focus:outline-none"
                onClick={() => onEdgeClick?.(edge.id)}
                onKeyDown={(e) => {
                  if (e.key === "Enter" || e.key === " ") {
                    e.preventDefault();
                    onEdgeClick?.(edge.id);
                  }
                }}
              >
                <path d={d} fill="none" stroke="transparent" strokeWidth={12} />
                <path
                  d={d}
                  fill="none"
                  stroke="currentColor"
                  strokeWidth={6}
                  className="text-accent-500/35 opacity-0 transition-opacity group-focus-visible/edge:opacity-100"
                />
                <path
                  d={d}
                  fill="none"
                  stroke="currentColor"
                  strokeWidth={1.6}
                  className="text-accent-400 group-focus-visible/edge:text-accent-600 dark:group-focus-visible/edge:text-accent-300"
                  markerEnd="url(#topology-arrow)"
                />
              </g>
            );
          })}

          {dragConnect && (
            <>
              <path
                d={buildPreviewCurve(
                  dragConnect.startX,
                  dragConnect.startY,
                  dragConnect.curX,
                  dragConnect.curY,
                  dragConnect.fromSide,
                  dragConnect.snapSide,
                )}
                fill="none"
                stroke="currentColor"
                strokeWidth={2}
                strokeDasharray="5 3"
                className="text-accent-400"
                markerEnd="url(#topology-arrow)"
              />
              {dragConnect.snapSide && (
                <circle
                  cx={dragConnect.curX}
                  cy={dragConnect.curY}
                  r={5}
                  fill="currentColor"
                  className="text-accent-400"
                />
              )}
            </>
          )}
        </svg>

        {nodes.map((node) => {
          const pos = layout.positions.get(node.id);
          if (!pos) return null;
          const isTargetHover = hoverTargetId === node.id;
          const isHovered = hoveredId === node.id;
          const isSelected = selectedId === node.id || connectSourceId === node.id;
          const handlePortActivate = () => {
            if (!onConnect) return;
            if (suppressClickRef.current) {
              suppressClickRef.current = false;
              return;
            }
            if (connectSourceId && connectSourceId !== node.id) {
              void onConnect(connectSourceId, node.id);
              setConnectSourceId(null);
            } else {
              setConnectSourceId((cur) => (cur === node.id ? null : node.id));
            }
          };
          return (
            <div
              key={node.id}
              onContextMenu={(event) => {
                if (!onNodeContextMenu) return;
                event.preventDefault();
                event.stopPropagation();
                setSelectedId(node.id);
                onNodeContextMenu(node.id, { x: event.clientX, y: event.clientY });
              }}
              onMouseEnter={(event) => {
                hoverStopRef.current?.();
                hoverStopRef.current = whenPointerRests(event.currentTarget, () => setHoveredId(node.id));
              }}
              onMouseLeave={() => {
                hoverStopRef.current?.();
                hoverStopRef.current = null;
                setHoveredId((cur) => (cur === node.id ? null : cur));
              }}
              className="group/node absolute flex items-center"
              style={{ left: pos.x, top: pos.y, width: pos.w, height: pos.h }}
            >
              {onConnect &&
                (["top", "right", "bottom", "left"] as const).map((side) => {
                  const posClass =
                    side === "top"
                      ? "-top-5 left-1/2 -translate-x-1/2"
                      : side === "bottom"
                        ? "-bottom-5 left-1/2 -translate-x-1/2"
                        : side === "left"
                          ? "-left-5 top-1/2 -translate-y-1/2"
                          : "-right-5 top-1/2 -translate-y-1/2";
                  const showHandle =
                    isSelected ||
                    Boolean(connectSourceId) ||
                    (dragConnect !== null && dragConnect.fromId !== node.id);
                  return (
                    <span
                      key={side}
                      role="button"
                      tabIndex={0}
                      aria-label={`Connect from ${side} port of ${node.label}`}
                      onPointerDown={(e) => startPortDrag(e, node, side)}
                      onClick={(e) => {
                        e.stopPropagation();
                        handlePortActivate();
                      }}
                      onKeyDown={(e) => {
                        if (e.key === "Enter" || e.key === " ") {
                          e.preventDefault();
                          e.stopPropagation();
                          handlePortActivate();
                        } else if (e.key === "Escape") {
                          e.stopPropagation();
                          setConnectSourceId(null);
                        }
                      }}
                      className={cn(
                        "absolute z-10 flex h-5 w-5 cursor-crosshair items-center justify-center rounded-sm transition-opacity focus:outline-none focus-visible:ring-2 focus-visible:ring-accent-400",
                        posClass,
                        showHandle
                          ? "opacity-100"
                          : "opacity-0 focus-visible:opacity-100 group-hover/node:opacity-100",
                      )}
                    >
                      <span
                        className={cn(
                          "h-2.5 w-2.5 rounded-sm transition-transform hover:scale-125",
                          connectSourceId === node.id
                            ? "bg-accent-400 ring-2 ring-accent-400/40"
                            : "bg-accent-400/80 ring-2 ring-canvas",
                        )}
                      />
                    </span>
                  );
                })}
              <span
                role="button"
                tabIndex={0}
                onPointerDown={(e) => {
                  setSelectedId(node.id);
                  startNodeDrag(e, node);
                }}
                onClick={(e) => {
                  e.stopPropagation();
                  if (suppressClickRef.current) {
                    suppressClickRef.current = false;
                    return;
                  }
                  if (connectSourceId && connectSourceId !== node.id && onConnect) {
                    void onConnect(connectSourceId, node.id);
                    setConnectSourceId(null);
                    return;
                  }
                  setSelectedId(node.id);
                  onNodeClick?.(node.id);
                }}
                onDoubleClick={(e) => {
                  e.stopPropagation();
                  setSelectedId(node.id);
                  onNodeDoubleClick?.(node.id);
                }}
                onKeyDown={(e) => {
                  if (e.key === "Escape" && connectSourceId) {
                    e.preventDefault();
                    setConnectSourceId(null);
                    return;
                  }
                  if (e.key === "Enter" || e.key === " ") {
                    e.preventDefault();
                    if (connectSourceId && connectSourceId !== node.id && onConnect) {
                      void onConnect(connectSourceId, node.id);
                      setConnectSourceId(null);
                      return;
                    }
                    setSelectedId(node.id);
                    onNodeDoubleClick?.(node.id);
                    return;
                  }
                  if (
                    onNodeMove &&
                    (e.key === "ArrowLeft" ||
                      e.key === "ArrowRight" ||
                      e.key === "ArrowUp" ||
                      e.key === "ArrowDown")
                  ) {
                    e.preventDefault();
                    const step = e.shiftKey ? 24 : 12;
                    const dx = e.key === "ArrowLeft" ? -step : e.key === "ArrowRight" ? step : 0;
                    const dy = e.key === "ArrowUp" ? -step : e.key === "ArrowDown" ? step : 0;
                    const nextPos = {
                      x: Math.max(0, Math.round(pos.x + dx)),
                      y: Math.max(0, Math.round(pos.y + dy)),
                    };
                    setLocalOffsets((prev) => ({ ...prev, [node.id]: nextPos }));
                    void onNodeMove(node.id, nextPos);
                  }
                }}
                className="h-full w-full min-w-0 flex-1 cursor-grab active:cursor-grabbing focus:outline-none focus-visible:ring-2 focus-visible:ring-accent-400"
              >
                <TopologyNodeBox
                  node={node}
                  selected={isSelected}
                  targetHover={isTargetHover}
                />
              </span>
              {onNodeResize && (
                <span
                  role="button"
                  tabIndex={0}
                  aria-label={`Resize ${node.label}`}
                  onPointerDown={(e) => startNodeResize(e, node)}
                  onKeyDown={(e) => {
                    if (
                      e.key === "ArrowLeft" ||
                      e.key === "ArrowRight" ||
                      e.key === "ArrowUp" ||
                      e.key === "ArrowDown"
                    ) {
                      e.preventDefault();
                      e.stopPropagation();
                      const step = e.shiftKey ? 24 : 12;
                      const dw = e.key === "ArrowLeft" ? -step : e.key === "ArrowRight" ? step : 0;
                      const dh = e.key === "ArrowUp" ? -step : e.key === "ArrowDown" ? step : 0;
                      const nextSize = {
                        w: Math.max(100, Math.round(pos.w + dw)),
                        h: Math.max(44, Math.round(pos.h + dh)),
                      };
                      setLocalSizes((prev) => ({ ...prev, [node.id]: nextSize }));
                      void onNodeResize(node.id, nextSize);
                    }
                  }}
                  className={cn(
                    "absolute -bottom-[22px] -right-[22px] z-10 flex h-11 w-11 cursor-se-resize items-center justify-center rounded-sm focus:outline-none focus-visible:ring-2 focus-visible:ring-accent-400",
                    isSelected ? "opacity-100" : "opacity-0 focus-visible:opacity-100 group-hover/node:opacity-100",
                  )}
                >
                  <span className="h-2.5 w-2.5 rounded-sm bg-content-muted/80" />
                </span>
              )}
              {isHovered && !dragConnect && !dragNode && !resizeNode && node.hoverDetail && (
                <div className="pointer-events-none absolute left-0 top-full z-20 mt-1 w-52 rounded-sm bg-panel p-2 text-minimal text-content-secondary shadow-md">
                  {node.hoverDetail}
                </div>
              )}
            </div>
          );
        })}
      </div>

      {connectSourceId && (
        <div className="sticky bottom-2 float-left ml-4 inline-flex items-center gap-2 rounded-sm bg-panel/95 px-2 py-1 text-minimal text-content-secondary shadow-sm ring-1 ring-accent-400/40">
          <span>Select a target node to connect, or</span>
          <Button
            type="button"
            action="cancel"
            variant="ghost"
            controlSize="compact"
            onClick={() => setConnectSourceId(null)}
          >
            Cancel
          </Button>
        </div>
      )}

      <div className="sticky bottom-2 float-right mr-8 inline-flex items-center gap-1 rounded-sm bg-panel/90 px-2 py-1 shadow-sm">
        <IconButton
          label="Zoom out"
          controlSize="compact"
          onClick={() => setZoom((z) => Math.max(0.6, Number((z - 0.1).toFixed(2))))}
        >
          <ZoomOut className="h-3.5 w-3.5" />
        </IconButton>
        <span className="w-10 text-center font-code text-minimal text-content-muted">
          {Math.round(zoom * 100)}%
        </span>
        <IconButton
          label="Zoom in"
          controlSize="compact"
          onClick={() => setZoom((z) => Math.min(1.5, Number((z + 0.1).toFixed(2))))}
        >
          <ZoomIn className="h-3.5 w-3.5" />
        </IconButton>
        <IconButton
          label="Auto layout"
          controlSize="compact"
          onClick={() => void handleAutoLayout()}
        >
          <LayoutGrid className="h-3.5 w-3.5" />
        </IconButton>
        <IconButton
          label="Reset view"
          controlSize="compact"
          onClick={() => {
            setZoom(1);
            setDragConnect(null);
          }}
        >
          <RotateCcw className="h-3.5 w-3.5" />
        </IconButton>
      </div>
    </div>
  );
}
