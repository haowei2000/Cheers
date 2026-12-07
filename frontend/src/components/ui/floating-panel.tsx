import { useManagedPanel } from "./managed-panel";
import { IconButton } from "./icon-button";
import { createContext, useCallback, useContext, useEffect, useId, useLayoutEffect, useMemo, useState, type CSSProperties, type ComponentType, type DragEvent, type ReactNode, type RefObject } from "react";
import { createPortal } from "react-dom";
import { GripHorizontal, Maximize2, Minimize2, PanelRightOpen, PanelRightClose, RotateCcw, type LucideIcon } from "@/components/icons/actions/action-icons";
import { cn } from "@/lib/cn";
import { useIsMobile } from "@/hooks/useIsMobile";
import { useWindowDrag } from "@/hooks/useWindowDrag";
import { LaneBoundsContext } from "@/hooks/laneBounds";
import { SharedLayoutContext } from "@/hooks/sharedLayout";
import { ResizeGrip } from "@/components/ui/resize-grip";
import { AdaptiveControlGroup, type AdaptiveControlItem, type AdaptiveControlPresentation } from "@/components/ui/adaptive-control-group";
import { ButtonGroup } from "@/components/ui/button-group";
import type { ButtonProps } from "@/components/ui/button";
import { ActionButton } from "@/components/icons/actions/action-button";
import { EmptyState } from "@/components/ui/empty-state";
import { ControlTrigger } from "@/components/ui/control-trigger";
import { ControlSizeProvider, FLOATING_CHROME_CONTROL_SIZE } from "@/components/ui/control-size";
import type { AnchorPlacement } from "@/components/ui/floating-layer";
import type { SpawnKind } from "@/features/chat/workbench/laneSnap";

export interface FloatingPanelNavigation {
  /** Visual primary navigation items (tabs, sections). */
  items: AdaptiveControlItem[];
  ariaLabel: string;
  /** Presentation order when adapting to available chrome space. */
  presentationOrder?: AdaptiveControlPresentation[];
  /** Trigger form for the collapsed navigation dropdown: "icon" shows only the
   *  selected glyph (suits corner-island layouts with little width); default "text"
   *  names the selected section. */
  collapsedContent?: "text" | "icon";
}

export interface FloatingPanelAction {
  id: string;
  label: string;
  priority?: "primary" | "secondary";
  variant?: ButtonProps["variant"];
  icon?: LucideIcon | ComponentType<{ className?: string; "aria-hidden"?: boolean | "true" | "false" }>;
  selected?: boolean;
  disabled?: boolean;
  onSelect?: () => void;
  /** Optional rich full-width rendering; compact forms come from structured metadata. */
  control?: ReactNode;
  /** Optional custom menu rows for compound actions such as pinned files. */
  overflow?: ReactNode;
}

export interface FloatingPanelEmptyState {
  title: ReactNode;
  hint?: ReactNode;
  icon?: ComponentType<{ className?: string }>;
}

export function floatingPanelNavigationBudget(
  panelWidth: number,
  titleWidth: number,
  actionsWidth = 0,
): number {
  // 16px outer inset + 8px between the two islands. The right island is measured
  // after its actions have collapsed, so the left side receives the real remainder.
  return Math.max(28, panelWidth - titleWidth - actionsWidth - 24);
}

type PanelNavigationHost = {
  unified: boolean;
  availableWidth: number;
  target: HTMLElement | null;
};

const PanelNavigationContext = createContext<PanelNavigationHost | null>(null);
type PanelContextHost = {
  target: HTMLElement | null;
  setPresent: (present: boolean) => void;
};
const PanelContextContext = createContext<PanelContextHost | null>(null);
type PanelActionRegistrar = (ownerId: string, action: FloatingPanelAction | null) => void;
const PanelActionContext = createContext<PanelActionRegistrar | null>(null);

/** Lets a content surface render a measured, compound navigation cluster in chrome. */
export function FloatingPanelNavigationPortal({
  children,
  mobile,
}: {
  children: ReactNode | ((availableWidth: number) => ReactNode);
  mobile?: ReactNode;
}) {
  const host = useContext(PanelNavigationContext);
  const content = typeof children === "function" ? children(host?.availableWidth ?? 0) : children;
  return (
    <>
      {mobile && !host?.unified && <div className="md:hidden">{mobile}</div>}
      {host?.target && createPortal(
        <ControlSizeProvider size={FLOATING_CHROME_CONTROL_SIZE}>
          <div data-floating-panel-primary-navigation="" className="min-w-0 max-w-full shrink overflow-hidden">
            {content}
          </div>
        </ControlSizeProvider>,
        host.target,
      )}
    </>
  );
}

