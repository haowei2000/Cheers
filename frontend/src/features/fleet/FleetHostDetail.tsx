import { useEffect, useRef, useState, type ReactElement } from "react";
import { useLocation, useNavigate } from "react-router-dom";
import { AlertTriangle, Check, Laptop, PauseCircle, Tag as TagIcon } from "@/components/icons/actions/action-icons";
import { ActionButton } from "@/components/icons/actions/action-button";
import { listHostSessions, type HostSession } from "@/api/sessionControl";
import { AsyncContent } from "@/components/ui/async-content";
import { Badge } from "@/components/ui/badge";
import { DateTimeText } from "@/components/ui/date-time-text";
import { FilePathText } from "@/components/ui/file-path-text";
import { Button } from "@/components/ui/button";
import { ConfirmDialog } from "@/components/ui/confirm-dialog";
import { CodeBlock } from "@/components/ui/code-block";
import { Dialog } from "@/components/ui/dialog";
import { PageSubTabs } from "@/components/ui/page-layout";
import { MetaRow } from "@/components/ui/field";
import { IconButton } from "@/components/ui/icon-button";
import { ItemList, ItemSection, NavigationItem, OperationsItem } from "@/components/ui/item";
import { SettingsCard, SettingsCardSection, SettingsSection } from "@/components/ui/settings-card";
import { messageOf, notify } from "@/lib/notify";
import { hostDisplayName } from "@/lib/hostName";
import { invokeDesktop } from "@/lib/desktop";
import { connectorAddAllowedRoots } from "@/lib/desktopConnector";
import { isTauri } from "@/lib/serverConfig";
import type { FleetHost } from "@/api/fleet";
import { listHostRepositories, type HostRepository } from "@/api/bots";
import { BotHostBindingStatus, ConnectionState, HostLifecycle, deleteMyHost, isActiveBinding, setHostDisabled, type Host } from "@/api/hosts";
import { HostDetailPanel } from "@/features/bots/HostItem";
import { TagList } from "@/features/tags/TagList";
import { TagPickerDialog } from "@/features/tags/TagPickerDialog";
import { useEntityTags } from "@/features/tags/useEntityTags";

interface LocalConnector { name: string; binding_id: string; config_path: string; runtime: "service" | "daemon" | "configuration" }
const ROOTS_ERROR = "cwd is outside local allowed workspace roots";
const shellQuote = (value: string) => `'${value.replaceAll("'", `'"'"'`)}'`;
const powerShellQuote = (value: string) => `'${value.replaceAll("'", "''")}'`;

