import { useFocusOnOpen } from "@/hooks/useFocusOnOpen";
import { isActiveBinding } from "@/api/hosts";
import { SettingsSection } from "@/components/ui/settings-card";
import { AsyncContent } from "@/components/ui/async-content";
import { ConfirmDialog } from "@/components/ui/confirm-dialog";
import { ErrorState } from "@/components/ui/error-state";
import { PageLayout, PageSubTabs } from "@/components/ui/page-layout";
import { SectionNav } from "@/components/ui/section-nav";
import { ContentActionScope } from "@/components/ui/content-action-scope";
import { useCallback, useEffect, useMemo, useRef, useState, type ComponentType } from "react";
import { useLocation, useNavigate } from "react-router-dom";
import {
  History,
  Laptop,
  List as ListIcon,
  ShieldAlert,
} from "@/components/icons/actions/action-icons";
import toast from "react-hot-toast";
import { isTauri } from "@/lib/serverConfig";
import { ActionButton } from "@/components/icons/actions/action-button";
import { ButtonGroup } from "@/components/ui/button-group";
import { Input } from "@/components/ui/input";
import { BotIcon, FleetIcon } from "@/components/icons/features/editorial-icons";
import { MenuOption } from "@/components/ui/menu-option";
import { PopoverPanel, usePopoverDismiss } from "@/components/ui/popover";
import { Dialog } from "@/components/ui/dialog";
import { Select } from "@/components/ui/select";
import {
  getAllFleet, getFleetAudit, getFleetHosts,
  type FleetAuditEvent, type FleetBot, type FleetHost,
} from "@/api/fleet";
import { listBots } from "@/api/bots";
import { listMyHosts, type Host } from "@/api/hosts";
import { getPersonalWorkspace } from "@/api/workspaces";
import { attachSessionReference, type HostSession } from "@/api/sessionControl";
import { NewChannelDialog } from "@/features/chat/NewChannelDialog";
import { messageOf, notify } from "@/lib/notify";
import { hostDisplayName } from "@/lib/hostName";
import { useFleetLive } from "./useFleetLive";
import { CreateBotDialog } from "@/features/bots/CreateBotDialog";
import { CreateHostWizard } from "@/features/bots/CreateHostWizard";
import { BotDetailPanel, BotDetailTabs } from "@/features/bots/BotDetailPanel";
import type { BotItem } from "@/types";
import { FleetAudit } from "./FleetAudit";
import { FleetBots } from "./FleetBots";
import { FleetHosts } from "./FleetHosts";
import { FleetHostDetail, HostBindingSessions } from "./FleetHostDetail";
import { HostWorkspaceDialog } from "./HostWorkspaceDialog";
import { useChatStore } from "@/stores/chatStore";

const POLL_MS = 30_000;
type Section = "bots" | "hosts" | "sessions" | "audit";
type NavigationTarget = { path: string; from?: string; addHostBotId?: string };

const sections: Array<{ id: Section; label: string; icon: ComponentType<{ className?: string }> }> = [
  { id: "bots", label: "Bots", icon: BotIcon },
  { id: "hosts", label: "Hosts", icon: Laptop },
  { id: "sessions", label: "Sessions", icon: ListIcon },
  { id: "audit", label: "Audit", icon: History },
];

function sectionFromPath(pathname: string): Section {
  const value = pathname.split("/")[2];
  return value === "hosts" || value === "sessions" || value === "audit" ? value : "bots";
}
function botRoute(pathname: string): { botId?: string; tab?: string } {
  const [, , section, botId, tab] = pathname.split("/");
  return section === "bots" && botId ? { botId, tab } : {};
}
type HostTab = "device" | "agent" | "connection" | "sessions";
const hostTabs = [
  { id: "device", label: "Device" },
  { id: "agent", label: "Agent" },
  { id: "connection", label: "Connection" },
  { id: "sessions", label: "Sessions" },
] as const;
function hostRoute(pathname: string): { hostId?: string; botId?: string; tab: HostTab; selectedSession?: { botId: string; sessionId: string } } {
  const [, , section, hostId, segment, sessionBotId, sessionId] = pathname.split("/");
  if (section !== "hosts" || !hostId) return { tab: "device" };
  if (segment === "sessions" && sessionBotId && sessionId) {
    return { hostId, tab: "sessions", selectedSession: { botId: sessionBotId, sessionId: decodeURIComponent(sessionId) } };
  }
  if (segment === "device" || segment === "agent" || segment === "connection" || segment === "sessions") {
    return { hostId, tab: segment };
  }
  return { hostId, botId: segment, tab: segment ? "connection" : "device" };
}

