import { useEffect, useState } from "react";
import { addChannelMember, createChannel } from "@/api/channels";
import type { FleetHost } from "@/api/fleet";
import { listHostSessions, attachSessionReference, type HostSession } from "@/api/sessionControl";
import { addWorkspaceMember, createWorkspace } from "@/api/workspaces";
import { ActionButton } from "@/components/icons/actions/action-button";
import { Dialog } from "@/components/ui/dialog";
import { Field } from "@/components/ui/field";
import { Input } from "@/components/ui/input";
import { ItemSection, OperationsItem } from "@/components/ui/item";
import { Badge } from "@/components/ui/badge";
import { FilePathText } from "@/components/ui/file-path-text";
import { messageOf } from "@/lib/notify";
import { hostDisplayName } from "@/lib/hostName";
import type { Channel, Workspace } from "@/types";

interface DiscoveredSession { binding: FleetHost; session: HostSession }

async function discoverSessions(bindings: FleetHost[]): Promise<DiscoveredSession[]> {
  const all: DiscoveredSession[] = [];
  const seen = new Set<string>();
  for (const binding of bindings) {
    let cursor: string | null = null;
    const visited = new Set<string>();
    do {
      const page = await listHostSessions(binding.bot_id, cursor ?? undefined);
      for (const session of page.sessions) {
        const key = `${binding.bot_id}:${session.session_id}`;
        if (!seen.has(key)) { seen.add(key); all.push({ binding, session }); }
      }
      cursor = page.next_cursor;
      if (cursor && visited.has(cursor)) throw new Error("Agent returned a repeated session cursor.");
      if (cursor) visited.add(cursor);
    } while (cursor);
  }
  return all;
}

export function HostWorkspaceDialog({ hostId, deviceName, bindings, onClose, onCreated }: {
  hostId: string;
  deviceName?: string;
  bindings: FleetHost[];
  onClose: () => void;
  onCreated: (workspace: Workspace, channel?: Channel) => void;
}) {
  const [name, setName] = useState(hostDisplayName(deviceName, hostId));
  const [sourceBindings] = useState(bindings);
  const [sessions, setSessions] = useState<DiscoveredSession[]>([]);
  const [loading, setLoading] = useState(true);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [discoveryError, setDiscoveryError] = useState<string | null>(null);
  const [discoveryRevision, setDiscoveryRevision] = useState(0);
  const [workspace, setWorkspace] = useState<Workspace | null>(null);
  const [channel, setChannel] = useState<Channel | null>(null);
  const [imported, setImported] = useState<Set<string>>(new Set());

  useEffect(() => {
    let active = true;
    setLoading(true);
    discoverSessions(sourceBindings).then((found) => {
      if (active) { setSessions(found); setDiscoveryError(null); }
    }).catch((cause) => { if (active) setDiscoveryError(messageOf(cause)); })
      .finally(() => { if (active) setLoading(false); });
    return () => { active = false; };
  }, [sourceBindings, discoveryRevision]);

  const eligible = sessions.filter(({ session }) => session.cwd_allowed && !session.already_attached);
  const unavailable = sessions.length - eligible.length;

  async function submit() {
    if (busy || loading || discoveryError || !name.trim()) return;
    setBusy(true);
    setError(null);
    try {
      const ws = workspace ?? await createWorkspace(name.trim());
      setWorkspace(ws);
      for (const binding of sourceBindings) {
        await addWorkspaceMember(ws.workspace_id, { member_id: binding.bot_id, member_type: "bot" });
      }
      const ch = channel ?? await createChannel({
        workspace_id: ws.workspace_id,
        name: "Sessions",
        type: "private",
        conversation_mode: "chat",
      });
      setChannel(ch);
      for (const binding of sourceBindings) {
        const joined = await addChannelMember(ch.channel_id, { member_id: binding.bot_id, member_type: "bot" });
        if (joined.status !== "active") throw new Error(`${binding.bot_name} must accept its channel invitation before sessions can be imported.`);
      }
      const completed = new Set(imported);
      for (const { binding, session } of eligible) {
        const key = `${binding.bot_id}:${session.session_id}`;
        if (completed.has(key)) continue;
        await attachSessionReference(ch.channel_id, binding.bot_id, session.session_id);
        completed.add(key);
        setImported(new Set(completed));
      }
      onCreated(ws, ch);
    } catch (cause) {
      setError(messageOf(cause));
    } finally {
      setBusy(false);
    }
  }

  return <Dialog title="Create workspace from host" onClose={onClose} busy={busy}>
    <div className="space-y-4">
      <Field label="Workspace name" htmlFor="host-workspace-name">
        <Input id="host-workspace-name" value={name} disabled={busy || Boolean(workspace)}
          onChange={(event) => setName(event.target.value)} controlSize="regular" />
      </Field>
      {loading ? <p className="text-caption text-content-muted">Loading host sessions…</p>
        : !discoveryError && <div className="space-y-3">
          <div className="flex flex-wrap gap-2">
            <Badge tone="success">{eligible.length} ready to import</Badge>
            {unavailable > 0 && <Badge tone="warning">{unavailable} unavailable or already attached</Badge>}
          </div>
          <ItemSection label="Host sessions" presentationLevel="max" controlSize="regular">
            {sessions.map(({ binding, session }) => <OperationsItem key={`${binding.bot_id}:${session.session_id}`}
              title={session.title || session.session_id}
              subtitle={session.cwd ? <FilePathText value={session.cwd} /> : undefined}
              status={<Badge tone={imported.has(`${binding.bot_id}:${session.session_id}`) ? "success"
                : session.cwd_allowed && !session.already_attached ? "neutral" : "warning"}>
                {imported.has(`${binding.bot_id}:${session.session_id}`) ? "Imported"
                  : session.already_attached ? "Already attached"
                  : session.cwd_allowed ? "Ready" : "Folder unavailable"}
              </Badge>} />)}
          </ItemSection>
          {sessions.length === 0 && <p className="text-caption text-content-muted">No sessions reported by this host.</p>}
        </div>}
      {error && <p role="alert" className="text-caption-error">{error}</p>}
      {discoveryError && <p role="alert" className="text-caption-error">{discoveryError}</p>}
      <div className="flex justify-end gap-2">
        <ActionButton action="cancel" context="dialog" disabled={busy} onClick={onClose} />
        {workspace && <ActionButton action="open" context="settings" accessibleLabel="Open workspace"
          disabled={busy} onClick={() => onCreated(workspace, channel ?? undefined)} />}
        {discoveryError && <ActionButton action="retry" context="recovery" disabled={busy || loading}
          onClick={() => setDiscoveryRevision((value) => value + 1)} />}
        {!discoveryError && (channel ? <ActionButton action="retry" context="recovery" loading={busy}
          disabled={loading} onClick={() => void submit()} />
          : <ActionButton action="create" context="form" loading={busy}
            disabled={loading || !name.trim() || sourceBindings.length === 0} onClick={() => void submit()} />)}
      </div>
    </div>
  </Dialog>;
}
