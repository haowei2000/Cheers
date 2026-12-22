import { useCallback, useEffect, useState } from "react";
import { useLocation, useNavigate } from "react-router-dom";
import { Bell } from "@/components/icons/actions/action-icons";
import { controlIconClasses, useControlSize } from "@/components/ui/control-size";
import { Dialog } from "@/components/ui/dialog";
import { IconButton } from "@/components/ui/icon-button";
import { UnreadBadge } from "@/components/ui/unread-badge";
import { useNotificationStore } from "@/stores/notificationStore";
import { useActivityUiStore } from "@/stores/activityUiStore";
import { getFleetBadge } from "@/api/fleet";
import { NotificationsInbox } from "@/features/notifications/NotificationsInbox";

/** The rail owns its badge; inbox content and actions are shared with /activity. */
export function ActivityCenter() {
  const navigate = useNavigate();
  const location = useLocation();
  const size = useControlSize();
  const open = useActivityUiStore(state => state.open);
  const setOpen = useActivityUiStore(state => state.setOpen);
  const [approvalCount, setApprovalCount] = useState(0);
  const inviteCount = useNotificationStore(state => state.items.length);
  const refreshBadge = useCallback(async () => {
    try { const value = await getFleetBadge(); setApprovalCount(value.count); }
    catch { /* The inbox exposes load failures; retain the last known badge. */ }
  }, []);
  useEffect(() => {
    let alive = true;
    const load = async () => {
      try { const value = await getFleetBadge(); if (alive) setApprovalCount(value.count); }
      catch { /* Retain the badge during transient polling failures. */ }
    };
    void load();
    const timer = window.setInterval(() => void load(), 60_000);
    window.addEventListener("focus", load);
    return () => { alive = false; window.clearInterval(timer); window.removeEventListener("focus", load); };
  }, []);
  const badge = inviteCount + approvalCount;
  const label = badge > 0 ? `Notifications — ${badge} pending` : "Notifications — approvals & invites";
  return <>
    <IconButton
      onClick={() => navigate("/notifications")}
      label={label}
      selected={open || location.pathname === "/notifications" || location.pathname === "/activity"}
      className="relative"
    >
      <Bell className={controlIconClasses[size]} aria-hidden="true" />
      {badge > 0 && (
        <UnreadBadge
          contentSize="small"
          tone={approvalCount > 0 ? "approval" : "unread"}
          className="absolute right-1 top-1"
          aria-hidden="true"
        >
          {badge}
        </UnreadBadge>
      )}
    </IconButton>
    {open && <Dialog title="Notifications" onClose={() => setOpen(false)}><NotificationsInbox onResolved={() => void refreshBadge()} /></Dialog>}
  </>;
}
/** @deprecated Use ActivityCenter. */
export const NotificationCenter = ActivityCenter;
