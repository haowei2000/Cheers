// ① Plan board — a session-scoped ViewBoard rendering the agent's live plan
// (channel.plan.read) as a status-grouped board (in_progress / pending / completed)
// with a completed/total progress bar per (bot, session). The ViewBoard wrapper owns
// the toolbar (title + session-scope badge + refresh) and fetch; this file only
// declares the verb + renders the data.
//
// SECURITY: every string here (entry content, bot/session ids) is agent-authored and
// UNTRUSTED — rendered as inert text only, never via dangerouslySetInnerHTML.
//
// v1 is READ-ONLY. TODO(phase-A follow-up): reorder entries + dispatch a re-plan/step
// to the owning bot (needs a write verb + drag handles here).
import { useMemo } from "react";
import { CircleDot, Circle, CheckCircle2, ClipboardList } from "@/components/icons/actions/action-icons";
import { Avatar } from "@/components/ui/avatar";
import { Badge } from "@/components/ui/badge";
import { ItemList, WorkbenchItem } from "@/components/ui/item";
import { EmptyState } from "@/components/ui/empty-state";
import { SectionHead } from "@/components/ui/field";
import { ProgressBar } from "@/components/ui/progress-bar";
import { type PanelContext } from "@/features/chat/panels/registry";
import { registerDataPanel, channelSessionParams } from "@/features/chat/panels/definePanel";
import { useMembersIndex, memberLabel, type MembersIndex } from "../useMembersIndex";

interface PlanEntry {
  content: string;
  priority?: string | null;
  status?: string | null;
}

interface BotPlan {
  bot_id: string;
  session_id: string;
  entries: PlanEntry[];
  total: number;
  completed: number;
  updated_at?: string | null;
}

interface PlanReadResponse {
  channel_id: string;
  plans: BotPlan[];
}

const GROUPS: { key: string; label: string }[] = [
  { key: "in_progress", label: "In progress" },
  { key: "pending", label: "Pending" },
  { key: "completed", label: "Completed" },
];

function groupFor(status?: string | null): string {
  if (status === "in_progress") return "in_progress";
  if (status === "completed") return "completed";
  return "pending"; // pending + any unknown/missing status
}

function StatusIcon({ group }: { group: string }) {
  if (group === "in_progress")
    return <CircleDot className="w-3.5 h-3.5 shrink-0 text-warning-400" />;
  if (group === "completed")
    return <CheckCircle2 className="w-3.5 h-3.5 shrink-0 text-success-500" />;
  return <Circle className="w-3.5 h-3.5 shrink-0 text-content-muted" />;
}

function PlanCard({ plan, members }: { plan: BotPlan; members: MembersIndex }) {
  const grouped = useMemo(() => {
    const buckets: Record<string, PlanEntry[]> = {
      in_progress: [],
      pending: [],
      completed: [],
    };
    for (const e of plan.entries ?? []) buckets[groupFor(e.status)].push(e);
    return buckets;
  }, [plan.entries]);

  const total = plan.total || plan.entries?.length || 0;
  const completed = plan.completed || 0;
  const pct = total > 0 ? Math.round((completed / total) * 100) : 0;

  return (
    <div className="rounded-sm mb-3 overflow-hidden">
      <div className="mx-2 mt-2 rounded-sm bg-panel/60 px-3 py-2">
        <div className="flex items-center gap-2">
          {/* Card is titled by the bot's avatar + name (raw id in the tooltip). */}
          <Avatar
            name={memberLabel(members, plan.bot_id)}
            src={members.get(plan.bot_id)?.avatar_url ?? undefined}
            id={plan.bot_id}
            size="small"
          />
          <span className="text-compact text-content-secondary font-medium truncate" title={plan.bot_id}>
            {memberLabel(members, plan.bot_id)}
          </span>
          {plan.session_id ? (
            <span className="text-minimal text-content-muted truncate" title={plan.session_id}>
              · {plan.session_id.slice(0, 8)}
            </span>
          ) : null}
          <div className="flex-1" />
          <span className="text-compact text-content-muted tabular-nums shrink-0">
            {completed}/{total}
          </span>
        </div>
        <ProgressBar
          value={pct}
          label="Plan completion"
          tone="success"
          className="mt-2"
        />
      </div>

      <div className="p-2">
        {GROUPS.map((g) => {
          const items = grouped[g.key];
          if (items.length === 0) return null;
          return (
            <div key={g.key} className="mb-2 last:mb-0">
              <SectionHead className="mb-1 px-1">
                {g.label} · {items.length}
              </SectionHead>
              <ItemList presentationLevel="medium" controlSize="regular">
                {items.map((e, i) => (
                  <WorkbenchItem
                    key={`${g.key}-${i}`}
                    title={e.content}
                    leading={<StatusIcon group={g.key} />}
                    trailing={
                      e.priority ? (
                        <Badge tone={e.priority === "high" ? "warning" : "neutral"}>
                          {e.priority}
                        </Badge>
                      ) : undefined
                    }
                    presentationLevel="minimal"
                    className={g.key === "completed" ? "border-0 text-content-muted line-through" : "border-0"}
                  />
                ))}
              </ItemList>
            </div>
          );
        })}
      </div>
    </div>
  );
}

function PlanBody({ data, ctx }: { data: PlanReadResponse; ctx: PanelContext }) {
  const members = useMembersIndex(ctx.channelId);
  const plans = data.plans ?? [];
  if (plans.length === 0) {
    return <EmptyState icon={ClipboardList} title="No plan yet" hint="A plan appears here when an agent shares one." className="h-full" />;
  }
  return (
    <div className="p-3">
      {plans.map((p) => (
        <PlanCard key={`${p.bot_id}:${p.session_id}`} plan={p} members={members} />
      ))}
    </div>
  );
}

registerDataPanel<PlanReadResponse>({
  id: "plan",
  title: "Plan",
  icon: ClipboardList,
  source: { kind: "resource", verb: "channel.plan.read", params: channelSessionParams },
  scope: "session",
  render: (data, ctx) => <PlanBody data={data} ctx={ctx} />,
});