function AddMenu({
  onNewBot,
  onHost,
  onRedeem,
}: {
  onNewBot: () => void;
  onHost: () => void;
  onRedeem?: () => void;
}) {
  const [open, setOpen] = useState(false);
  const rootRef = useRef<HTMLDivElement>(null);
  usePopoverDismiss(open, () => setOpen(false), rootRef);
  return <div className="relative" ref={rootRef}>
    <ActionButton action="add" context="toolbar" accessibleLabel="Create bot or host" onClick={() => setOpen((value) => !value)} />
    {open && <PopoverPanel placement="down" align="end" className="w-56 p-1">
      <MenuOption label="New bot" leading={<BotIcon className="h-4 w-4" />} onClick={() => { setOpen(false); onNewBot(); }} />
      <MenuOption label="Add host" leading={<Laptop className="h-4 w-4" />} onClick={() => { setOpen(false); onHost(); }} />
      {isTauri() && <MenuOption label="Use pairing code" leading={<ShieldAlert className="h-4 w-4" />} onClick={() => { setOpen(false); onRedeem?.(); }} />}
    </PopoverPanel>}
  </div>;
}

export default function FleetPage() {
  const navigate = useNavigate();
  const location = useLocation();
  const section = sectionFromPath(location.pathname);
  const route = botRoute(location.pathname);
  const hostDetail = hostRoute(location.pathname);
  const [bots, setBots] = useState<FleetBot[]>([]);
  const [hosts, setHosts] = useState<FleetHost[]>([]);
  const [myHosts, setMyHosts] = useState<Host[]>([]);
  const [audit, setAudit] = useState<FleetAuditEvent[]>([]);
  const [catalog, setCatalog] = useState<BotItem[]>([]);
  const [loading, setLoading] = useState(true);
  const [botEditorState, setBotEditorState] = useState({ dirty: false, busy: false });
  const [pendingNavigation, setPendingNavigation] = useState<NavigationTarget | null>(null);
  const [hostsLoaded, setHostsLoaded] = useState(false);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [hostsError, setHostsError] = useState<string | null>(null);
  const [myHostsError, setMyHostsError] = useState<string | null>(null);
  const [auditError, setAuditError] = useState<string | null>(null);
  const [refreshing, setRefreshing] = useState(false);
  const [createBotOpen, setCreateBotOpen] = useState(false);
  const [hostBotId, setHostBotId] = useState<string | undefined>();
  const [sessionChannel, setSessionChannel] = useState<{ workspaceId: string; binding: FleetHost; session: HostSession } | null>(null);
  const [attachTarget, setAttachTarget] = useState<{ binding: FleetHost; session: HostSession } | null>(null);
  const [attachWorkspaceId, setAttachWorkspaceId] = useState<string | null>(null);
  const [creatingChannelForAttach, setCreatingChannelForAttach] = useState(false);
  const [workspaceOpen, setWorkspaceOpen] = useState(false);
  const [sessionsRevision, setSessionsRevision] = useState(0);
  const [sessionSearchOpen, setSessionSearchOpen] = useState(false);
  const searchFieldRef = useFocusOnOpen<HTMLInputElement>(sessionSearchOpen);
  const [sessionSearchQuery, setSessionSearchQuery] = useState("");
  const [sessionFilterOpen, setSessionFilterOpen] = useState(false);
  const [sessionFilter, setSessionFilter] = useState<"all" | "available" | "attached">("all");
  const [sessionGroupBy, setSessionGroupBy] = useState<"none" | "bot" | "host" | "repository" | "worktree">("none");
  const sessionSearchRef = useRef<HTMLDivElement>(null);
  const sessionFilterRef = useRef<HTMLDivElement>(null);
  usePopoverDismiss(sessionSearchOpen, () => setSessionSearchOpen(false), sessionSearchRef);
  usePopoverDismiss(sessionFilterOpen, () => setSessionFilterOpen(false), sessionFilterRef);

  const applyFleet = useCallback((fleet: Awaited<ReturnType<typeof getAllFleet>>) => {
    setBots(fleet.bots);
  }, []);

  const refresh = useCallback(async (quiet = false) => {
    if (!quiet) setRefreshing(true);
    // Roster and catalog gate the first paint; hosts and the audit feed fill in
    // when they land instead of holding the whole page on the slowest request.
    const extras = Promise.allSettled([
      getFleetHosts().then(setHosts),
      listMyHosts().then(setMyHosts),
      getFleetAudit({ limit: 100 }).then((result) => setAudit(result.events)),
    ]);
    try {
      const [fleet, botCatalog] = await Promise.all([getAllFleet(), listBots()]);
      applyFleet(fleet);
      setCatalog(botCatalog);
      setLoadError(null);
    } catch (error) { setLoadError(error instanceof Error ? error.message : "Couldn't load Fleet"); }
    finally { setLoading(false); }
    const [fleetHostsResult, myHostsResult, auditResult] = await extras;
    setHostsLoaded(true);
    setHostsError(fleetHostsResult.status === "rejected"
      ? fleetHostsResult.reason instanceof Error ? fleetHostsResult.reason.message : "Couldn't load hosts" : null);
    setMyHostsError(myHostsResult.status === "rejected"
      ? myHostsResult.reason instanceof Error ? myHostsResult.reason.message : "Couldn't load your hosts" : null);
    setAuditError(auditResult.status === "rejected" ? auditResult.reason instanceof Error ? auditResult.reason.message : "Couldn't load audit history" : null);
    if (!quiet) setRefreshing(false);
  }, [applyFleet]);

  // Channel activity only moves approvals, liveness and sessions; the catalog,
  // hosts and audit feed follow the slower poll.
  const refreshLive = useCallback(async () => {
    try { applyFleet(await getAllFleet()); } catch { /* the next poll retries */ }
  }, [applyFleet]);

  useEffect(() => {
    void refresh();
    const timer = window.setInterval(() => void refresh(true), POLL_MS);
    return () => window.clearInterval(timer);
  }, [refresh]);

  const liveChannelIds = useMemo(() => [...new Set(bots.flatMap((bot) => bot.channels?.map((item) => item.channel_id) ?? (bot.channel_id ? [bot.channel_id] : [])))], [bots]);
  useFleetLive(liveChannelIds, () => void refreshLive());
  const selectedBot = catalog.find((bot) => bot.bot_id === route.botId);
  const selectedHost = hosts.find((host) => host.host_id === hostDetail.hostId && host.bot_id === hostDetail.botId);
  const ownedHost = myHosts.find((host) => host.host_id === hostDetail.hostId);
  const hostBindings = hosts.filter((host) => host.host_id === hostDetail.hostId);
  const activeHostBinding = hostDetail.botId ? selectedHost : hostBindings.find(isActiveBinding) ?? hostBindings[0];
  const hostDetailAvailable = hostDetail.botId ? Boolean(selectedHost) : Boolean(activeHostBinding || ownedHost);
  const hostDetailError = activeHostBinding || ownedHost ? null : hostsError ?? myHostsError ?? loadError;
  const manageableBots = catalog.filter((bot) => bot.can_manage);
  const selectedWorkspaceId = useChatStore((state) => state.selectedWorkspaceId);
  const selectedChannelId = useChatStore((state) => state.selectedChannelId);
  const workspaces = useChatStore((state) => state.workspaces);
  const activeSessionBindings = hosts.filter(isActiveBinding);
  const activeBindings = hostBindings.filter(isActiveBinding);
  const workspaceReady = Boolean(ownedHost) && activeBindings.length > 0
    && activeBindings.every((item) => item.online && manageableBots.some((bot) => bot.bot_id === item.bot_id));
  const detailOpen = Boolean(route.botId || hostDetail.hostId);
  const backToList = section === "hosts" ? "/fleet/hosts" : "/fleet/bots";
  const returnPath = (location.state as { from?: unknown } | null)?.from;
  const detailBack = typeof returnPath === "string" && (returnPath.startsWith("/fleet/") || returnPath.startsWith("/settings"))
    ? returnPath : backToList;
  const backLabel = detailBack.startsWith("/settings") ? "settings"
    : detailBack.startsWith("/fleet/bots") ? "bots" : "hosts";

  const handleWorkspaceCreated = useCallback((workspace: Parameters<NonNullable<React.ComponentProps<typeof HostWorkspaceDialog>["onCreated"]>>[0], channel?: Parameters<NonNullable<React.ComponentProps<typeof HostWorkspaceDialog>["onCreated"]>>[1]) => {
    const store = useChatStore.getState();
    store.setWorkspaces([...store.workspaces.filter((item) => item.workspace_id !== workspace.workspace_id), workspace]);
    store.selectWorkspace(workspace.workspace_id);
    if (channel) {
      store.upsertChannel(channel);
      store.selectChannel(channel.channel_id);
    }
    setWorkspaceOpen(false);
    navigate(channel ? `/chat/${workspace.workspace_id}/${channel.channel_id}` : `/chat/${workspace.workspace_id}`);
  }, [navigate]);

  const sessionsView = section === "sessions" || hostDetail.tab === "sessions";
  const sessionActions = sessionsView ? (
    <ButtonGroup label="Session actions" className="shrink-0 flex-nowrap">
      <div className="relative" ref={sessionSearchRef}>
        <ActionButton action="search" context="toolbar" accessibleLabel="Search sessions"
          onClick={() => { setSessionSearchOpen((value) => !value); setSessionFilterOpen(false); }} />
        {sessionSearchOpen && <PopoverPanel placement="down" align="end" className="w-64 p-3">
          <Input ref={searchFieldRef} value={sessionSearchQuery} onChange={(event) => setSessionSearchQuery(event.target.value)}
            placeholder="Search sessions" aria-label="Search sessions" controlSize="compact" />
        </PopoverPanel>}
      </div>
      {hostDetail.hostId && <ActionButton action="add" context="toolbar" accessibleLabel="Create workspace from host"
        title={workspaceReady ? "Create workspace from host" : "All active agents must be online and manageable"}
        disabled={!workspaceReady} onClick={() => setWorkspaceOpen(true)} />}
      <div className="relative" ref={sessionFilterRef}>
        <ActionButton action="filter" context="toolbar" accessibleLabel="Filter sessions"
          onClick={() => { setSessionFilterOpen((value) => !value); setSessionSearchOpen(false); }} />
        {sessionFilterOpen && <PopoverPanel placement="down" align="end" className="w-48 p-1">
          {(["all", "available", "attached"] as const).map((value) => <MenuOption key={value}
            label={value === "all" ? "All sessions" : value === "available" ? "Available" : "Attached"}
            selected={sessionFilter === value}
            onClick={() => { setSessionFilter(value); setSessionFilterOpen(false); }} />)}
          <div className="my-1 border-t border-control/80" />
          {([
            ["none", "No grouping"],
            ["bot", "By bot"],
            ["host", "By host"],
            ["repository", "By repository"],
            ["worktree", "By worktree"],
          ] as const).map(([value, label]) => <MenuOption key={value}
            label={label}
            selected={sessionGroupBy === value}
            onClick={() => { setSessionGroupBy(value); setSessionFilterOpen(false); }} />)}
        </PopoverPanel>}
      </div>
      <ActionButton action="refresh" context="windowChrome" accessibleLabel="Refresh sessions"
        onClick={() => setSessionsRevision((value) => value + 1)} />
    </ButtonGroup>
  ) : undefined;

  useEffect(() => {
    if (!botEditorState.dirty && !botEditorState.busy) return;
    const warn = (event: BeforeUnloadEvent) => { event.preventDefault(); event.returnValue = ""; };
    window.addEventListener("beforeunload", warn);
    return () => window.removeEventListener("beforeunload", warn);
  }, [botEditorState.dirty, botEditorState.busy]);

  useEffect(() => {
    if (!pendingNavigation || botEditorState.dirty || botEditorState.busy) return;
    setPendingNavigation(null);
    navigate(pendingNavigation.path, pendingNavigation.from ? { state: { from: pendingNavigation.from } } : undefined);
    if (pendingNavigation.addHostBotId) setHostBotId(pendingNavigation.addHostBotId);
  }, [pendingNavigation, botEditorState.dirty, botEditorState.busy, navigate]);

  function commitNavigation(target: NavigationTarget) {
    navigate(target.path, target.from ? { state: { from: target.from } } : undefined);
    if (target.addHostBotId) openHost(target.addHostBotId);
  }
  function navigateFromDetail(target: NavigationTarget) {
    if (route.botId && (botEditorState.dirty || botEditorState.busy)) {
      setPendingNavigation(target);
      return;
    }
    commitNavigation(target);
  }

  function openBot(botId: string, tab = "overview") { navigate(`/fleet/bots/${botId}/${tab}`, { state: { from: location.pathname } }); }
  function openHost(botId?: string) { setHostBotId(botId ?? ""); }
  async function openSessionAsChannel(binding: FleetHost, session: HostSession) {
    try {
      const workspace = await getPersonalWorkspace();
      setSessionChannel({ workspaceId: workspace.workspace_id, binding, session });
    } catch (error) {
      notify.error(messageOf(error));
    }
  }

  async function attachToCurrentChannel() {
    if (!attachTarget || !selectedWorkspaceId || !selectedChannelId) {
      toast.error("Open a channel before attaching a session.");
      return;
    }
    try {
      await attachSessionReference(selectedChannelId, attachTarget.binding.bot_id, attachTarget.session.session_id);
      setAttachTarget(null);
      navigate(`/chat/${selectedWorkspaceId}/${selectedChannelId}`);
    } catch (error) {
      toast.error(messageOf(error));
    }
  }

  const headerActions = (
    <>
      <AddMenu
        onNewBot={() => setCreateBotOpen(true)}
        onHost={() => openHost()}
        onRedeem={() => navigate("/fleet/hosts?redeem=1")}
      />
      <ActionButton
        action="refresh"
        context="windowChrome"
        accessibleLabel="Refresh Fleet"
        loading={refreshing}
        onClick={() => void refresh()}
      />
    </>
  );

  const activeSection = sections.find((item) => item.id === section);
  const detailName = section === "bots"
    ? selectedBot?.display_name || selectedBot?.username || "Bot details"
    : hostDetail.hostId
      ? hostDisplayName(activeHostBinding?.device_name || ownedHost?.device_name, hostDetail.hostId)
      : "Host details";

  return <PageLayout title="Fleet" icon={FleetIcon} description="Personal bot cockpit"
      sectionLabel={activeSection?.label} subSectionLabel={detailOpen ? detailName : undefined}
      onRootClick={() => navigateFromDetail({ path: "/fleet" })}
      onSectionClick={() => navigateFromDetail({ path: backToList })}
      onBack={detailOpen ? () => navigateFromDetail({ path: detailBack }) : undefined}
      backLabel={detailOpen ? `Back to ${backLabel}` : undefined}
      subNavigation={route.botId && selectedBot ? <BotDetailTabs tab={route.tab}
        onSelect={(tab) => navigate(`/fleet/bots/${selectedBot.bot_id}/${tab}`, { state: location.state })} />
        : hostDetail.hostId ? <PageSubTabs ariaLabel="Host details" items={hostTabs} selected={hostDetail.tab}
          onSelect={(tab) => navigate(`/fleet/hosts/${hostDetail.hostId}/${tab}`, { state: location.state })}
          actions={sessionActions} /> : undefined}
      navigation={<SectionNav
        ariaLabel="Fleet sections"
        items={sections}
        selected={section}
        onSelect={(id) => navigateFromDetail({ path: id === "bots" ? "/fleet" : `/fleet/${id}` })}
      />}>
<ContentActionScope>
        {detailOpen ? (
          <AsyncContent loading={section === "bots" ? loading : !hostsLoaded}
            error={section === "bots" ? loadError : hostDetailError}
            onRetry={() => void refresh()}>
            {section === "bots" ? (
              selectedBot ? <BotDetailPanel key={selectedBot.bot_id} bot={selectedBot}
                initialTab={route.tab} tabsInPage onEditorStateChange={setBotEditorState}
                onError={(message) => toast.error(message)} onChanged={() => void refresh(true)} onPoll={() => void refresh(true)}
                onAddHost={() => navigateFromDetail({ path: "/fleet/hosts", addHostBotId: selectedBot.bot_id })}
                onOpenHost={(hostId, botId) => navigateFromDetail({ path: `/fleet/hosts/${hostId}/${botId}`, from: location.pathname })} />
                : <ErrorState title="Bot unavailable" description="This bot may have been removed or you may no longer have access."
                    action={{ label: "Back to bots", onClick: () => navigate("/fleet/bots") }} />
            ) : hostDetailAvailable ? (
              <FleetHostDetail key={hostDetail.hostId} host={ownedHost} binding={activeHostBinding} tab={hostDetail.tab}
                bindings={hostBindings} selectedSession={hostDetail.selectedSession}
                sessionsRevision={sessionsRevision} sessionSearchQuery={sessionSearchQuery} sessionFilter={sessionFilter}
                sessionGroupBy={sessionGroupBy}
                onSelectSession={(item, session) => navigate(session
                  ? `/fleet/hosts/${item.host_id}/sessions/${item.bot_id}/${encodeURIComponent(session.session_id)}`
                  : `/fleet/hosts/${item.host_id}/sessions`, { state: location.state })}
                onChanged={() => refresh(true)} onOpenSession={(item, session) => void openSessionAsChannel(item, session)}
                onAttachSession={(item, session) => {
                  setAttachWorkspaceId(null);
                  setCreatingChannelForAttach(false);
                  setAttachTarget({ binding: item, session });
                }} />
            ) : <ErrorState title="Host unavailable" description="This host may have been removed or you may no longer have access."
                action={{ label: "Back to hosts", onClick: () => navigate("/fleet/hosts") }} />}
          </AsyncContent>
        ) : (
        <SettingsSection title={activeSection?.label ?? "Fleet"} icon={activeSection?.icon}
          actions={section === "sessions" ? sessionActions : headerActions}>
        <div className="space-y-7">
        <AsyncContent loading={loading} error={loadError ?? (section === "hosts" ? hostsError : section === "audit" ? auditError : null)} onRetry={() => void refresh()}>
        {section === "bots" ? (
          <FleetBots bots={bots} onOpenBot={openBot} onCreateBot={() => setCreateBotOpen(true)} />
        ) : section === "hosts" ? (
          <FleetHosts items={hosts} myHosts={myHosts} refresh={async () => { await refresh(true); }}
            onAddHost={() => openHost()} onOpenHost={(hostId) => navigate(`/fleet/hosts/${hostId}`, { state: { from: location.pathname } })} />
        ) : section === "sessions" ? (
          activeSessionBindings.length > 0 ? <div className="space-y-4">
            {activeSessionBindings.map((item) => <HostBindingSessions key={`${item.host_id}:${item.bot_id}:${sessionsRevision}`}
              binding={item} showBotName localInventoryError={null}
              searchQuery={sessionSearchQuery} sessionFilter={sessionFilter}
              groupBy={sessionGroupBy}
              onSelectSession={(session) => navigate(session
                ? `/fleet/hosts/${item.host_id}/sessions/${item.bot_id}/${encodeURIComponent(session.session_id)}`
                : `/fleet/hosts/${item.host_id}/sessions`, { state: { from: "/fleet/sessions" } })}
              onOpenSession={(binding, session) => void openSessionAsChannel(binding, session)}
              onAttachSession={(binding, session) => {
                setAttachWorkspaceId(null);
                setCreatingChannelForAttach(false);
                setAttachTarget({ binding, session });
              }} />)}
          </div> : <p className="font-utility text-regular text-content-muted">No active agent connections reported sessions.</p>
        ) : (
          <FleetAudit events={audit} bots={bots} />
        )}
        </AsyncContent>
        </div>
        </SettingsSection>
        )}
        </ContentActionScope>

    {sessionChannel && <NewChannelDialog
      workspaceId={sessionChannel.workspaceId}
      initialSession={{ botId: sessionChannel.binding.bot_id, hostId: sessionChannel.binding.host_id, session: sessionChannel.session }}
      onClose={() => setSessionChannel(null)}
      onCreated={(channelId) => navigate(`/chat/${sessionChannel.workspaceId}/${channelId}`)}
    />}
    {createBotOpen && <CreateBotDialog onClose={() => setCreateBotOpen(false)} onCreated={(bot) => {
      setCreateBotOpen(false);
      // Seed from the POST response (it carries can_manage) rather than waiting
      // on the Fleet refetch: the wizard resolves its bot out of manageableBots.
      setCatalog((prev) => (prev.some((b) => b.bot_id === bot.bot_id) ? prev : [bot, ...prev]));
      // A bot identity can't do anything until a device runs it — continue there
      // instead of ending the flow on a row that has no runtime behind it.
      openHost(bot.bot_id);
      void refresh(true);
    }} />}
    {hostBotId !== undefined && <CreateHostWizard bots={manageableBots} initialBotId={hostBotId || undefined} onClose={() => setHostBotId(undefined)} onDone={() => void refresh()} />}
    {workspaceOpen && ownedHost && <HostWorkspaceDialog hostId={ownedHost.host_id} deviceName={ownedHost.device_name}
      bindings={activeBindings} onClose={() => setWorkspaceOpen(false)} onCreated={handleWorkspaceCreated} />}
    {attachTarget && !creatingChannelForAttach && <Dialog title="Attach session" onClose={() => setAttachTarget(null)}>
      <div className="space-y-3">
        <p className="font-utility text-regular text-content-secondary">Choose where to attach this session.</p>
        {selectedChannelId && <ActionButton action="attach" context="toolbar" accessibleLabel="Attach to current channel"
          wideLabel="Attach to current channel" onClick={() => void attachToCurrentChannel()} />}
        {workspaces.length > 0 && <Select aria-label="Workspace for new channel" controlSize="compact"
          value={attachWorkspaceId ?? selectedWorkspaceId ?? workspaces[0].workspace_id}
          onChange={(event) => setAttachWorkspaceId(event.target.value)}>
          {workspaces.map((workspace) => <option key={workspace.workspace_id} value={workspace.workspace_id}>{workspace.name}</option>)}
        </Select>}
        <ActionButton action="create" context="form" accessibleLabel="Create channel in a workspace"
          disabled={workspaces.length === 0}
          onClick={() => {
            setAttachWorkspaceId(attachWorkspaceId ?? selectedWorkspaceId ?? workspaces[0]?.workspace_id ?? null);
            setCreatingChannelForAttach(true);
          }} />
        {!selectedChannelId && <p className="text-caption text-content-muted">No channel is currently open.</p>}
      </div>
    </Dialog>}
    {attachTarget && creatingChannelForAttach && attachWorkspaceId && <NewChannelDialog workspaceId={attachWorkspaceId}
      initialSession={{ botId: attachTarget.binding.bot_id, hostId: attachTarget.binding.host_id, session: attachTarget.session }}
      onClose={() => { setCreatingChannelForAttach(false); setAttachWorkspaceId(null); setAttachTarget(null); }}
      onCreated={() => { setCreatingChannelForAttach(false); setAttachWorkspaceId(null); setAttachTarget(null); }} />}
    {pendingNavigation && <ConfirmDialog title="Leave bot details?" confirmAction="discard"
      busy={botEditorState.busy}
      onClose={() => setPendingNavigation(null)} onConfirm={() => {
        if (botEditorState.busy) return;
        const target = pendingNavigation;
        setPendingNavigation(null);
        commitNavigation(target);
      }}>
      {botEditorState.busy ? "Saving the bot description before leaving…" : "Unsaved description changes will be lost."}
    </ConfirmDialog>}

</PageLayout>;
}