export function HostBindingSessions({ binding, bindingId, localConnector, localInventoryError, showBotName, selectedSessionId, onSelectSession, onOpenSession, onAttachSession, searchQuery = "", sessionFilter = "all", groupBy = "none" }: {
  binding: FleetHost;
  bindingId?: string;
  localConnector?: LocalConnector;
  localInventoryError?: string | null;
  showBotName: boolean;
  selectedSessionId?: string;
  onSelectSession: (session: HostSession | null) => void;
  onOpenSession?: (binding: FleetHost, session: HostSession) => void;
  onAttachSession?: (binding: FleetHost, session: HostSession) => void;
  searchQuery?: string;
  sessionFilter?: "all" | "available" | "attached";
  groupBy?: "none" | "bot" | "host" | "repository" | "worktree";
}) {
  const [sessions, setSessions] = useState<HostSession[]>([]);
  const [cursor, setCursor] = useState<string | null>(null);
  const [loading, setLoading] = useState(binding.online);
  const [loadingMore, setLoadingMore] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [moreError, setMoreError] = useState<string | null>(null);
  const [revision, setRevision] = useState(0);
  const generation = useRef(0);
  const [grantSession, setGrantSession] = useState<HostSession | null>(null);
  const [grantBusy, setGrantBusy] = useState(false);
  const [grantError, setGrantError] = useState<string | null>(null);
  const [commandPlatform, setCommandPlatform] = useState<"unix" | "windows">("unix");
  const [repositories, setRepositories] = useState<HostRepository[]>([]);

  useEffect(() => {
    if (!binding.online) {
      setRepositories([]);
      return;
    }
    let active = true;
    listHostRepositories(binding.bot_id, binding.host_id)
      .then((result) => { if (active) setRepositories(result.repositories ?? []); })
      .catch(() => { if (active) setRepositories([]); });
    return () => { active = false; };
  }, [binding.bot_id, binding.host_id, binding.online]);

  async function grantFolder() {
    if (!grantSession || !localConnector?.config_path) return;
    setGrantBusy(true);
    setGrantError(null);
    try {
      await connectorAddAllowedRoots(localConnector.name, [grantSession.cwd], localConnector.binding_id);
      setGrantSession(null);
      setRevision((value) => value + 1);
    } catch (cause) {
      setGrantError(messageOf(cause));
    } finally {
      setGrantBusy(false);
    }
  }

  useEffect(() => {
    const request = ++generation.current;
    setSessions([]);
    setCursor(null);
    setError(null);
    setMoreError(null);
    setLoadingMore(false);
    if (!binding.online) { setLoading(false); return; }
    setLoading(true);
    listHostSessions(binding.bot_id).then(async (page) => {
      if (generation.current !== request) return;
      if (selectedSessionId) {
        const found = [...page.sessions];
        let next = page.next_cursor;
        const visited = new Set<string>();
        while (next && !found.some((session) => session.session_id === selectedSessionId)) {
          if (visited.has(next)) break;
          visited.add(next);
          const following = await listHostSessions(binding.bot_id, next);
          if (generation.current !== request) return;
          found.push(...following.sessions);
          next = following.next_cursor;
        }
        setSessions(found);
        setCursor(next);
      } else {
        setSessions(page.sessions);
        setCursor(page.next_cursor);
      }
    }).catch((cause) => {
      if (generation.current === request) setError(messageOf(cause));
    }).finally(() => {
      if (generation.current === request) setLoading(false);
    });
    return () => { generation.current += 1; };
  }, [binding.bot_id, binding.online, revision, selectedSessionId]);

  async function loadMore() {
    if (!cursor || loadingMore) return;
    const request = generation.current;
    setLoadingMore(true);
    setMoreError(null);
    try {
      const page = await listHostSessions(binding.bot_id, cursor);
      if (generation.current !== request) return;
      setSessions((previous) => {
        const seen = new Set(previous.map((session) => session.session_id));
        return [...previous, ...page.sessions.filter((session) => !seen.has(session.session_id))];
      });
      setCursor(page.next_cursor);
    } catch (cause) {
      if (generation.current === request) setMoreError(messageOf(cause));
    } finally {
      if (generation.current === request) setLoadingMore(false);
    }
  }

  const normalizedQuery = searchQuery.trim().toLocaleLowerCase();
  function repositoryFor(session: HostSession): HostRepository | undefined {
    return repositories
      .filter((repository) => session.cwd === repository.path || session.cwd.startsWith(`${repository.path.replace(/\/$/, "")}/`))
      .sort((left, right) => right.path.length - left.path.length)[0];
  }
  const visibleSessions = sessions.filter((session) => {
    if (sessionFilter === "available" && (session.already_attached || !session.cwd_allowed)) return false;
    if (sessionFilter === "attached" && !session.already_attached) return false;
    if (!normalizedQuery) return true;
    return [session.title, session.session_id, session.cwd].filter(Boolean).some((value) => value!.toLocaleLowerCase().includes(normalizedQuery));
  });
  const selectedSession = selectedSessionId ? sessions.find((session) => session.session_id === selectedSessionId) : undefined;
  const folderCommand = grantSession && bindingId
    ? `"$(command -v cce-acp-connector || printf '%s' "$HOME/.cheers/bin/cce-acp-connector")" allow-root --binding-id ${shellQuote(bindingId)} --path ${shellQuote(grantSession.cwd)}`
    : null;
  const windowsFolderCommand = grantSession && bindingId
    ? `$connector = (Get-Command cce-acp-connector.exe -ErrorAction SilentlyContinue).Source; if (-not $connector) { $connector = Join-Path $env:USERPROFILE '.cheers\\bin\\cce-acp-connector.exe' }; & $connector allow-root --binding-id ${powerShellQuote(bindingId)} --path ${powerShellQuote(grantSession.cwd)}`
    : null;
  const localIsWindows = Boolean(localConnector?.config_path && /^[A-Za-z]:[\\/]/.test(localConnector.config_path));
  const sessionAction = (session: HostSession) => !session.already_attached && session.cwd_error === ROOTS_ERROR && session.cwd ?
    <Button action="open" content="text" variant="secondary" controlSize="compact"
      onClick={() => { setGrantError(null); setGrantSession(session); }}>Folder access</Button>
    : !session.already_attached && session.cwd_allowed && onOpenSession ?
      <Button action="open" content="text" variant="secondary" controlSize="compact"
        onClick={() => onOpenSession(binding, session)}>Open as channel</Button> : undefined;
  const sessionItems = visibleSessions.map((session) => {
    const sessionTitle = session.title || session.session_id;
    const repository = repositoryFor(session);
    const sessionContext = [
      `Bot: ${binding.bot_name}`,
      `Host: ${binding.device_name}`,
      `Workdir: ${session.cwd}`,
      repository ? `Repository: ${repository.path}${repository.branch ? ` · ${repository.branch}` : ""}` : "Repository: Not detected",
      session.updated_at && new Date(session.updated_at).toLocaleString(),
    ].filter(Boolean).join(" · ");
    return <OperationsItem key={session.session_id}
    title={<span className="truncate" title={sessionContext || session.session_id}>{sessionTitle}</span>}
    criticalStatus={!session.cwd_allowed ? <Badge tone="warning" icon={AlertTriangle}
      title={session.cwd_error === ROOTS_ERROR
        ? "This folder is outside the connector's allowed roots."
        : session.cwd_error ?? undefined}>Folder unavailable</Badge> : undefined}
    status={<Badge tone={session.already_attached ? "success" : "neutral"}
      icon={session.already_attached ? Check : undefined}>
      {session.already_attached ? "Attached" : "Not attached"}
    </Badge>}
    aria-label={`View ${showBotName ? `${binding.bot_name} ` : ""}${sessionTitle}`}
    actions={<>
      <ActionButton action="open" context="toolbar" accessibleLabel="Review session" controlSize="compact"
        onClick={() => onSelectSession(session)} />
      {onAttachSession && !session.already_attached && session.cwd_allowed && <ActionButton action="attach" context="toolbar" accessibleLabel="Attach session" controlSize="compact"
        onClick={() => onAttachSession(binding, session)} />}
    </>}
    onClick={() => onSelectSession(session)}
  />;
  });
  const groupedItems = groupBy === "none"
    ? [{ key: "all", label: undefined, items: sessionItems }]
    : Array.from(visibleSessions.reduce((groups, session) => {
      const repository = repositoryFor(session);
      const label = groupBy === "bot" ? binding.bot_name
        : groupBy === "host" ? binding.device_name
        : groupBy === "repository" ? repository?.path ?? "No repository"
        : session.cwd;
      const key = `${groupBy}:${label}`;
      const entry = groups.get(key) ?? { key, label, items: [] as ReactElement[] };
      entry.items.push(sessionItems.find((item) => item.key === session.session_id)!);
      groups.set(key, entry);
      return groups;
    }, new Map<string, { key: string; label: string; items: ReactElement[] }>()).values());

  return <div className="space-y-3">
    {!binding.online ? <p className="font-utility text-regular text-content-muted">Agent offline. Its sessions will appear when it reconnects.</p>
      : <AsyncContent loading={loading} error={error} onRetry={() => setRevision((value) => value + 1)}>
        {selectedSessionId ? selectedSession ? <SettingsCard title={selectedSession.title || "Agent session"}
            actions={<ActionButton action="back" context="windowChrome" accessibleLabel="Back to sessions"
              controlSize="compact" onClick={() => onSelectSession(null)} />}>
            <div className="space-y-3">
              <MetaRow label="Bot">{binding.bot_name}</MetaRow>
              <MetaRow label="Host">{binding.device_name}</MetaRow>
              <MetaRow label="Session ID"><span className="min-w-0 break-all font-code">{selectedSession.session_id}</span></MetaRow>
              <MetaRow label="Workdir"><FilePathText value={selectedSession.cwd} wrap /></MetaRow>
              <MetaRow label="Git repository">{repositoryFor(selectedSession)
                ? <FilePathText value={`${repositoryFor(selectedSession)!.path}${repositoryFor(selectedSession)!.branch ? ` · ${repositoryFor(selectedSession)!.branch}` : ""}`} wrap />
                : <span className="text-content-muted">Not detected</span>}</MetaRow>
              <MetaRow label="Worktree"><FilePathText value={selectedSession.cwd} wrap /></MetaRow>
              {selectedSession.updated_at && <MetaRow label="Updated"><DateTimeText value={selectedSession.updated_at} /></MetaRow>}
              <MetaRow label="Access">{selectedSession.cwd_allowed
                ? <Badge tone="success" icon={Check}>Available</Badge>
                : <Badge tone="warning" icon={AlertTriangle}>Folder unavailable</Badge>}</MetaRow>
              <MetaRow label="Cheers">{selectedSession.already_attached
                ? <Badge tone="success" icon={Check}>Attached</Badge>
                : <Badge tone="neutral">Not attached</Badge>}</MetaRow>
              {sessionAction(selectedSession)}
            </div>
          </SettingsCard> : <SettingsCard title="Session unavailable"
            actions={<ActionButton action="back" context="windowChrome" accessibleLabel="Back to sessions"
              controlSize="compact" onClick={() => onSelectSession(null)} />}>
            <p className="font-utility text-regular text-content-muted">This agent did not report the requested session.</p>
          </SettingsCard>
        : visibleSessions.length === 0 ? <p className="font-utility text-regular text-content-muted">No matching sessions.</p>
          : groupBy === "none"
            ? <ItemList presentationLevel="minimal" controlSize="regular">{groupedItems[0]?.items}</ItemList>
            : <div className="space-y-3">
              {groupedItems.map((group) => (
                <ItemSection key={group.key} label={group.label} presentationLevel="minimal" controlSize="regular">
                  {group.items}
                </ItemSection>
              ))}
            </div>}
        {!selectedSessionId && moreError && <p role="alert" className="font-utility text-compact text-danger-400">{moreError}</p>}
        {!selectedSessionId && cursor && <Button action="more" content="text" variant="ghost" controlSize="regular"
          loading={loadingMore} onClick={() => void loadMore()} aria-label={`Load more ${binding.bot_name} sessions`}>Load more</Button>}
      </AsyncContent>}
    {grantSession && <Dialog title={localConnector?.config_path ? "Allow this session folder?" : "Folder access"}
      onClose={() => setGrantSession(null)} busy={grantBusy}>
      <div className="space-y-3 font-utility text-regular text-content-secondary">
        <p>{localConnector?.config_path
          ? <>Allow <strong className="text-content-primary">{binding.bot_name}</strong> on this {localIsWindows ? "Windows PC" : "Mac"} to access this folder and its contents:</>
          : <>This folder is outside <strong className="text-content-primary">{binding.bot_name}</strong>'s allowed roots on its host device:</>}</p>
        <FilePathText value={grantSession.cwd} wrap className="rounded-sm bg-zinc-800 p-2" />
        {localConnector?.config_path
          ? <p>This updates the local connector's allowed roots and restarts it. System file permissions may still require separate approval.</p>
          : <>
            {folderCommand && <PageSubTabs ariaLabel="Host operating system" selected={commandPlatform} onSelect={setCommandPlatform}
              items={[{ id: "unix", label: "macOS / Linux" }, { id: "windows", label: "Windows" }]} />}
            {commandPlatform === "windows"
              ? windowsFolderCommand && <CodeBlock code={windowsFolderCommand} copyable copyLabel="Copy Windows folder access command" wrap={false} />
              : folderCommand && <CodeBlock code={folderCommand} copyable copyLabel="Copy folder access command" wrap={false} />}
            {localInventoryError && <p role="alert" className="text-danger-400">Could not check local connectors: {localInventoryError}</p>}
            <p>{folderCommand
              ? "Run this on the host computer. It adds the folder to allowed roots and restarts an installed connector."
              : <>Open Cheers desktop on the host to approve this folder, or add it to <code>allowed_roots</code> in the local connector config and restart the service.</>}
              {" "}A browser cannot change the host's filesystem policy.</p>
          </>}
        {grantError && <p role="alert" className="text-danger-400">{grantError}</p>}
        <div className="flex justify-end gap-2">
          <Button action={localConnector?.config_path ? "cancel" : "close"} variant="secondary" controlSize="compact"
            disabled={grantBusy} onClick={() => setGrantSession(null)} />
          {localConnector?.config_path && <Button action="add" variant="primary" controlSize="compact"
            loading={grantBusy} onClick={() => void grantFolder()}>Allow folder</Button>}
        </div>
      </div>
    </Dialog>}
  </div>;
}

export function FleetHostDetail({ host, binding, bindings, tab = "device", selectedSession, onSelectSession, onOpenSession, onAttachSession, onChanged, sessionsRevision = 0, sessionSearchQuery = "", sessionFilter = "all", sessionGroupBy = "none" }: {
  host?: Host;
  binding?: FleetHost;
  bindings: FleetHost[];
  tab?: "device" | "agent" | "connection" | "sessions";
  selectedSession?: { botId: string; sessionId: string };
  onSelectSession?: (binding: FleetHost, session: HostSession | null) => void;
  onOpenSession?: (binding: FleetHost, session: HostSession) => void;
  onAttachSession?: (binding: FleetHost, session: HostSession) => void;
  onChanged: () => void | Promise<void>;
  sessionsRevision?: number;
  sessionSearchQuery?: string;
  sessionFilter?: "all" | "available" | "attached";
  sessionGroupBy?: "none" | "bot" | "host" | "repository" | "worktree";
}) {
  const navigate = useNavigate();
  const location = useLocation();
  const [confirmAvailability, setConfirmAvailability] = useState(false);
  const [changing, setChanging] = useState(false);
  const [confirmDelete, setConfirmDelete] = useState(false);
  const [deleting, setDeleting] = useState(false);
  const [tagPickerOpen, setTagPickerOpen] = useState(false);
  const [localConnectors, setLocalConnectors] = useState<LocalConnector[]>([]);
  const [localInventoryError, setLocalInventoryError] = useState<string | null>(null);
  useEffect(() => {
    if (!isTauri() || tab !== "sessions") return;
    let active = true;
    invokeDesktop<LocalConnector[]>("connector_local_list")
      .then((items) => { if (active) { setLocalConnectors(items); setLocalInventoryError(null); } })
      .catch((cause) => { if (active) { setLocalConnectors([]); setLocalInventoryError(messageOf(cause)); } });
    return () => { active = false; };
  }, [tab]);
  const hostUri = host?.uri ?? (binding ? `cheers:host/${binding.host_id}` : "");
  const tags = useEntityTags(hostUri ? [hostUri] : []);

  async function removeHost() {
    if (!host) return;
    setDeleting(true);
    try {
      await deleteMyHost(host.host_id);
      notify.success(`${host.device_name} deleted`);
      await onChanged();
      setConfirmDelete(false);
      navigate("/fleet/hosts");
    } catch (cause) {
      notify.error(messageOf(cause));
    } finally {
      setDeleting(false);
    }
  }

  const disabled = host?.status === HostLifecycle.Disabled;
  async function changeAvailability() {
    if (!host) return;
    setChanging(true);
    try {
      await setHostDisabled(host.host_id, !disabled);
      setConfirmAvailability(false);
      await onChanged();
    } catch (cause) {
      notify.error(messageOf(cause));
    } finally {
      setChanging(false);
    }
  }

  const activeBindings = bindings.filter(isActiveBinding);
  const sessionBindings = activeBindings.filter((item) => !selectedSession || item.bot_id === selectedSession.botId);
  return <div className="space-y-4">
    {tab === "device" && host && <SettingsCard title="Device" icon={Laptop}
      actions={<Button action="delete" content="text" variant="danger" controlSize="regular"
        onClick={() => setConfirmDelete(true)}>Delete host</Button>}
      description="Device identity and lifecycle reported by Cheers.">
      <div className="space-y-3">
        <MetaRow label="Name">{hostDisplayName(host.device_name, host.host_id)}</MetaRow>
        <MetaRow label="Status">{host.revoked_at
          ? <Badge tone="neutral">Revoked</Badge>
          : host.status === HostLifecycle.Active
            ? <Badge tone="success" icon={Check}>Active</Badge>
            : <Badge tone="neutral" icon={PauseCircle}>Disabled</Badge>}</MetaRow>
        <MetaRow label="Connection">{host.connection_state === ConnectionState.Online ? "Online"
          : host.connection_state === ConnectionState.Offline ? "Offline" : "Unknown"}</MetaRow>
        {!host.revoked_at && <MetaRow label="Device access">
          <Button action={disabled ? "enable" : "disable"} variant="secondary" onClick={() => setConfirmAvailability(true)}>
            {disabled ? "Enable" : "Disable"}
          </Button>
        </MetaRow>}
        {host.disconnected_at && <MetaRow label="Last disconnected"><DateTimeText value={host.disconnected_at} /></MetaRow>}
        {host.connector_version && <MetaRow label="Connector version">{host.connector_version}</MetaRow>}
        {host.last_seen_at && <MetaRow label="Last seen"><DateTimeText value={host.last_seen_at} /></MetaRow>}
        {host.connected_at && <MetaRow label="Last connected"><DateTimeText value={host.connected_at} /></MetaRow>}
        <MetaRow label="Registered"><DateTimeText value={host.created_at} /></MetaRow>
      </div>
      <SettingsCardSection title="Tags" className="mt-4" actions={<IconButton label="Manage host tags" controlSize="compact"
        onClick={() => setTagPickerOpen(true)}><TagIcon className="size-4" aria-hidden="true" /></IconButton>}>
        <TagList tags={tags[hostUri] ?? []} />
        {!tags[hostUri]?.length && <p className="text-caption text-content-muted">No tags</p>}
      </SettingsCardSection>
    </SettingsCard>}

    {tab === "agent" && bindings.length > 1 && <SettingsCard title="Bot bindings">
      <ItemList presentationLevel="medium" controlSize="regular">
        {bindings.map((item) => <NavigationItem key={item.bot_id} title={item.bot_name}
          subtitle={item.agent_type} status={<Badge tone={item.status === BotHostBindingStatus.Active ? "success" : item.status === BotHostBindingStatus.Disabled ? "warning" : "neutral"}>
            {item.status === BotHostBindingStatus.Active ? "Active" : item.status === BotHostBindingStatus.Disabled ? "Disabled" : "Standby"}
          </Badge>} selected={item.bot_id === binding?.bot_id}
          onClick={() => navigate(`/fleet/hosts/${item.host_id}/${item.bot_id}`, { state: location.state })} />)}
      </ItemList>
    </SettingsCard>}

    {tab === "sessions" && <SettingsSection>
      {sessionBindings.length > 0 ? <div className="space-y-4">
        {sessionBindings.map((item) =>
          <HostBindingSessions key={`${item.bot_id}:${sessionsRevision}`} binding={item}
            bindingId={host?.bindings.find((entry) => entry.bot_id === item.bot_id)?.binding_id}
            localConnector={localConnectors.find((connector) => connector.runtime !== "configuration" && host?.bindings.some((entry) =>
              entry.bot_id === item.bot_id && entry.binding_id === connector.binding_id))}
            localInventoryError={localInventoryError}
            showBotName={bindings.length > 1} selectedSessionId={selectedSession?.sessionId}
            onSelectSession={(session) => onSelectSession?.(item, session)} onOpenSession={onOpenSession} onAttachSession={onAttachSession}
            searchQuery={sessionSearchQuery} sessionFilter={sessionFilter} groupBy={sessionGroupBy} />)}
      </div> : <p className="font-utility text-regular text-content-muted">{selectedSession
        ? "This session's agent is no longer active on this host."
        : "No active agent connection. Bind and activate a bot to browse its sessions."}</p>}
    </SettingsSection>}

    {(tab === "agent" || tab === "connection") && (binding
      ? <HostDetailPanel key={binding.bot_id} item={binding} view={tab} onChanged={onChanged}
          onOpenBotSettings={() => navigate(`/fleet/bots/${binding.bot_id}/agent`, { state: { from: location.pathname } })} />
      : <SettingsCard title={tab === "agent" ? "Agent" : "Connection"}>
          <p className="font-utility text-regular text-content-muted">Bind a bot to view its {tab} details.</p>
        </SettingsCard>)}
    {confirmAvailability && host && <ConfirmDialog title={disabled ? "Enable this device?" : "Disable this device?"}
      confirmAction={disabled ? "enable" : "disable"} confirmLabel={disabled ? "Enable" : "Disable"} busy={changing}
      onClose={() => setConfirmAvailability(false)} onConfirm={() => void changeAvailability()}>
      {disabled ? "Bots with active bindings can reconnect using the existing device credential."
        : "All bots using this device will disconnect. Their bindings and the device credential will be preserved."}
    </ConfirmDialog>}
    {confirmDelete && host && <ConfirmDialog title="Delete this host?" confirmAction="delete" busy={deleting}
      onClose={() => setConfirmDelete(false)} onConfirm={() => void removeHost()}>
      <p><strong className="text-content-primary">{hostDisplayName(host.device_name, host.host_id)}</strong> will lose its connection and be removed from your hosts. Pair it again to reconnect it.</p>
    </ConfirmDialog>}
    {tagPickerOpen && hostUri && <TagPickerDialog targetUri={hostUri} title="Host tags" onClose={() => setTagPickerOpen(false)} />}
  </div>;
}
