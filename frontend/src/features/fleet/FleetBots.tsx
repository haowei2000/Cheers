import { BotIcon } from "@/components/icons/features/editorial-icons";

import { Plus } from "@/components/icons/actions/action-icons";
import { Avatar } from "@/components/ui/avatar";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { EmptyState } from "@/components/ui/empty-state";
import { EntityItem, ItemList } from "@/components/ui/item";
import { OverflowText } from "@/components/ui/overflow-text";
import { UnreadBadge } from "@/components/ui/unread-badge";
import type { FleetBot } from "@/api/fleet";

function statusText(bot: FleetBot) {
  if (bot.is_disabled) return "Disabled";
  if (!bot.online) return "Offline";
  if (bot.pending_count > 0) return "Waiting approval";
  if (bot.busy_sessions > 0) return "Working";
  return "Idle";
}

function statusTone(bot: FleetBot) {
  if (bot.is_disabled || !bot.online) return "neutral" as const;
  if (bot.pending_count > 0) return "warning" as const;
  if (bot.busy_sessions > 0) return "accent" as const;
  return "success" as const;
}

export function BotRow({ bot, onSelect }: { bot: FleetBot; onSelect: () => void }) {
  const sessions = bot.busy_sessions + bot.idle_sessions;
  const channels = bot.channels?.map((item) => item.channel_name || "Direct message").join(", ");
  return (
    <EntityItem
      onClick={onSelect}
      title={
        <OverflowText fullText={bot.bot_name} touchDisclosure={false}>
          {bot.bot_name}
        </OverflowText>
      }
      leading={<Avatar name={bot.bot_name} id={bot.bot_id} size="regular" online={bot.online} />}
      subtitle={
        [
          bot.status_emoji && bot.status_text ? `${bot.status_emoji} ${bot.status_text}` : bot.status_text,
          sessions ? `${sessions} session${sessions === 1 ? "" : "s"}` : null,
          channels,
        ]
          .filter(Boolean)
          .join(" · ") || undefined
      }
      criticalStatus={
        bot.pending_count > 0 ? (
          <UnreadBadge tone="approval" contentSize="regular">
            {bot.pending_count}
          </UnreadBadge>
        ) : undefined
      }
      status={<Badge tone={statusTone(bot)} indicator={bot.online && !bot.is_disabled}>{statusText(bot)}</Badge>}
      trailing={
        <span className="flex items-center gap-2 text-compact text-content-muted">
          <span>{bot.can_manage ? "Mine" : "Shared"}</span>
          {bot.host_count ? (
            <span>
              {bot.host_count} host{bot.host_count === 1 ? "" : "s"}
            </span>
          ) : null}
          {bot.cost_today_usd > 0 ? <span className="tabular-nums">${bot.cost_today_usd.toFixed(2)}</span> : null}
        </span>
      }
    />
  );
}

export function FleetBots({
  bots,
  onOpenBot,
  onCreateBot,
}: {
  bots: FleetBot[];
  onOpenBot: (botId: string) => void;
  onCreateBot: () => void;
}) {
  if (!bots.length) {
    return (
      <EmptyState
        icon={BotIcon}
        title="No bots yet"
        hint="Create a bot, then connect it on the device that will run it."
        action={<Button action="create" content="iconText" variant="secondary" label="Create bot" onClick={onCreateBot}><Plus aria-hidden="true" /></Button>}
      />
    );
  }

  return (
    <ItemList presentationLevel="medium" controlSize="regular">
      {bots.map((bot) => (
        <BotRow key={bot.bot_id} bot={bot} onSelect={() => onOpenBot(bot.bot_id)} />
      ))}
    </ItemList>
  );
}