/** Lets a nested view move only its primary navigation into chrome. */
export function FloatingPanelPrimaryNavigation({
  items,
  ariaLabel,
  presentationOrder,
  collapsedContent,
  mobile,
}: FloatingPanelNavigation & { mobile?: ReactNode }) {
  return (
    <FloatingPanelNavigationPortal mobile={mobile}>
      {(availableWidth) => (
        <AdaptiveControlGroup
          kind="navigation"
          ariaLabel={ariaLabel}
          items={items}
          availableWidth={availableWidth}
          presentationOrder={presentationOrder}
          collapsedContent={collapsedContent}
        />
      )}
    </FloatingPanelNavigationPortal>
  );
}

/** Promotes content-local navigation or selectors into the secondary chrome island. */
export function FloatingPanelContextPortal({
  children,
}: {
  children: ReactNode;
}) {
  const host = useContext(PanelContextContext);
  const setPresent = host?.setPresent;
  useEffect(() => {
    if (!setPresent) return;
    setPresent(true);
    return () => setPresent(false);
  }, [setPresent]);
  return host?.target
    ? createPortal(
        <ControlSizeProvider size={FLOATING_CHROME_CONTROL_SIZE}>{children}</ControlSizeProvider>,
        host.target,
      )
    : null;
}

/** Lets active business content promote a panel-wide action into floating chrome. */
export function FloatingPanelActionPortal({
  action,
  active = true,
}: {
  action: FloatingPanelAction;
  active?: boolean;
}) {
  const register = useContext(PanelActionContext);
  const ownerId = useId();
  useEffect(() => {
    if (!register || !active) return;
    register(ownerId, action);
    return () => register(ownerId, null);
  }, [action, active, ownerId, register]);
  return null;
}

