import { useEffect, useRef, useState } from "react";
import { getFleetHosts, type FleetHost } from "@/api/fleet";
import { listHostSessions, type HostSession } from "@/api/sessionControl";
import { Dialog } from "@/components/ui/dialog";
import { Field } from "@/components/ui/field";
import { ItemList, OperationsItem } from "@/components/ui/item";
import { Select } from "@/components/ui/select";
import { Button } from "@/components/ui/button";
import { Spinner } from "@/components/ui/spinner";
import { FilePathText } from "@/components/ui/file-path-text";
import { messageOf } from "@/lib/notify";
import { hostDisplayName } from "@/lib/hostName";

export interface PickedHostSession {
  botId: string;
  hostId: string;
  session: HostSession;
}

export function HostSessionPicker({ onClose, onSelect, initialHostId, initialBotId, mode = "choose" }: {
  onClose: () => void;
  onSelect: (selected: PickedHostSession) => Promise<void>;
  initialHostId?: string;
  initialBotId?: string;
  mode?: "choose" | "attach";
}) {
  const [hosts, setHosts] = useState<FleetHost[]>([]);
  const [bindingKey, setBindingKey] = useState("");
  const [sessions, setSessions] = useState<HostSession[]>([]);
  const [cursor, setCursor] = useState<string | null>(null);
  const [loading, setLoading] = useState(true);
  const [busyId, setBusyId] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const generation = useRef(0);

  useEffect(() => {
    let active = true;
    getFleetHosts().then((items) => {
      if (!active) return;
      const available = items.filter((item) => item.status === "active" && !item.revoked_at);
      setHosts(available);
      setBindingKey((current) => available.some((host) => `${host.host_id}:${host.bot_id}` === current && host.online)
        ? current : (() => {
          const chosen = available.find((host) => host.host_id === initialHostId && host.bot_id === initialBotId && host.online)
            ?? available.find((host) => host.host_id === initialHostId && host.online)
            ?? available.find((host) => host.online);
          return chosen ? `${chosen.host_id}:${chosen.bot_id}` : "";
        })());
      setLoading(false);
    }).catch((cause) => {
      if (active) { setError(messageOf(cause)); setLoading(false); }
    });
    return () => { active = false; };
  }, [initialHostId, initialBotId]);

  const host = hosts.find((item) => `${item.host_id}:${item.bot_id}` === bindingKey);
  useEffect(() => {
    const request = ++generation.current;
    setSessions([]);
    setCursor(null);
    setError(null);
    if (!host?.online) return;
    setLoading(true);
    listHostSessions(host.bot_id).then((page) => {
      if (generation.current !== request) return;
      setSessions(page.sessions);
      setCursor(page.next_cursor);
    }).catch((cause) => {
      if (generation.current === request) setError(messageOf(cause));
    }).finally(() => {
      if (generation.current === request) setLoading(false);
    });
    return () => { generation.current += 1; };
  }, [host?.bot_id, host?.online, bindingKey]);

  async function loadMore() {
    if (!host || !cursor || loading) return;
    const request = generation.current;
    setLoading(true);
    setError(null);
    try {
      const page = await listHostSessions(host.bot_id, cursor);
      if (generation.current !== request) return;
      setSessions((previous) => {
        const seen = new Set(previous.map((item) => item.session_id));
        return [...previous, ...page.sessions.filter((item) => !seen.has(item.session_id))];
      });
      setCursor(page.next_cursor);
    } catch (cause) {
      if (generation.current === request) setError(messageOf(cause));
    } finally {
      if (generation.current === request) setLoading(false);
    }
  }

  async function choose(session: HostSession) {
    if (!host || busyId) return;
    setBusyId(session.session_id);
    setError(null);
    try {
      await onSelect({ botId: host.bot_id, hostId: host.host_id, session });
      onClose();
    } catch (cause) {
      setError(messageOf(cause));
    } finally {
      setBusyId(null);
    }
  }

  return (
    <Dialog title={mode === "attach" ? "Attach host session" : "Choose host session"} onClose={onClose} busy={Boolean(busyId)} maxWidth="max-w-xl">
      <div className="space-y-3">
        <p className="font-utility text-compact text-content-secondary">
          {mode === "attach"
            ? "The imported conversation will be visible to this channel's members."
            : "A private Code channel will include this conversation."}
        </p>
        <Field label="Host">
          <Select aria-label="Host" controlSize="regular" value={bindingKey} onChange={(event) => setBindingKey(event.target.value)}>
            <option value="">Select a host</option>
            {hosts.map((item) => <option key={`${item.host_id}:${item.bot_id}`} value={`${item.host_id}:${item.bot_id}`} disabled={!item.online}>
              {item.bot_name} · {hostDisplayName(item.device_name, item.host_id, item.status === "pending")}{item.online ? "" : " · Offline"}
            </option>)}
          </Select>
        </Field>
        {error && <p role="alert" className="font-utility text-compact text-danger-400">{error}</p>}
        {loading && <Spinner contentSize="regular" className="text-content-muted" />}
        {!loading && hosts.length === 0 && <p className="font-utility text-regular text-content-muted">No connected hosts</p>}
        {!loading && host && sessions.length === 0 && !error && <p className="font-utility text-regular text-content-muted">No sessions found</p>}
        {sessions.length > 0 && (
          <ItemList presentationLevel="max" controlSize="regular" aria-label="Host sessions">
            {sessions.map((session) => {
              const blocked = session.already_attached || !session.cwd_allowed;
              const reason = session.already_attached ? "Already attached" : "Folder unavailable";
              return <OperationsItem key={session.session_id}
                title={<span title={session.cwd}>{session.title || session.session_id} · {session.cwd.split("/").filter(Boolean).at(-1) || session.cwd}</span>}
                subtitle={session.cwd ? <FilePathText value={session.cwd} /> : undefined}
                criticalStatus={blocked ? <span title={session.cwd_error === "cwd is outside local allowed workspace roots"
                  ? "Allow this folder on the host device in Fleet > Hosts > Sessions."
                  : session.cwd_error ?? reason} className="text-warning-400">{reason}</span> : undefined}
                actions={<Button action={mode === "attach" ? "attach" : "choose"} content="text" variant="secondary" controlSize="compact"
                  disabled={blocked || Boolean(busyId)} loading={busyId === session.session_id}
                  onClick={() => void choose(session)} aria-label={`${mode === "attach" ? "Attach" : "Choose"} ${session.title || session.session_id}`} />}
              />;
            })}
          </ItemList>
        )}
        {cursor && <Button action="more" content="text" variant="ghost" controlSize="regular"
          disabled={loading || Boolean(busyId)} onClick={() => void loadMore()} aria-label="Load more sessions" />}
      </div>
    </Dialog>
  );
}
