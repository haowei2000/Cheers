import { useEffect, useRef, useState } from "react";
import { useLocation, useNavigate } from "react-router-dom";
import { AlertTriangle, Check, Clock3, Laptop, PauseCircle, Tag as TagIcon } from "@/components/icons/actions/action-icons";
import { ActionButton } from "@/components/icons/actions/action-button";
import { listHostSessions, type HostSession } from "@/api/sessionControl";
import { AsyncContent } from "@/components/ui/async-content";
import { Badge } from "@/components/ui/badge";
import { DateTimeText } from "@/components/ui/date-time-text";
import { Button } from "@/components/ui/button";
import { ConfirmDialog } from "@/components/ui/confirm-dialog";
import { MetaRow } from "@/components/ui/field";
import { IconButton } from "@/components/ui/icon-button";
import { ItemList, NavigationItem, OperationsItem } from "@/components/ui/item";
import { SettingsCard, SettingsCardSection } from "@/components/ui/settings-card";
import { messageOf, notify } from "@/lib/notify";
import { hostDisplayName } from "@/lib/hostName";
import type { FleetHost } from "@/api/fleet";
import { deleteMyHost, type Host } from "@/api/hosts";
import { HostDetailPanel } from "@/features/bots/HostItem";
import { TagList } from "@/features/tags/TagList";
import { TagPickerDialog } from "@/features/tags/TagPickerDialog";
import { useEntityTags } from "@/features/tags/useEntityTags";

function HostBindingSessions({ binding, showBotName, onOpenSession }: {
  binding: FleetHost;
  showBotName: boolean;
  onOpenSession?: (binding: FleetHost, session: HostSession) => void;
}) {
  const [sessions, setSessions] = useState<HostSession[]>([]);
  const [cursor, setCursor] = useState<string | null>(null);
  const [loading, setLoading] = useState(binding.online);
  const [loadingMore, setLoadingMore] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [moreError, setMoreError] = useState<string | null>(null);
  const [revision, setRevision] = useState(0);
  const generation = useRef(0);

  useEffect(() => {
    const request = ++generation.current;
    setSessions([]);
    setCursor(null);
    setError(null);
    setMoreError(null);
    if (!binding.online) { setLoading(false); return; }
    setLoading(true);
    listHostSessions(binding.bot_id).then((page) => {
      if (generation.current !== request) return;
      setSessions(page.sessions);
      setCursor(page.next_cursor);
    }).catch((cause) => {
      if (generation.current === request) setError(messageOf(cause));
    }).finally(() => {
      if (generation.current === request) setLoading(false);
    });
    return () => { generation.current += 1; };
  }, [binding.bot_id, binding.online, revision]);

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

  return <div className="space-y-3">
    {showBotName && <h3 className="font-utility text-regular font-medium text-content-primary">{binding.bot_name}</h3>}
    {!binding.online ? <p className="font-utility text-regular text-content-muted">Agent offline. Its sessions will appear when it reconnects.</p>
      : <AsyncContent loading={loading} error={error} onRetry={() => setRevision((value) => value + 1)}>
        {sessions.length === 0 ? <p className="font-utility text-regular text-content-muted">No sessions reported by this agent.</p>
          : <ItemList presentationLevel="max" controlSize="regular" aria-label={`${binding.bot_name} sessions`}>
            {sessions.map((session) => <OperationsItem key={session.session_id}
              title={session.title || session.session_id}
              subtitle={session.cwd || "Working directory unavailable"}
              metadata={session.updated_at ? <>Updated <DateTimeText value={session.updated_at} /></> : undefined}
              criticalStatus={!session.cwd_allowed ? <Badge tone="warning" icon={AlertTriangle} title={session.cwd_error ?? undefined}>Folder unavailable</Badge> : undefined}
              status={<Badge tone={session.already_attached ? "success" : "neutral"}
                icon={session.already_attached ? Check : undefined}>
                {session.already_attached ? "Attached to Cheers" : "Not attached"}
              </Badge>}
              actions={!session.already_attached && session.cwd_allowed && onOpenSession ?
                <Button action="open" content="text" variant="secondary" controlSize="compact"
                  onClick={() => onOpenSession(binding, session)}>Open as channel</Button> : undefined}
            />)}
          </ItemList>}
        {moreError && <p role="alert" className="font-utility text-compact text-danger-400">{moreError}</p>}
        {cursor && <Button action="more" content="text" variant="ghost" controlSize="regular"
          loading={loadingMore} onClick={() => void loadMore()} aria-label={`Load more ${binding.bot_name} sessions`} />}
      </AsyncContent>}
  </div>;
}