// A NON-MODAL floating window (ViewBoard-style chrome): rounded-sm elevated card,
// no backdrop, so the chat + composer behind it stay fully usable. Draggable by
// its title bar and resizable from the bottom-right grip (geometry persists per
// `storageKey`); clicking anywhere in the window raises it above the others; the
// Minimize button collapses it to a compact title bar.
//
// Where it floats depends on context: inside a LaneBoundsContext (the channel canvas)
// it's `absolute`, drag/resize stay inside that box, and dragging snaps to the
// canvas grid zones (FancyZones-style). With no canvas (e.g. the Channel files
// dialog on its own) it floats `fixed` over the whole viewport.
// Pass `viewport` when the panel is portaled to `document.body` — React context
// still sees the lane, but body-mounted `absolute` is the wrong containing block.
//
// Mobile: a full-screen sheet (drag/resize/minimize disabled), mirroring
// Dialog's fullScreenOnMobile behavior so heavy panels are never crushed.
export function FloatingPanel({
  title,
  icon: Icon,
  onClose,
  storageKey,
  className,
  defaultPosClassName = "top-20 left-1/2 -translate-x-1/2",
  bodyClassName,
  chromeTitle,
  primaryNavigation,
  panelContext,
  panelActions = [],
  emptyState,
  collapsedSummary,
  spawnKind,
  viewport = false,
  anchorRef,
  reanchorOnOpen = false,
  anchorPlacement = "down",
  open = true,
  autoFit = false,
  collapsed: collapsedProp,
  onToggleCollapsed,
  dropTarget,
  children,
}: {
  title: ReactNode;
  icon?: LucideIcon;
  onClose: () => void;
  /** localStorage key for the window geometry (also the z-order identity). */
  storageKey: string;
  /** Default size of the card, e.g. "w-[640px]" or "w-[1024px] h-[85%]"
   *  (ignored once the window is resized or while collapsed). */
  className?: string;
  /** Where the window sits before it is ever dragged (relative to its box).
   *  Ignored once auto-spawn or a persisted geom places the window. */
  defaultPosClassName?: string;
  bodyClassName?: string;
  /** Optional visible title in the single-line desktop chrome, after the drag grip. */
  chromeTitle?: ReactNode;
  /** Panel-level primary navigation rendered in its own floating island. */
  primaryNavigation?: FloatingPanelNavigation;
  /** Panel-wide source/scope controls rendered in the single-line navigation island. */
  panelContext?: ReactNode;
  /** Structured panel actions; secondary actions collapse into More when narrow. */
  panelActions?: FloatingPanelAction[];
  /** Show the shared EmptyState in place of panel content when loaded data is empty. */
  emptyState?: FloatingPanelEmptyState;
  /** Minimized glance (ViewBoard-style): a compact key-signal summary shown in
   *  place of the body while collapsed. `expand` reopens the panel — wire it to
   *  the glance rows so clicking a signal expands straight to the full view.
   *  When omitted, collapsed is just a bare title chip. */
  collapsedSummary?: (expand: () => void) => ReactNode;
  /** Bias first-open placement inside the work lane (fill when alone). */
  spawnKind?: SpawnKind;
  /** Force viewport-fixed float even inside LaneBoundsContext (body portals). */
  viewport?: boolean;
  /** Place near this trigger on open (viewport mode). */
  anchorRef?: RefObject<HTMLElement | null>;
  /** Recompute x/y from the anchor every open; keep resized w/h. */
  reanchorOnOpen?: boolean;
  /** Preferred side of an anchored viewport panel. */
  anchorPlacement?: AnchorPlacement;
  /** Visibility. Most callers conditionally render the panel instead and leave this
   *  alone. Pass it when the panel must stay MOUNTED while closed so its body state
   *  survives (the Workbench's file tree + selection, the ViewBoard's visited tabs) —
   *  a closed panel keeps its DOM but takes no space and cannot be interacted with. */
  open?: boolean;
  /** Grow height to fit dynamic content (clamped to viewport/lane) until manually resized or expanded. */
  autoFit?: boolean;
  /** Controlled collapse. Omit to let the panel own it (persisted per storageKey);
   *  pass both when an outside owner holds the flag — the ViewBoard's `minimal` lives
   *  in useChannelInstruments and is toggled from other code paths. */
  collapsed?: boolean;
  onToggleCollapsed?: () => void;
  /** Accept dropped files on the whole panel. `active` paints the drop highlight. */
  dropTarget?: {
    active?: boolean;
    onDrop: (event: DragEvent) => void;
    onDragOver: (event: DragEvent) => void;
    onDragLeave: (event: DragEvent) => void;
  };
  children: ReactNode;
}) {
  const isMobile = useIsMobile();
  const managed = useManagedPanel(spawnKind, viewport);
  const managedVisible = managed?.visible;
  const laneBounds = useContext(LaneBoundsContext);
  const sharedLayout = useContext(SharedLayoutContext);
  // Bounded to the canvas when one is present (snap on); otherwise floats free over
  // the viewport (snap off — nothing to snap to). `viewport` opts out of the canvas
  // even when context is set (portals to document.body must do this).
  const getBounds = viewport ? undefined : (laneBounds ?? undefined);
  const drag = useWindowDrag(
    storageKey,
    !isMobile && !managed,
    getBounds,
    {
      // First-open placement still uses spawnKind, but a normal drag should stop
      // exactly where the user releases it, like an independent desktop window.
      snap: false,
      spawnKind: !isMobile && getBounds != null ? spawnKind : undefined,
      // The channel's placement for this window, when it is a lane window and the
      // channel has one. useWindowDrag adopts it only while this device has no
      // geometry of its own — see WindowDragOptions.sharedGeom.
      sharedGeom:
        !isMobile && getBounds != null && spawnKind ? (sharedLayout?.(spawnKind) ?? null) : null,
      open,
      anchorRef: viewport ? anchorRef : undefined,
      reanchorOnOpen: viewport ? reanchorOnOpen : false,
      anchorPlacement,
    }
  );
  // Minimized = just the title bar (a compact chip you can park anywhere). Owned here
  // and persisted per storageKey unless a caller passes `collapsed`, in which case the
  // caller owns the flag and this internal copy is unused.
  const [ownCollapsed, setOwnCollapsed] = useState(() => {
    // Guarded like the write below and like useWindowDrag's own read: storage can be
    // absent (server render) or throw (private mode). An unreadable flag just means
    // the panel opens expanded.
    try {
      return localStorage.getItem(`${storageKey}.min`) === "1";
    } catch {
      return false;
    }
  });
  const controlled = collapsedProp !== undefined;
  const collapsed = !managed && (controlled ? collapsedProp : ownCollapsed);
  const toggleCollapsed = useCallback(() => {
    if (controlled) {
      onToggleCollapsed?.();
      return;
    }
    setOwnCollapsed((c) => {
      try {
        localStorage.setItem(`${storageKey}.min`, c ? "0" : "1");
      } catch {
        /* ignore */
      }
      return !c;
    });
  }, [controlled, onToggleCollapsed, storageKey]);

  // On mobile the panel renders as a full-screen sheet that covers the app —
  // modal-like — so it earns the same Esc-to-dismiss as Dialog. The desktop
  // window is non-modal (chat stays usable behind it) and keeps close-button
  // only. Skip defaultPrevented so a nested popover/menu still claims its own Esc.
  useEffect(() => {
    if (!isMobile || !open || managedVisible === false) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape" && !e.defaultPrevented) {
        // Claim this Escape so, with several sheets/menus mounted, only the first
        // to handle it closes — the rest see defaultPrevented and stand down.
        e.preventDefault();
        onClose();
      }
    };
    document.addEventListener("keydown", onKey);
    return () => document.removeEventListener("keydown", onKey);
  }, [isMobile, managedVisible, onClose, open]);

  const [expandedPreset, setExpandedPreset] = useState(false);
  // Collapsed keeps the dragged position but sheds the resized width/height. Mobile
  // keeps only stacking order: persisted desktop x/y/w/h must not override the
  // full-screen `inset-0` sheet geometry.
  const expandedPresetStyle: CSSProperties | undefined =
    !isMobile && !managed && !collapsed && expandedPreset
      ? drag.bounded
        ? {
            left: "1rem",
            top: "1rem",
            right: "auto",
            bottom: "auto",
            width: "calc(100% - 2rem)",
            height: "calc(100% - 2rem)",
            maxWidth: "none",
            maxHeight: "none",
            transform: "none",
          }
        : {
            left: "3vw",
            top: "1.5rem",
            right: "auto",
            bottom: "auto",
            width: "94vw",
            height: "calc(100dvh - 3rem)",
            maxWidth: "none",
            maxHeight: "none",
            transform: "none",
          }
      : undefined;
  const style: CSSProperties = isMobile
    ? { zIndex: drag.style.zIndex }
    : collapsed
      ? drag.posStyle
      : { ...drag.style, ...expandedPresetStyle };
  const [panelWidth, setPanelWidth] = useState(0);
  // Width of the top-RIGHT island, so the top-LEFT one knows where to stop.
  const [navigationSlotWidth, setNavigationSlotWidth] = useState(0);

  // Title label — for the two places the name is the ONLY identity: the collapsed pill
  // and the mobile header. The expanded desktop chrome shows the mark and the lit tab
  // instead. While collapsed the whole label is the expand target (a much bigger hit
  // area than the 14px restore icon); the button wrapper also opts the label out of the
  // drag handle (useWindowDrag ignores pointerdowns on buttons), so a click reliably
  // expands instead of half-starting a drag.
  const titleLabel = (
    <>
      {Icon && <Icon className="w-4 h-4 text-content-muted shrink-0" />}
      <span className="text-compact font-semibold uppercase tracking-section text-content-muted truncate">
        {title}
      </span>
    </>
  );
  const titleEl = collapsed ? (
    <ControlTrigger
      controlWidth="fill"
      onClick={toggleCollapsed}
      title="Expand"
      className="min-w-0 -mx-1 px-1"
    >
      {titleLabel}
    </ControlTrigger>
  ) : (
    titleLabel
  );

  // Collapsed body: the ViewBoard-style glance, if the panel supplies one.
  const summaryEl =
    collapsed && !isMobile && collapsedSummary ? (
      <div className="min-h-0 overflow-y-auto overscroll-contain p-2">
        {collapsedSummary(toggleCollapsed)}
      </div>
    ) : null;
  // Collapsed width: a compact glance column when there's a summary, else a
  // content-hugging title chip.
  const collapsedWidth = collapsedSummary ? "w-[248px]" : "w-auto";

  const [panelElement, setPanelElement] = useState<HTMLElement | null>(null);
  const [navigationTarget, setNavigationTarget] = useState<HTMLDivElement | null>(null);
  const [titleElement, setTitleElement] = useState<HTMLDivElement | null>(null);
  const [actionsElement, setActionsElement] = useState<HTMLDivElement | null>(null);
  const [desktopContextTarget, setDesktopContextTarget] = useState<HTMLDivElement | null>(null);
  const [mobileContextTarget, setMobileContextTarget] = useState<HTMLDivElement | null>(null);
  const [portalContextPresent, setPortalContextPresent] = useState(false);
  const [portalActions, setPortalActions] = useState<Record<string, FloatingPanelAction>>({});
  const [chromeElement, setChromeElement] = useState<HTMLDivElement | null>(null);
  const [chromeHeight, setChromeHeight] = useState(36);
  const dragRef = drag.ref;
  const panelRef = useCallback(
    (element: HTMLDivElement | null) => {
      dragRef(element);
      setPanelElement(element);
    },
    [dragRef]
  );

  const hasContext = panelContext != null || portalContextPresent;
  const docked = Boolean(managed && !managed.floating);
  const dragHandleProps = managed?.dragProps ?? drag.handleProps;
  const chromeTop = `${chromeHeight + (docked ? 0 : 16)}px`;
  const panelStyle = {
    ...style,
    ...(managed ? { ...managed.style, maxWidth: "none", maxHeight: "none", transform: "none", translate: "none", display: open && managed.visible ? "flex" : "none", ...(managed.floating ? {} : { borderRadius: 0, boxShadow: "none" }) } : {}),
    "--floating-panel-chrome-top": chromeTop,
    // Content that consumes this variable also renders below the separate mobile
    // header. The desktop chrome is measured, but that hidden desktop element has no
    // box below md, so keep the mobile-safe band explicit instead of collapsing it.
    "--floating-panel-safe-top": "3.5rem",
  } as CSSProperties;
  const navigationHost = {
    unified: docked,
    availableWidth: navigationSlotWidth,
    target: navigationTarget,
  };
  const contextHost = {
    target: isMobile && !docked ? mobileContextTarget : desktopContextTarget,
    setPresent: setPortalContextPresent,
  };
  const registerPortalAction = useCallback<PanelActionRegistrar>((ownerId, action) => {
    setPortalActions((current) => {
      if (action) return current[ownerId] === action ? current : { ...current, [ownerId]: action };
      if (!(ownerId in current)) return current;
      const next = { ...current };
      delete next[ownerId];
      return next;
    });
  }, []);
  const allPanelActions = useMemo(
    () => [
      ...panelActions,
      ...Object.values(portalActions),
      ...(!managed ? [{
        id: "expand-panel",
        label: expandedPreset ? "Restore panel size" : "Expand panel",
        priority: "secondary" as const,
        icon: expandedPreset ? RotateCcw : Maximize2,
        selected: expandedPreset,
        onSelect: () => {
          if (collapsed) toggleCollapsed();
          setExpandedPreset((current) => !current);
        },
      }, {
        id: "minimize-panel",
        label: "Minimize panel",
        priority: "secondary" as const,
        icon: Minimize2,
        onSelect: toggleCollapsed,
      }] : []),
    ],
    [collapsed, expandedPreset, managed, panelActions, portalActions, toggleCollapsed]
  );
  const desktopPanelActions = useMemo(
    () => docked || (panelWidth > 0 && panelWidth < 300)
      ? allPanelActions.map((action) => ({ ...action, priority: "secondary" as const }))
      : allPanelActions,
    [allPanelActions, docked, panelWidth]
  );
  // Chrome adapts to the rendered controls rather than a fixed panel-width breakpoint.
  // This matters when a localized title, a longer tab set, or extension actions change
  // the space budget without changing the window width.
  useLayoutEffect(() => {
    if (!panelElement || !titleElement || !navigationTarget || !actionsElement) return;
    const measure = () => {
      const width = panelElement.getBoundingClientRect().width;
      setPanelWidth(width);
      const titleWidth = Math.max(titleElement.getBoundingClientRect().width, titleElement.scrollWidth);
      const actionsWidth = Math.max(actionsElement.getBoundingClientRect().width, actionsElement.scrollWidth);
      setNavigationSlotWidth(floatingPanelNavigationBudget(width, titleWidth, actionsWidth));
    };
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(panelElement);
    observer.observe(titleElement);
    observer.observe(navigationTarget);
    observer.observe(actionsElement);
    const mutations = new MutationObserver(measure);
    mutations.observe(navigationTarget, { childList: true, subtree: true, characterData: true });
    return () => {
      observer.disconnect();
      mutations.disconnect();
    };
  }, [actionsElement, navigationTarget, panelElement, titleElement]);

  useLayoutEffect(() => {
    if (!chromeElement) return;
    const measure = () => setChromeHeight(chromeElement.getBoundingClientRect().height);
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(chromeElement);
    return () => observer.disconnect();
  }, [chromeElement]);

  return (
    // The root is a window surface, not a control: dragging it moves the window and
    // dropping a package onto it loads that package. Neither is a widget interaction,
    // and the keyboard equivalents live on the controls inside (close, minimize, the
    // file picker the drop target duplicates).
    // eslint-disable-next-line jsx-a11y/no-static-element-interactions
    <div
      ref={panelRef}
      data-floating-panel=""
      data-floating-panel-bounded={drag.bounded ? "true" : "false"}
      data-dragging={drag.isDragging ? "true" : undefined}
      data-snapped={drag.isSnapped ? "true" : undefined}
      onPointerDownCapture={managed?.toFront ?? drag.toFront}
      onDrop={dropTarget?.onDrop}
      onDragOver={dropTarget?.onDragOver}
      onDragLeave={dropTarget?.onDragLeave}
      style={panelStyle}
      className={cn(
        // Borderless (DESIGN.md §2.4): layered shadows give the draggable window a
        // clear edge without turning every surface into an outlined card.
        // Absolute inside the canvas, fixed over the viewport (drag.style sets the
        // matching `position` so this only decides the fallback box).
        isMobile ? "fixed" : drag.bounded ? "absolute" : "fixed",
        "group/floating-panel floating-panel-surface pointer-events-auto flex flex-col overflow-hidden rounded-concentric [--concentric-inset:0.5rem]",
        // Cap to the box, leaving a 2rem inset in the canvas so a default-spawned
        // window (and its bottom-right resize grip) always fits inside the
        // overflow-clip; or short of the composer over the viewport.
        drag.bounded
          ? "max-w-[calc(100%-2rem)] max-h-[calc(100%-2rem)]"
          : "max-w-[94vw] max-h-[calc(100dvh-10rem)]",
        // Mobile: full-screen sheet — position/size overrides beat the defaults.
        "max-md:inset-0 max-md:max-w-none max-md:max-h-none max-md:w-auto max-md:h-auto max-md:rounded-none max-md:translate-x-0 max-md:pt-[env(safe-area-inset-top)] max-md:pb-[env(safe-area-inset-bottom)]",
        !drag.pos && defaultPosClassName,
        collapsed && !isMobile ? collapsedWidth : className,
        autoFit && !isMobile && !managed && !collapsed && !expandedPreset && !drag.size && "h-auto",
        managed?.expanded && "max-w-none max-h-none rounded-none",
        dropTarget?.active && "ring-2 ring-amber-500/60",
        // Closed but mounted. `hidden` must come AFTER the hardcoded `flex` above:
        // cn() is tailwind-merge and the display group is last-wins, so placed earlier
        // a closed panel would still render. Mobile re-asserts `flex` (the sheet is a
        // flex column) and fades instead, keeping the slide-out it has today.
        !open &&
          "hidden max-md:flex max-md:opacity-0 max-md:translate-x-4 max-md:pointer-events-none",
        isMobile && "transition-[opacity,transform] duration-200"
      )}
    >
      {collapsed && !isMobile ? (
        <>
          <ButtonGroup label="Panel window controls"
            {...drag.handleProps}
            controlSize={FLOATING_CHROME_CONTROL_SIZE}
            data-floating-panel-handle=""
            className="flex min-h-11 shrink-0 cursor-grab select-none items-center gap-2 px-3 active:cursor-grabbing"
          >
            <GripHorizontal className="h-4 w-4 shrink-0 text-content-muted" aria-hidden="true" />
            {titleEl}
            <div className="flex-1" />
            <ActionButton
              action="expand"
              context="disclosure"
              onClick={toggleCollapsed}
              accessibleLabel="Expand panel"
              className="text-content-primary hover:bg-control-hover hover:text-content-strong active:bg-control-active"
            />
            <ActionButton
              action="close"
              context="windowChrome"
              onClick={onClose}
              accessibleLabel="Close panel"
              className="text-content-primary hover:bg-control-hover hover:text-content-strong active:bg-control-active"
            />
          </ButtonGroup>
          {summaryEl}
        </>
      ) : (
        <PanelNavigationContext.Provider value={navigationHost}>
          <PanelContextContext.Provider value={contextHost}>
          {/* Underlay drag strip spanning the full width of the chrome header */}
          <div
            {...dragHandleProps}
            data-floating-panel-drag-strip=""
            className="pointer-events-auto absolute inset-x-0 top-0 z-20 hidden cursor-grab select-none active:cursor-grabbing md:block"
            style={{ height: "var(--floating-panel-chrome-top, 3.5rem)" }}
            aria-hidden="true"
          />
          {/* Navigation and actions are two single-line islands. The measured action
              island determines the exact width available to navigation. */}
          <div ref={setChromeElement} data-panel-toolbar="" className={cn("pointer-events-none absolute z-30 flex-nowrap items-center justify-between gap-2 overflow-hidden", docked ? "inset-x-0 top-0 flex border-b border-control/80 bg-panel px-2" : "left-2 right-2 top-2 hidden md:flex")}>
            <ButtonGroup
              label="Panel navigation and options"
              floating={!docked}
              // The chrome band owns its density. Both islands sit on one row, so a
              // feature portaling navigation in must not pick its own control size:
              // the two sides then differ by 8px and the band reads as ragged.
              controlSize={FLOATING_CHROME_CONTROL_SIZE}
              className="pointer-events-auto min-w-0 flex-nowrap overflow-hidden cursor-grab active:cursor-grabbing"
              {...dragHandleProps}
            >
            {/* The grip and the panel's mark ARE the first item of this island, not a
                separate pill beside it. Two surfaces read as two groups and cost the gap
                between them; one reads as "where you are" and spends that width on tabs.
                No name here: the panel is identified by its mark and by the tab that is
                lit, and a word set in uppercase tracking was the widest thing in the
                corner while being the one thing you never click. It stays where it is the
                only identity there is — the collapsed pill and the mobile header. */}
            <div
              {...dragHandleProps}
              ref={setTitleElement}
              data-floating-panel-handle=""
              data-floating-panel-title=""
              className="pointer-events-auto flex h-7 shrink-0 cursor-grab select-none items-center rounded-sm px-1 text-content-muted active:cursor-grabbing"
              aria-label={`${title} — drag to move`}
            >
              {/* The grip alone. The panel's mark went the way its name did: a panel whose
                  content is a file tree or a plan already says what it is, and in a corner
                  that is capped, an icon you never click is width taken from the tabs. The
                  mark stays where it earns its place — the collapsed pill and the mobile
                  header, where there is no content to say it for you. */}
              <GripHorizontal className="h-4 w-4 shrink-0" aria-hidden="true" />
              {chromeTitle && (
                <span className="ml-2 max-w-32 truncate font-utility text-compact font-semibold text-content-primary">
                  {chromeTitle}
                </span>
              )}
            </div>
            <div
              ref={setNavigationTarget}
              data-floating-panel-navigation=""
              style={{ maxWidth: navigationSlotWidth }}
              className="pointer-events-auto flex min-w-0 max-w-full flex-nowrap items-center gap-1 overflow-hidden"
            >
              {primaryNavigation && (
                <div data-floating-panel-primary-navigation="" className="min-w-0 max-w-full shrink-0">
                  <AdaptiveControlGroup
                    kind="navigation"
                    ariaLabel={primaryNavigation.ariaLabel}
                    items={primaryNavigation.items}
                    availableWidth={navigationSlotWidth}
                    presentationOrder={primaryNavigation.presentationOrder}
                    collapsedContent={primaryNavigation.collapsedContent}
                  />
                </div>
              )}
              {hasContext && (
                <div
                  data-floating-panel-context=""
                  className="pointer-events-auto flex min-w-0 max-w-full flex-nowrap items-center gap-1 overflow-hidden"
                >
                  {panelContext && <div className="min-w-0 max-w-full">{panelContext}</div>}
                  <div
                    ref={setDesktopContextTarget}
                    className={cn(
                      "min-w-0",
                      portalContextPresent ? "max-w-full" : "hidden"
                    )}
                  />
                </div>
              )}
            </div>
            </ButtonGroup>
            <div
              ref={setActionsElement}
              data-floating-panel-actions=""
              className="pointer-events-auto ml-auto flex flex-nowrap items-center gap-2"
            >
              {(desktopPanelActions.length > 0 || managed?.canExpand || managed?.canFloat) && (
                <ButtonGroup
                  label="Panel actions"
                  floating={!docked}
                  controlSize={FLOATING_CHROME_CONTROL_SIZE}
                  className="flex-nowrap"
                >
                  {desktopPanelActions.length > 0 && (
                    <AdaptiveControlGroup
                      kind="actions"
                      ariaLabel="Panel actions"
                      items={desktopPanelActions}
                      availableWidth={Math.max(36, panelWidth - 96)}
                      presentationOrder={["collapsed"]}
                    />
                  )}
                  {managed?.canExpand && (
                    <ActionButton
                      action={managed.expanded ? "collapse" : "expand"}
                      context="toolbar"
                      onClick={managed.toggleExpanded}
                      accessibleLabel={managed.expanded ? "Exit full screen" : "Expand panel to full screen"}
                    />
                  )}
                  {managed?.canFloat && <IconButton label={managed.floating ? "Dock panel" : "Float panel"} onClick={managed.toggleFloating}>{managed.floating ? <PanelRightClose className="h-4 w-4" /> : <PanelRightOpen className="h-4 w-4" />}</IconButton>}
                </ButtonGroup>
              )}
              <div
                role="group"
                aria-label="Window controls"
                data-floating-panel-window-controls=""
                className="flex items-center"
              >
                <ActionButton
                  action="close"
                  context="windowChrome"
                  onClick={onClose}
                  accessibleLabel="Close panel"
                  controlSize={FLOATING_CHROME_CONTROL_SIZE}
                  className="text-content-primary hover:bg-control-hover hover:text-content-strong active:bg-control-active"
                />
              </div>
            </div>
          </div>

          <div
            {...dragHandleProps}
            data-floating-panel-handle=""
            className={cn("min-h-11 shrink-0 flex-nowrap cursor-grab select-none items-center gap-2 border-b border-control/80 bg-canvas/35 px-3 active:cursor-grabbing md:hidden", docked ? "hidden" : "flex")}
          >
            <GripHorizontal className="h-4 w-4 shrink-0 text-content-muted" aria-hidden="true" />
            {titleLabel}
            {hasContext && (
              <div
                ref={setMobileContextTarget}
                data-floating-panel-context=""
                className="pointer-events-auto min-w-0 max-w-32 shrink"
              />
            )}
            <div className="flex-1" />
            <ButtonGroup label="Panel actions" controlSize={FLOATING_CHROME_CONTROL_SIZE} className="ml-auto">
            <AdaptiveControlGroup kind="actions" ariaLabel="Panel actions" items={allPanelActions} presentationOrder={["icon", "collapsed"]} />
            <ActionButton
              action="close"
              context="windowChrome"
              onClick={onClose}
              accessibleLabel="Close panel"
              className="text-content-primary hover:bg-control-hover hover:text-content-strong active:bg-control-active"
            />
            </ButtonGroup>
          </div>
          <PanelActionContext.Provider value={registerPortalAction}>
            <div
              data-floating-panel-content=""
              className={cn(
                // Reserve the measured height when button groups wrap.
                "relative flex-1 min-h-0 overflow-y-auto overscroll-contain p-4 space-y-3 md:absolute md:inset-x-0 md:bottom-0 md:top-(--floating-panel-chrome-top)",
                bodyClassName,
                docked && "absolute inset-x-0 bottom-0 top-(--floating-panel-chrome-top)"
              )}
            >
              {emptyState ? (
                <EmptyState
                  icon={emptyState.icon}
                  title={emptyState.title}
                  hint={emptyState.hint}
                  className="min-h-full"
                />
              ) : children}
            </div>
          </PanelActionContext.Provider>
          {!isMobile && (!managed || managed.floating) && <ResizeGrip resizeProps={managed?.resizeProps ?? drag.resizeProps} />}
          </PanelContextContext.Provider>
        </PanelNavigationContext.Provider>
      )}
    </div>
  );
}
