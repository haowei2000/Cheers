import { useCallback, useEffect, useRef, useState } from "react";
import { Bell, Bot, Building2, Check, Hash, History, Loader2, Mail, ShieldCheck, UserPlus, X } from "@/components/icons/actions/action-icons";
import { notify } from "@/lib/notify";
import { getAllFleet, getFleetAudit, type FleetApproval, type FleetAuditEvent } from "@/api/fleet";
import { acceptNotification, declineNotification, notificationKey, type NotificationItem } from "@/api/notifications";
import { listWorkspaces } from "@/api/workspaces";
import { listChannels, listDms } from "@/api/channels";
import { ActionButton } from "@/components/icons/actions/action-button";
import { AsyncContent } from "@/components/ui/async-content";
import { Badge } from "@/components/ui/badge";
import { ButtonGroup } from "@/components/ui/button-group";
import { controlIconClasses } from "@/components/ui/control-size";
import { IconButton } from "@/components/ui/icon-button";
import { EmptyState } from "@/components/ui/empty-state";
import { Banner } from "@/components/ui/banner";
import { ItemSection, OperationsItem } from "@/components/ui/item";
import { PermissionCard } from "@/features/chat/PermissionCard";
import { useAuthStore } from "@/stores/authStore";
import { useChatStore } from "@/stores/chatStore";
import { useNotificationStore } from "@/stores/notificationStore";
import type { Message } from "@/types";

/** Refresh membership after accepting an invitation in either Activity surface. */
async function refreshMembership() {
  const store = useChatStore.getState();
  store.setWorkspaces(await listWorkspaces());
  if (!store.selectedWorkspaceId) return;
  const personal = store.personalWorkspace?.workspace_id === store.selectedWorkspaceId;
  const [channels, dms] = await Promise.all([
    listChannels(store.selectedWorkspaceId), personal ? listDms() : Promise.resolve([]),
  ]);
  store.setChannels([...channels, ...dms]);
}

function approvalMessage(approval: FleetApproval): Message {
  return { msg_id: approval.message_id, sender_id: approval.bot_id, sender_type: "bot", content: "", created_at: approval.created_at, msg_type: "permission", content_data: approval.content_data };
}

function inviteTitle(item: NotificationItem) {
  const kind = item.kind === "friend_request" ? "Friend request" : item.kind === "workspace_invite" ? "Workspace invite" : item.kind === "bot_channel_invite" ? "Bot approval" : "Channel invite";
  const title = item.kind === "channel_invite" || item.kind === "bot_channel_invite" ? `#${item.title}` : item.title;
  const showActor = item.actor_name && item.actor_name !== item.title;
  return `${kind} · ${title}${showActor ? ` · from ${item.actor_name}` : ""}`;
}

function inviteIcon(kind: NotificationItem["kind"]) {
  if (kind === "friend_request") return <UserPlus className="h-4 w-4 text-content-muted" aria-hidden="true" />;
  if (kind === "workspace_invite") return <Building2 className="h-4 w-4 text-content-muted" aria-hidden="true" />;
  if (kind === "bot_channel_invite") return <Bot className="h-4 w-4 text-content-muted" aria-hidden="true" />;
  return <Hash className="h-4 w-4 text-content-muted" aria-hidden="true" />;
}

export type NotificationsSection = "all" | "approvals" | "invites" | "recent";

/** Shared data lifecycle for both NotificationsPage and the Activity dialog. */
export function useNotificationsInbox(onResolved?: () => void) {
  const userId = useAuthStore(state => state.user?.user_id);
  const invites = useNotificationStore(state => state.items);
  const [approvals, setApprovals] = useState<FleetApproval[]>([]);
  const [recent, setRecent] = useState<FleetAuditEvent[]>([]);
  const [loading, setLoading] = useState(true);
  const [refreshing, setRefreshing] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [actionError, setActionError] = useState<string | null>(null);
  const [busy, setBusy] = useState<string | null>(null);
  const request = useRef(0);
  const refresh = useCallback(async () => {
    const id = ++request.current;
    setRefreshing(true);
    const results = await Promise.allSettled([
      getAllFleet(), getFleetAudit({ limit: 30 }), useNotificationStore.getState().refresh(),
    ]);
    if (id !== request.current) return;
    const [fleet, audit] = results;
    if (fleet.status === "fulfilled") setApprovals(fleet.value.approvals.filter(item => item.actionable));
    if (audit.status === "fulfilled") setRecent(audit.value.events.filter(item => item.source === "approval").slice(0, 10));
    const failed = results.find(result => result.status === "rejected");
    const notificationError = useNotificationStore.getState().error;
    setError(failed?.status === "rejected" ? String(failed.reason instanceof Error ? failed.reason.message : failed.reason) : notificationError);
    setLoading(false);
    setRefreshing(false);
  }, []);
  useEffect(() => {
    const counter = request;
    void refresh();
    const timer = window.setInterval(() => void refresh(), 30_000);
    return () => { ++counter.current; window.clearInterval(timer); };
  }, [refresh]);

  async function act(item: NotificationItem, accept: boolean) {
    if (busy) return;
    setBusy(notificationKey(item));
    setActionError(null);
    try {
      if (accept) await acceptNotification(item); else await declineNotification(item);
      useNotificationStore.getState().remove(item);
      notify.success(accept ? "Accepted" : "Declined");
      if (accept) {
        try { await refreshMembership(); }
        catch { setActionError("Invitation accepted. Refresh the workspace list to see your updated memberships."); }
      }
      onResolved?.();
    } catch (error) {
      setActionError(error instanceof Error ? error.message : "Couldn't respond to this invitation");
    } finally { setBusy(null); }
  }

  return {
    userId,
    invites,
    approvals,
    setApprovals,
    recent,
    loading,
    refreshing,
    error,
    actionError,
    setActionError,
    busy,
    refresh,
    act,
  };
}

