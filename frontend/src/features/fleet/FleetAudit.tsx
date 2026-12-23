import { History } from "@/components/icons/actions/action-icons";

import { Badge } from "@/components/ui/badge";
import { EmptyState } from "@/components/ui/empty-state";
import { ItemList, OperationsItem } from "@/components/ui/item";
import { DateTimeText } from "@/components/ui/date-time-text";
import type { FleetAuditEvent, FleetBot } from "@/api/fleet";

export function FleetAudit({ events, bots }: { events: FleetAuditEvent[]; bots: FleetBot[] }) {
  const names = new Map(bots.map((bot) => [bot.bot_id, bot.bot_name]));
  if (events.length === 0) {
    return <EmptyState icon={History} title="No audit events" hint="Bot and host changes will appear here." />;
  }

  return (
    <ItemList presentationLevel="medium" controlSize="regular">
      {events.map((event) => {
        const botName = event.bot_id ? names.get(event.bot_id) ?? event.bot_id : null;
        return (
          <OperationsItem
            key={`${event.source}:${event.id}`}
            title={event.event_type.replaceAll(".", " · ").replaceAll("_", " ")}
            leading={<History className="h-4 w-4 text-content-muted" />}
            criticalStatus={<Badge tone="neutral">{event.source}</Badge>}
            trailing={<span className="text-compact tabular-nums text-content-muted">
              {botName && <>{botName} · </>}<DateTimeText value={event.created_at} />
            </span>}
          />
        );
      })}
    </ItemList>
  );
}
