import { AnnotationsLauncher } from "@/features/annotations/AnnotationProvider";
import { useCallback, useEffect, useRef, useState, type KeyboardEvent } from "react";
import { Activity, Check, LayoutGrid, Monitor, Settings, Users } from "@/components/icons/actions/action-icons";
import { Button } from "@/components/ui/button";
import { ControlTrigger } from "@/components/ui/control-trigger";
import { controlIconClasses } from "@/components/ui/control-size";
import { IconButton } from "@/components/ui/icon-button";
import { usePopoverDismiss } from "@/components/ui/popover";
import { MembersPopover } from "./MembersPopover";
import { PopoverPanel } from "@/components/ui/popover";
import { MenuOption } from "@/components/ui/menu-option";
import { useContextSurface, type ContextAction } from "@/components/ui/context-actions";
import { cn } from "@/lib/cn";
import { LANE_WINDOWS } from "@/features/chat/panels/laneWindows";
import type { PanelContribution } from "@/features/chat/panels/registry";
import type { SpawnKind } from "@/features/chat/workbench/laneSnap";
import type { MemberItem } from "@/types";

type Props = {
  channelId: string;
  isDm: boolean;
  memberCount: number;
  onlineCount: number;
  filesOpen: boolean;
  workspaceOpen: boolean;
  viewBoardOpen: boolean;
  workbenchOpen: boolean;
  activityOpen?: boolean;
  onManage: () => void;
  currentUserId?: string;
  onMentionMember?: (member: MemberItem) => void;
  onStartDm?: (member: MemberItem) => void;
  onToggleFiles: () => void;
  onToggleWorkspace: () => void;
  onToggleViewBoard: () => void;
  onToggleWorkbench: () => void;
  onToggleActivity?: () => void;
  /** Lane boards for this channel's profile — built-in and package-contributed alike. */
  boards: PanelContribution[];
  /** Open the ViewBoard focused on a board. */
  onOpenBoard: (id: string) => void;
};

