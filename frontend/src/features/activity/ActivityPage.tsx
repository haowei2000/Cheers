import { useMemo, useState } from "react";
import { Bell, History, Mail, ShieldCheck } from "@/components/icons/actions/action-icons";
import { ActionButton } from "@/components/icons/actions/action-button";
import { PageLayout } from "@/components/ui/page-layout";
import { SectionNav, type SectionNavItem } from "@/components/ui/section-nav";
import { UnreadBadge } from "@/components/ui/unread-badge";
import { ActivityInboxBody, useActivityInbox, type ActivitySection } from "./ActivityInbox";

export default function ActivityPage() {
  const [section, setSection] = useState<ActivitySection>("all");
  const state = useActivityInbox();

  const pendingTotal = state.approvals.length + state.invites.length;
  const navItems: SectionNavItem<ActivitySection>[] = useMemo(() => [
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
      <ActivityInboxBody state={state} section={section} />
    </PageLayout>
  );
}