export function NotificationsInboxBody({
  state,
  section = "all",
  showInlineRefresh = false,
  onResolved,
}: {
  state: ReturnType<typeof useNotificationsInbox>;
  section?: NotificationsSection;
  showInlineRefresh?: boolean;
  onResolved?: () => void;
}) {
  const {
    userId,
    invites,
    approvals,
    setApprovals,
    recent,
    loading,
    refreshing,
    error,
    actionError,
    setActionError,
    busy,
    refresh,
    act,
  } = state;

  const refreshAction = showInlineRefresh ? (
    <ActionButton action="refresh" context="windowChrome" accessibleLabel="Refresh activity" loading={refreshing} onClick={() => void refresh()} />
  ) : undefined;

  const showApprovals = (section === "all" || section === "approvals") && approvals.length > 0;
  const showInvites = (section === "all" || section === "invites") && invites.length > 0;
  const showRecent = (section === "all" || section === "recent") && recent.length > 0;
  const hasVisibleContent = showApprovals || showInvites || showRecent;
  const firstVisible = showApprovals ? "approvals" : showInvites ? "invites" : "recent";

  const emptyCopy =
    section === "approvals"
      ? { icon: ShieldCheck, title: "No approvals waiting", hint: "Tool and permission requests from bots appear here." }
      : section === "invites"
        ? { icon: Mail, title: "No pending invitations", hint: "Workspace, channel, and friend invitations appear here." }
        : section === "recent"
          ? { icon: History, title: "No recent activity", hint: "Resolved approvals and fleet events appear here." }
          : { icon: Bell, title: "Nothing waiting", hint: "Approvals and invitations across all workspaces appear here." };

  return (
    <div className="space-y-6">
      {actionError && <Banner severity="error" onDismiss={() => setActionError(null)}>{actionError}</Banner>}
      <AsyncContent loading={loading} error={error} onRetry={() => void refresh()}>
        {!hasVisibleContent && (
          <div className="space-y-2">
            {refreshAction && <div className="flex justify-end">{refreshAction}</div>}
            <EmptyState icon={emptyCopy.icon} title={emptyCopy.title} hint={emptyCopy.hint} />
          </div>
        )}
        {showApprovals && <ItemSection label="Needs approval" presentationLevel="medium" controlSize="regular" action={firstVisible === "approvals" ? refreshAction : undefined}>
          {approvals.map(approval => <div role="listitem" key={approval.message_id} className="space-y-1 py-1">
            <p className="px-2 text-compact text-content-muted">{approval.channel_name || "Direct message"}</p>
            <PermissionCard message={approvalMessage(approval)} channelId={approval.channel_id} currentUserId={userId} approverOverride embedded onResolved={() => {
              setApprovals(items => items.filter(item => item.message_id !== approval.message_id)); onResolved?.();
            }} />
          </div>)}
        </ItemSection>}
        {showInvites && <ItemSection label="Invitations" presentationLevel="medium" controlSize="regular" action={firstVisible === "invites" ? refreshAction : undefined}>
          {invites.map(item => (
            <OperationsItem
              key={notificationKey(item)}
              leading={inviteIcon(item.kind)}
              title={inviteTitle(item)}
              subtitle={[item.bot_name, item.requested_cwd].filter(Boolean).join(" · ") || undefined}
              criticalStatus={<Badge tone="warning" indicator>{item.role ? `Role ${item.role}` : "Pending"}</Badge>}
              actions={
                <ButtonGroup label={`Actions for ${inviteTitle(item)}`} controlSize="compact">
                  <IconButton
                    label={`Accept ${inviteTitle(item)}`}
                    tone="success"
                    disabled={busy !== null}
                    onClick={() => void act(item, true)}
                  >
                    {busy === notificationKey(item)
                      ? <Loader2 className={`${controlIconClasses.compact} animate-spin`} aria-hidden="true" />
                      : <Check className={controlIconClasses.compact} aria-hidden="true" />}
                  </IconButton>
                  <IconButton
                    label={`Decline ${inviteTitle(item)}`}
                    disabled={busy !== null}
                    onClick={() => void act(item, false)}
                  >
                    <X className={controlIconClasses.compact} aria-hidden="true" />
                  </IconButton>
                </ButtonGroup>
              }
            />
          ))}
        </ItemSection>}
        {showRecent && <ItemSection label="Recent" presentationLevel="medium" controlSize="regular" maxItems={section === "recent" ? undefined : 5} action={firstVisible === "recent" ? refreshAction : undefined}>
          {recent.map(event => (
            <OperationsItem
              key={`${event.source}:${event.id}`}
              leading={<History className="h-4 w-4 text-content-muted" aria-hidden="true" />}
              title={event.event_type.replaceAll(".", " · ").replaceAll("_", " ")}
              status={<Badge tone="neutral">Resolved</Badge>}
              trailing={new Date(event.created_at).toLocaleString()}
            />
          ))}
        </ItemSection>}
      </AsyncContent>
    </div>
  );
}

/** Dialog wrapper keeps the shared data lifecycle and inline refresh action. */
export function NotificationsInbox({ onResolved }: { onResolved?: () => void }) {
  const state = useNotificationsInbox(onResolved);
  return <NotificationsInboxBody state={state} showInlineRefresh onResolved={onResolved} />;
}
