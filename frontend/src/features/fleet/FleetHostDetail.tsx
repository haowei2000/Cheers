import { useEffect, useRef, useState } from "react";
import { useLocation, useNavigate } from "react-router-dom";
import { Laptop } from "@/components/icons/actions/action-icons";
import { ActionButton } from "@/components/icons/actions/action-button";
import { listHostSessions, type HostSession } from "@/api/sessionControl";
import { AsyncContent } from "@/components/ui/async-content";
import { Button } from "@/components/ui/button";
import { EmptyState } from "@/components/ui/empty-state";
import { ItemList, NavigationItem, OperationsItem } from "@/components/ui/item";
import { SettingsSection } from "@/components/ui/settings-card";
import { messageOf } from "@/lib/notify";
import type { FleetHost } from "@/api/fleet";
import type { Host } from "@/api/hosts";
import { HostDetailPanel } from "@/features/bots/HostItem";

function HostBindingSessions({ binding, showBotName }: { binding: FleetHost; showBotName: boolean }) {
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
    {!binding.online ? <p className="font-utility text-regular text-content-muted">Agent offline. Sessions are available when this binding reconnects.</p>
      : <AsyncContent loading={loading} error={error} onRetry={() => setRevision((value) => value + 1)}>
        {sessions.length === 0 ? <p className="font-utility text-regular text-content-muted">No sessions reported by this agent.</p>
          : <ItemList presentationLevel="max" controlSize="regular" aria-label={`${binding.bot_name} sessions`}>
            {sessions.map((session) => <OperationsItem key={session.session_id}
              title={session.title || session.session_id}
              subtitle={session.cwd || "Working directory unavailable"}
              metadata={session.updated_at ? `Updated ${new Date(session.updated_at).toLocaleString()}` : undefined}
              criticalStatus={!session.cwd_allowed ? <span className="text-warning-400" title={session.cwd_error ?? undefined}>Folder unavailable</span> : undefined}
              status={session.already_attached ? "Attached" : undefined}
            />)}
          </ItemList>}
        {moreError && <p role="alert" className="font-utility text-compact text-danger-400">{moreError}</p>}
        {cursor && <Button action="more" content="text" variant="ghost" controlSize="regular"
          loading={loadingMore} onClick={() => void loadMore()} aria-label={`Load more ${binding.bot_name} sessions`} />}
      </AsyncContent>}
  </div>;
}

export function FleetHostDetail({ host, binding, bindings, onChanged }: {
  host?: Host;
  binding?: FleetHost;
  bindings: FleetHost[];
  onChanged: () => void | Promise<void>;
}) {
  const navigate = useNavigate();
  const location = useLocation();
  const [sessionsRevision, setSessionsRevision] = useState(0);

  return <div className="space-y-6">
    {host && <SettingsSection title="Device" icon={Laptop}>
      <ItemList presentationLevel="medium" controlSize="regular">
        <OperationsItem title="Name" status={host.device_name} />
        <OperationsItem title="Status" status={host.status} />
        <OperationsItem title="Allowed roots" status={host.allowed_roots.length} />
        <OperationsItem title="Registered" status={new Date(host.created_at).toLocaleString()} />
      </ItemList>
    </SettingsSection>}

    {bindings.length > 1 && <SettingsSection title="Bot bindings">
      <ItemList presentationLevel="medium" controlSize="regular">
        {bindings.map((item) => <NavigationItem key={item.bot_id} title={item.bot_name}
          subtitle={item.agent_type} status={item.status} selected={item.bot_id === binding?.bot_id}
          onClick={() => navigate(`/fleet/hosts/${item.host_id}/${item.bot_id}`, { state: location.state })} />)}
      </ItemList>
    </SettingsSection>}

    <SettingsSection title="Agent sessions" actions={bindings.some((item) => item.status === "active" && item.online) ?
      <ActionButton action="refresh" context="windowChrome" accessibleLabel="Refresh agent sessions"
        controlSize="compact" onClick={() => setSessionsRevision((value) => value + 1)} /> : undefined}>
      {bindings.some((item) => item.status === "active") ? <div className="space-y-6">
        {bindings.filter((item) => item.status === "active").map((item) =>
          <HostBindingSessions key={`${item.bot_id}:${sessionsRevision}`} binding={item} showBotName={bindings.length > 1} />)}
      </div> : <p className="font-utility text-regular text-content-muted">No active bot binding on this device.</p>}
    </SettingsSection>

    {binding ? <HostDetailPanel key={binding.bot_id} item={binding} onChanged={onChanged} />
      : <EmptyState icon={Laptop} title="No bot bound" hint="Connect a bot to this device to see its runtime details." />}
  </div>;
}