export function ChannelToolbar(props: Props) {
  // Size comes from the host bar (window titlebar or inline channel header), so
  // these controls match its navigation buttons instead of picking their own.
  const iconClass = controlIconClasses.compact;
  const [membersOpen, setMembersOpen] = useState(false);
  const membersRootRef = useRef<HTMLDivElement>(null);
  const closeMembers = useCallback(() => setMembersOpen(false), []);
  usePopoverDismiss(membersOpen, closeMembers, membersRootRef);
  useEffect(() => setMembersOpen(false), [props.channelId]);

  const [panelsOpen, setPanelsOpen] = useState(false);
  const panelsRootRef = useRef<HTMLDivElement>(null);
  const panelsButtonRef = useRef<HTMLButtonElement>(null);
  const panelsMenuRef = useRef<HTMLDivElement>(null);
  const closePanels = useCallback(() => setPanelsOpen(false), []);
  usePopoverDismiss(panelsOpen, closePanels, panelsRootRef);
  useEffect(() => setPanelsOpen(false), [props.channelId]);

  useEffect(() => {
    if (!panelsOpen) return;
    const frame = window.requestAnimationFrame(() => {
      const active = panelsMenuRef.current?.querySelector<HTMLButtonElement>(
        "[role='menuitemcheckbox'][aria-checked='true']:not(:disabled)",
      );
      const first = panelsMenuRef.current?.querySelector<HTMLButtonElement>(
        "[role^='menuitem']:not(:disabled)",
      );
      (active ?? first)?.focus();
    });
    return () => window.cancelAnimationFrame(frame);
  }, [panelsOpen]);

  const onPanelsMenuKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    if (event.key === "Escape") {
      event.preventDefault();
      closePanels();
      panelsButtonRef.current?.focus();
      return;
    }
    if (!["ArrowDown", "ArrowUp", "Home", "End"].includes(event.key)) return;
    const items = Array.from(
      panelsMenuRef.current?.querySelectorAll<HTMLButtonElement>("[role^='menuitem']:not(:disabled)") ?? [],
    );
    if (!items.length) return;
    event.preventDefault();
    const current = items.indexOf(document.activeElement as HTMLButtonElement);
    const next = event.key === "Home"
      ? 0
      : event.key === "End"
        ? items.length - 1
        : (current + (event.key === "ArrowUp" ? -1 : 1) + items.length) % items.length;
    items[next]?.focus();
  };

  // Window open-state and toggles stay keyed by SpawnKind — ChannelView owns each
  // window's own props, so the picker only needs identity plus on/off.
  const windowOpen: Record<SpawnKind, boolean> = {
    files: props.filesOpen,
    workspace: props.workspaceOpen,
    viewboard: props.viewBoardOpen,
    workbench: props.workbenchOpen,
    activity: props.activityOpen ?? false,
    annotations: false,
  };
  const toggleWindow: Record<SpawnKind, () => void> = {
    files: props.onToggleFiles,
    workspace: props.onToggleWorkspace,
    viewboard: props.onToggleViewBoard,
    workbench: props.onToggleWorkbench,
    activity: props.onToggleActivity ?? (() => {}),
    annotations: () => {},
  };
  const panelContextSurface = useContextSurface({
    surfaceRef: panelsButtonRef,
    actions: () => {
      const actions: ContextAction[] = [
        {
          id: "open-picker",
          label: "Open panels picker",
          icon: <LayoutGrid className="h-4 w-4" />,
          run: () => setPanelsOpen(true),
        },
      ];
      for (const { id, title, icon: Icon } of LANE_WINDOWS) {
        actions.push({
          id: `toggle-${id}`,
          label: `${windowOpen[id] ? "Hide" : "Show"} ${title}`,
          icon: windowOpen[id] ? <Check className="h-4 w-4" /> : <Icon className="h-4 w-4" />,
          group: "secondary",
          run: () => {
            closePanels();
            toggleWindow[id]();
          },
        });
      }
      for (const board of props.boards) {
        const Icon = board.icon;
        actions.push({
          id: `board-${board.id}`,
          label: `Open ${board.title}`,
          icon: Icon ? <Icon className="h-4 w-4" /> : undefined,
          group: "secondary",
          run: () => {
            props.onOpenBoard(board.id);
            closePanels();
          },
        });
      }
      return actions;
    },
  });

  const viewBoardWindow = LANE_WINDOWS.find(({ id }) => id === "viewboard");
  const artifactsWindow = LANE_WINDOWS.find(({ id }) => id === "workbench");
  const hostWindow = LANE_WINDOWS.find(({ id }) => id === "workspace");
  const activityBoard = props.boards.find((b) => b.id === "activity");

  // Toolbar ordering: icon+text → icon → Settings.
  return (
    <>
      {viewBoardWindow && (
        <ControlTrigger
          controlSize="compact"
          controlWidth="content"
          type="button"
          title={viewBoardWindow.title}
          aria-label={viewBoardWindow.title}
          selected={windowOpen[viewBoardWindow.id]}
          aria-pressed={windowOpen[viewBoardWindow.id]}
          onClick={toggleWindow[viewBoardWindow.id]}
          className={cn("hidden md:inline-flex", props.viewBoardOpen && "md:hidden")}
        >
          <viewBoardWindow.icon className={iconClass} aria-hidden="true" />
          <span className="hidden text-compact font-utility lg:inline">{viewBoardWindow.title}</span>
        </ControlTrigger>
      )}
      {(props.onToggleActivity || activityBoard) && (
        <ControlTrigger
          controlSize="compact"
          controlWidth="content"
          type="button"
          title="Activity Stacks"
          aria-label="Activity Stacks"
          selected={props.activityOpen}
          aria-pressed={props.activityOpen}
          onClick={() =>
            props.onToggleActivity
              ? props.onToggleActivity()
              : activityBoard && props.onOpenBoard(activityBoard.id)
          }
          className={cn("hidden md:inline-flex", props.activityOpen && "md:hidden")}
        >
          <Activity className={iconClass} aria-hidden="true" />
          <span className="hidden text-compact font-utility lg:inline">Activity</span>
        </ControlTrigger>
      )}
      <AnnotationsLauncher showLabel />
      <div className="relative hidden md:block" ref={membersRootRef}>
        <ControlTrigger
          controlSize="compact"
          controlWidth="content"
          type="button"
          onClick={() => setMembersOpen((open) => !open)}
          title={
            props.onlineCount > 0
              ? `Channel roster (${props.memberCount || 0} members, ${props.onlineCount} online)`
              : `Channel roster (${props.memberCount || 0})`
          }
          aria-label={
            props.onlineCount > 0
              ? `Channel roster: ${props.memberCount || 0} members, ${props.onlineCount} online`
              : `Channel roster: ${props.memberCount || 0} members`
          }
          aria-expanded={membersOpen}
          aria-haspopup="dialog"
          selected={membersOpen}
        >
          <Users className={iconClass} aria-hidden="true" />
          <span className="font-code text-compact tabular-nums">
            {props.memberCount || 0}
          </span>
        </ControlTrigger>
        {membersOpen && (
          <MembersPopover
            channelId={props.channelId}
            isDm={props.isDm}
            onManage={props.onManage}
            onClose={closeMembers}
            currentUserId={props.currentUserId}
            onMention={props.onMentionMember}
            onStartDm={props.onStartDm}
          />
        )}
      </div>

      {artifactsWindow && (
        <IconButton
          label={artifactsWindow.title}
          title={artifactsWindow.title}
          selected={windowOpen[artifactsWindow.id]}
          aria-pressed={windowOpen[artifactsWindow.id]}
          onClick={toggleWindow[artifactsWindow.id]}
          className="hidden md:inline-flex"
        >
          <artifactsWindow.icon className={iconClass} aria-hidden="true" />
        </IconButton>
      )}
      {hostWindow && (
        <IconButton
          label={hostWindow.title}
          title={hostWindow.title}
          selected={windowOpen[hostWindow.id]}
          aria-pressed={windowOpen[hostWindow.id]}
          onClick={toggleWindow[hostWindow.id]}
          className="hidden md:inline-flex"
        >
          <Monitor className={iconClass} aria-hidden="true" />
        </IconButton>
      )}

      {/* Boards picker (desktop promotes key windows directly to the toolbar; mobile keeps all here). */}
      <div className="relative" ref={panelsRootRef}>
        <Button
          ref={panelsButtonRef}
          variant="ghost"
          onClick={() => setPanelsOpen((open) => !open)}
          onContextMenu={panelContextSurface.onContextMenu}
          onKeyDown={panelContextSurface.onKeyDown}
          onPointerDown={panelContextSurface.onPointerDown}
          onPointerMove={panelContextSurface.onPointerMove}
          onPointerUp={panelContextSurface.onPointerUp}
          onPointerCancel={panelContextSurface.onPointerCancel}
          onPointerLeave={panelContextSurface.onPointerLeave}
          onClickCapture={panelContextSurface.onClickCapture}
          title="Boards"
          aria-label="Boards"
          aria-expanded={panelsOpen}
          aria-haspopup="menu"
          content="icon"
          selected={panelsOpen}
        >
          <LayoutGrid className={iconClass} aria-hidden="true" />
        </Button>
        {panelsOpen && (
          <PopoverPanel
            placement="down"
            align="end"
            className="w-72 max-h-[70vh] overflow-y-auto p-1"
          >
            <div
              ref={panelsMenuRef}
              role="menu"
              tabIndex={-1}
              aria-label="Boards"
              onKeyDown={onPanelsMenuKeyDown}
            >
              <div className="md:hidden">
                <div className="px-2 pb-1 pt-1 text-minimal uppercase tracking-label text-content-muted">
                  Windows
                </div>
                {LANE_WINDOWS.map(({ id, title, icon: Icon, description }) => (
                  <MenuOption
                    key={id}
                    controlSize="regular"
                    label={title}
                    trailing={<span className="text-minimal text-content-muted">{description}</span>}
                    selected={windowOpen[id]}
                    role="menuitemcheckbox"
                    aria-checked={windowOpen[id]}
                    leading={<Icon className="h-3.5 w-3.5" aria-hidden="true" />}
                    onClick={() => {
                      toggleWindow[id]();
                      closePanels();
                    }}
                  />
                ))}
              </div>
              {props.boards.length > 0 && (
                <>
                  <div className="mt-1 px-2 pb-1 pt-1 text-minimal uppercase tracking-label text-content-muted md:mt-0">
                    Boards
                  </div>
                  {props.boards.map((board) => {
                    const Icon = board.icon;
                    return (
                      <MenuOption
                        key={board.id}
                        controlSize="regular"
                        label={board.title}
                        leading={Icon ? <Icon className="h-3.5 w-3.5" aria-hidden="true" /> : undefined}
                        onClick={() => {
                          props.onOpenBoard(board.id);
                          closePanels();
                        }}
                      />
                    );
                  })}
                </>
              )}
            </div>
          </PopoverPanel>
        )}
      </div>

      {!props.isDm && (
        <IconButton
          label="Channel settings"
          title="Channel settings"
          controlSize="compact"
          onClick={props.onManage}
        >
          <Settings className={iconClass} aria-hidden="true" />
        </IconButton>
      )}
    </>
  );
}
