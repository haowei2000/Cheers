import { useMemo, useState } from "react";
import { Bell, History, Mail, ShieldCheck } from "@/components/icons/actions/action-icons";
import { ActionButton } from "@/components/icons/actions/action-button";
import { PageLayout } from "@/components/ui/page-layout";
import { SectionNav, type SectionNavItem } from "@/components/ui/section-nav";
import { UnreadBadge } from "@/components/ui/unread-badge";
import { NotificationsInboxBody, useNotificationsInbox, type NotificationsSection } from "./NotificationsInbox";

export default function NotificationsPage() {
  const [section, setSection] = useState<NotificationsSection>("all");
  const state = useNotificationsInbox();

  const pendingTotal = state.approvals.length + state.invites.length;
  const navItems: SectionNavItem<NotificationsSection>[] = useMemo(() => [
    {
      id: "all",
      label: "All",
      icon: Bell,
      badge: pendingTotal > 0 ? <UnreadBadge contentSize="small">{pendingTotal}</UnreadBadge> : undefined,
    },
    {
      id: "approvals",
      label: "Approvals",
      icon: ShieldCheck,
      badge: state.approvals.length > 0 ? <UnreadBadge contentSize="small" tone="approval">{state.approvals.length}</UnreadBadge> : undefined,
    },
    {
      id: "invites",
      label: "Invitations",
      icon: Mail,
      badge: state.invites.length > 0 ? <UnreadBadge contentSize="small">{state.invites.length}</UnreadBadge> : undefined,
    },
    {
      id: "recent",
      label: "Recent",
      icon: History,
    },
  ], [pendingTotal, state.approvals.length, state.invites.length]);

  const activeSection = navItems.find((item) => item.id === section) ?? navItems[0];

  return (
    <PageLayout
      title="Notifications"
      icon={Bell}
      sectionLabel={activeSection.label}
      onRootClick={() => setSection("all")}
      actions={
        <ActionButton
          action="refresh"
          context="windowChrome"
          accessibleLabel="Refresh notifications"
          loading={state.refreshing}
          onClick={() => void state.refresh()}
        />
      }
      navigation={
        <SectionNav
          ariaLabel="Notification sections"
          items={navItems}
          selected={section}
          onSelect={setSection}
        />
      }
    >
      <NotificationsInboxBody state={state} section={section} />
    </PageLayout>
  );
}
