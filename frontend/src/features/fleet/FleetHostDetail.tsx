import { useEffect, useRef, useState } from "react";
import { useLocation, useNavigate } from "react-router-dom";
import { AlertTriangle, Check, Clock3, Laptop, PauseCircle } from "@/components/icons/actions/action-icons";
import { ActionButton } from "@/components/icons/actions/action-button";
import { listHostSessions, type HostSession } from "@/api/sessionControl";
import { AsyncContent } from "@/components/ui/async-content";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { ItemList, NavigationItem, OperationsItem } from "@/components/ui/item";
import { SettingsCard } from "@/components/ui/settings-card";
import { messageOf } from "@/lib/notify";
import type { FleetHost } from "@/api/fleet";
import type { Host } from "@/api/hosts";
import { HostDetailPanel } from "@/features/bots/HostItem";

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
              metadata={session.updated_at ? `Updated ${new Date(session.updated_at).toLocaleString()}` : undefined}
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

  const activeBindings = bindings.filter((item) => item.status === "active");
  return <div className="space-y-4">
    {tab === "device" && host && <SettingsCard title="Device" icon={Laptop}
      description="Operating system permissions are managed on the device. Allowed roots reflect connector policy, not macOS privacy grants.">
      <ItemList presentationLevel="medium" controlSize="regular">
        <OperationsItem title="Name" status={host.device_name} />
        <OperationsItem title="Status" status={host.status === "pending"
          ? <Badge tone="warning" icon={Clock3}>Waiting for pairing</Badge>
          : host.status === "active"
            ? <Badge tone="success" icon={Check}>Active</Badge>
            : <Badge tone="neutral" icon={PauseCircle}>Disabled</Badge>} />
        <OperationsItem title="Connector version" status={host.connector_version || <Badge tone="neutral">Not reported</Badge>} />
        <OperationsItem title="Allowed roots" status={host.allowed_roots.length || <Badge tone="neutral">None reported</Badge>} />
        <OperationsItem title="System permissions" status={<Badge tone="neutral">Managed on device</Badge>} />
        <OperationsItem title="Last seen" status={host.last_seen_at ? new Date(host.last_seen_at).toLocaleString() : <Badge tone="neutral">Not yet connected</Badge>} />
        <OperationsItem title="Registered" status={new Date(host.created_at).toLocaleString()} />
      </ItemList>
    </SettingsCard>}

    {tab === "agent" && binding && <SettingsCard title="Agent configuration">
      <ItemList presentationLevel="medium" controlSize="regular">
        <NavigationItem title="Bot settings" subtitle="Permissions and session configuration"
          onClick={() => navigate(`/fleet/bots/${binding.bot_id}/agent`, { state: { from: location.pathname } })} />
        <OperationsItem title="Skills" status={<Badge tone="neutral">Not reported by connector</Badge>} />
      </ItemList>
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
      </div> : <p className="font-utility text-regular text-content-muted">No active agent connection. Pair this host and activate a bot to browse its sessions.</p>}
    </SettingsCard>}

    {(tab === "agent" || tab === "connection") && (binding
      ? <HostDetailPanel key={binding.bot_id} item={binding} view={tab} onChanged={onChanged} />
      : <SettingsCard title={tab === "agent" ? "Agent" : "Connection"}>
          <p className="font-utility text-regular text-content-muted">Pair this host and bind a bot to view its {tab} details.</p>
        </SettingsCard>)}
  </div>;
}