export function FleetHostDetail({ host, binding, bindings, tab = "device", onOpenSession, onChanged }: {
  host?: Host;
  binding?: FleetHost;
  bindings: FleetHost[];
  tab?: "device" | "agent" | "connection" | "sessions";
  onOpenSession?: (binding: FleetHost, session: HostSession) => void;
  onChanged: () => void | Promise<void>;
}) {
  const navigate = useNavigate();
  const location = useLocation();
  const [sessionsRevision, setSessionsRevision] = useState(0);
  const [confirmDelete, setConfirmDelete] = useState(false);
  const [deleting, setDeleting] = useState(false);
  const [tagPickerOpen, setTagPickerOpen] = useState(false);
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

  const activeBindings = bindings.filter((item) => item.status === "active");
  return <div className="space-y-4">
    {tab === "device" && host && <SettingsCard title="Device" icon={Laptop}
      actions={<Button action="delete" content="text" variant="danger" controlSize="regular"
        onClick={() => setConfirmDelete(true)}>Delete host</Button>}
      description="Device identity and lifecycle reported by Cheers.">
      <div className="space-y-3">
        <MetaRow label="Name">{hostDisplayName(host.device_name, host.host_id, host.status === "pending")}</MetaRow>
        <MetaRow label="Status">{host.revoked_at
          ? <Badge tone="neutral">Revoked</Badge>
          : host.status === "pending"
          ? <Badge tone="warning" icon={Clock3}>Waiting for pairing</Badge>
          : host.status === "active"
            ? <Badge tone="success" icon={Check}>Active</Badge>
            : <Badge tone="neutral" icon={PauseCircle}>Disabled</Badge>}</MetaRow>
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
          subtitle={item.agent_type} status={<Badge tone={item.status === "active" ? "success" : item.status === "pending" ? "warning" : "neutral"}>
            {item.status === "active" ? "Active" : item.status === "pending" ? "Waiting for pairing" : "Standby"}
          </Badge>} selected={item.bot_id === binding?.bot_id}
          onClick={() => navigate(`/fleet/hosts/${item.host_id}/${item.bot_id}`, { state: location.state })} />)}
      </ItemList>
    </SettingsCard>}

    {tab === "sessions" && <SettingsCard title="Agent sessions" description="Sessions reported by the host agent, including conversations started outside Cheers." actions={activeBindings.some((item) => item.online) ?
      <ActionButton action="refresh" context="windowChrome" accessibleLabel="Refresh agent sessions"
        controlSize="compact" onClick={() => setSessionsRevision((value) => value + 1)} /> : undefined}>
      {activeBindings.length > 0 ? <div className="space-y-4">
        {activeBindings.map((item) =>
          <HostBindingSessions key={`${item.bot_id}:${sessionsRevision}`} binding={item} showBotName={bindings.length > 1} onOpenSession={onOpenSession} />)}
      </div> : <p className="font-utility text-regular text-content-muted">No active agent connection. Bind and activate a bot to browse its sessions.</p>}
    </SettingsCard>}

    {(tab === "agent" || tab === "connection") && (binding
      ? <HostDetailPanel key={binding.bot_id} item={binding} view={tab} onChanged={onChanged}
          onOpenBotSettings={() => navigate(`/fleet/bots/${binding.bot_id}/agent`, { state: { from: location.pathname } })} />
      : <SettingsCard title={tab === "agent" ? "Agent" : "Connection"}>
          <p className="font-utility text-regular text-content-muted">Bind a bot to view its {tab} details.</p>
        </SettingsCard>)}
    {confirmDelete && host && <ConfirmDialog title="Delete this host?" confirmAction="delete" busy={deleting}
      onClose={() => setConfirmDelete(false)} onConfirm={() => void removeHost()}>
      <p><strong className="text-content-primary">{hostDisplayName(host.device_name, host.host_id, host.status === "pending")}</strong> will lose its connection and be removed from your hosts. Pair it again to reconnect it.</p>
    </ConfirmDialog>}
    {tagPickerOpen && hostUri && <TagPickerDialog targetUri={hostUri} title="Host tags" onClose={() => setTagPickerOpen(false)} />}
  </div>;
}
