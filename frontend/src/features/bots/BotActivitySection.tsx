import { HelpLabel } from "@/components/ui/help-text";
import { IconButton } from "@/components/ui/icon-button";
import { useCallback, useEffect, useState } from "react";
import { notify, messageOf } from "@/lib/notify";
import { RefreshCw } from "@/components/icons/actions/action-icons";
import { getBotAcpEvents, type AcpEventRow } from "@/api/bots";
import { ItemList, WorkbenchItem } from "@/components/ui/item";

const homeCls: Record<string, string> = {
  cheers: "bg-indigo-950/60 border-indigo-900 text-accent-200",
  observe: "bg-zinc-800 border-zinc-700 text-content-secondary",
  connector: "bg-amber-950/50 border-amber-900 text-warning-200",
  agent: "bg-zinc-800 border-zinc-700 text-content-muted",
};

const shortName = (n: string) =>
  n.replace(/^session\/update:/, "").replace(/^session\//, "");
const time = (iso: string) => {
  try {
    return new Date(iso).toLocaleTimeString();
  } catch {
    return iso;
  }
};

/**
 * Read-only ACP event timeline (docs/arch/ACP_EVENT_TAXONOMY.md, Phase 5) — every
 * event the bot emitted, from acp_event_log, tagged by its registry home.
 */
export function BotActivitySection({ botId }: { botId: string }) {
  const [events, setEvents] = useState<AcpEventRow[]>([]);
  const [loading, setLoading] = useState(false);

  const load = useCallback(async () => {
    setLoading(true);
    try {
      setEvents((await getBotAcpEvents(botId, 80)).events);
    } catch (e) {
      notify.error(messageOf(e));
    } finally {
      setLoading(false);
    }
  }, [botId]);

  useEffect(() => {
    load();
  }, [load]);

  return (
    <div className="rounded-sm bg-zinc-950/40 p-3">
      <div className="flex items-center gap-2 mb-2">
        <span className="text-compact font-medium text-content-secondary"><HelpLabel help={<>every event the bot emitted (newest first)
        </>}>Recent activity</HelpLabel></span>

        <IconButton
          label="Refresh bot activity"
          onClick={load}
          className="ml-auto text-content-primary hover:text-content-strong"
          title="Refresh"
        >
          <RefreshCw className={`w-3.5 h-3.5 ${loading ? "animate-spin" : ""}`} />
        </IconButton>
      </div>
      {events.length === 0 ? (
        <p className="text-compact text-content-muted">
          {loading ? "Loading…" : "No events recorded yet."}
        </p>
      ) : (
        <ItemList presentationLevel="medium" controlSize="regular" className="max-h-56 overflow-y-auto pr-1">
          {events.map((e, i) => (
            <WorkbenchItem key={i} title={<code>{shortName(e.name)}</code>} trailing={<span className="text-compact tabular-nums text-content-muted">{time(e.created_at)}</span>}
              status={<span
                className={`shrink-0 rounded-sm px-2 py-1 text-minimal ${homeCls[e.home] ?? homeCls.observe}`}
                title={`home: ${e.home || "unclassified"}`}
              >
                {e.home || "?"}
              </span>}
              presentationLevel="medium" className="border-0 bg-zinc-950/30" />
          ))}
        </ItemList>
      )}
    </div>
  );
}
