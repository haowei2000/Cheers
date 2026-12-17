import { PageLayout, PageSubTabs } from "@/components/ui/page-layout";
import { SectionNav } from "@/components/ui/section-nav";
import { UnreadBadge } from "@/components/ui/unread-badge";
import { ContentActionScope } from "@/components/ui/content-action-scope";
import { useEffect, useState } from "react";
import { useNavigate, useParams } from "react-router-dom";
import {
  User,
  Users,
  LogOut,
  AudioLines,
  ShieldAlert,
  Info,
  CalendarClock,
  KeyRound,
  Palette,
  Sliders,
  SlidersHorizontal,
} from "@/components/icons/actions/action-icons";
import { useAuthStore, useIsAdmin } from "@/stores/authStore";
import { logout as logoutApi } from "@/api/auth";
import { listReports, type ContentReport } from "@/api/reports";
import { useUserSocket } from "@/features/chat/hooks/useUserSocket";
import { disablePush } from "@/lib/push";
import { isTauri } from "@/lib/serverConfig";
import { ScheduledMessagesManager } from "@/features/scheduled/ScheduledMessagesManager";
import { AdminUsers } from "./AdminUsers";
import { AdminSttSettings } from "./AdminSttSettings";
import { AdminRuntimeSettings } from "./AdminRuntimeSettings";
import { AdminReports } from "./AdminReports";
import { PasskeyCard, TrustedDevicesCard, TwoFactorCard } from "./SecurityCards";
import { ProfileEditCard } from "./ProfileSettings";
import {
  AppearanceCard,
  AppUpdateCard,
  LaunchAtLoginCard,
  PushNotificationsCard,
  ServerCard,
} from "./GeneralSettings";
import {
  ChangePasswordAction,
  DeleteAccountAction,
  DevicesSessionsCard,
  EmailAction,
  ExternalAIPermissionsCard,
  ExternalIdentitiesCard,
  LegalLinks,
  SignOutAction,
} from "./AccountSettings";
import { ItemList } from "@/components/ui/item";
import { SettingsCard } from "@/components/ui/settings-card";

type SectionId =
  | "profile"
  | "general"
  | "appearance"
  | "bots"
  | "server"
  | "about"
  | "scheduled"
  | "members"
  | "speech"
  | "runtime"
  | "reports"
  | "account";

const NAV: {
  id: SectionId;
  label: string;
  icon: typeof User;
  adminOnly?: boolean;
  /** Only meaningful inside the Tauri desktop shell. */
  desktopOnly?: boolean;
}[] = [
  { id: "profile", label: "Profile", icon: User },
  { id: "general", label: "General", icon: Sliders },
  { id: "appearance", label: "Appearance", icon: Palette },
  { id: "about", label: "About", icon: Info, desktopOnly: true },
  { id: "scheduled", label: "Scheduled tasks", icon: CalendarClock },
  { id: "members", label: "Members", icon: Users, adminOnly: true },
  { id: "speech", label: "Speech-to-text", icon: AudioLines, adminOnly: true },
  { id: "runtime", label: "Runtime settings", icon: SlidersHorizontal, adminOnly: true },
  { id: "reports", label: "Safety reports", icon: ShieldAlert, adminOnly: true },
  { id: "account", label: "Account", icon: LogOut },
];

const ACCOUNT_TABS = [
  { id: "credentials", label: "Credentials" },
  { id: "security", label: "Security" },
  { id: "sessions", label: "Devices & Access" },
] as const;

export default function SettingsPage() {
  const navigate = useNavigate();
  const logout = useAuthStore((s) => s.logout);
  const setToken = useAuthStore((s) => s.setToken);
  const isAdmin = useIsAdmin();
  const params = useParams();
  const [openReportCount, setOpenReportCount] = useState(0);

  useEffect(() => {
    if (!isAdmin) {
      setOpenReportCount(0);
      return;
    }
    let cancelled = false;
    const countPending = (rows: ContentReport[]) =>
      rows.filter((r) => r.status === "open" || r.status === "reviewing").length;

    const refreshCount = () => {
      listReports()
        .then((rows) => {
          if (!cancelled) setOpenReportCount(countPending(rows));
        })
        .catch(() => {
          // Non-blocking badge fetch; AdminReports surfaces load errors directly.
        });
    };
    refreshCount();

    const onReportsUpdated = (event: Event) => {
      const detail = (event as CustomEvent<ContentReport[] | undefined>).detail;
      if (Array.isArray(detail)) setOpenReportCount(countPending(detail));
      else refreshCount();
    };
    const onSafetyReport = () => refreshCount();

    window.addEventListener("cheers:reports-updated", onReportsUpdated);
    window.addEventListener("cheers:safety-report", onSafetyReport);
    return () => {
      cancelled = true;
      window.removeEventListener("cheers:reports-updated", onReportsUpdated);
      window.removeEventListener("cheers:safety-report", onSafetyReport);
    };
  }, [isAdmin]);

  useUserSocket((frameType, raw) => {
    if (!isAdmin || frameType !== "notification") return;
    const payload = raw as { kind?: string } | null;
    if (payload?.kind === "safety_report") {
      listReports()
        .then((rows) =>
          setOpenReportCount(
            rows.filter((r) => r.status === "open" || r.status === "reviewing").length
          )
        )
        .catch(() => {});
    }
  });

  const items = NAV.filter(
    (n) => (!n.adminOnly || isAdmin) && (!n.desktopOnly || isTauri())
  ).map((n) =>
    n.id === "reports" && openReportCount > 0
      ? { ...n, badge: <UnreadBadge>{openReportCount}</UnreadBadge> }
      : n
  );

  // Section lives in the URL (/settings/:section) so reload restores it, each
  // section is deep-linkable, and Back steps between sections. Fall back to the
  // first section for an unknown or admin-gated path.
  const [requested, subRequested] = (params["*"] ?? "").split("/");
  const resolvedRequested = requested === "server" ? "general" : requested;
  const section: SectionId = requested === "bots"
    ? "bots"
    : items.some((n) => n.id === resolvedRequested)
    ? (resolvedRequested as SectionId)
    : "profile";
  const accountTab: "credentials" | "security" | "sessions" =
    subRequested === "security" || subRequested === "sessions" ? subRequested : "credentials";
  const activeNav = items.find((n) => n.id === section);
  const activeAccountTab = ACCOUNT_TABS.find((t) => t.id === accountTab);
  useEffect(() => {
    if (section === "bots") navigate("/fleet", { replace: true });
  }, [navigate, section]);

  if (section === "bots") return null;

  return (
    // h-full + internal scroll: the app root is overflow-hidden, so the page must own
    // its scrolling (min-h-screen alone would clip anything taller than the viewport,
    // and h-screen=100vh overflows the 100dvh root on mobile browsers).
    <PageLayout
      title="Settings"
      icon={Sliders}
      description="Preferences and workspace configuration"
      sectionLabel={activeNav?.label}
      subSectionLabel={section === "account" ? activeAccountTab?.label : undefined}
      onRootClick={() => navigate("/settings")}
      onSectionClick={() => navigate("/settings/account/credentials")}
      navigation={
        <SectionNav
          ariaLabel="Settings sections"
          items={items}
          selected={section}
          onSelect={(id) => navigate(`/settings/${id}`)}
        />
      }
      subNavigation={
        section === "account" ? (
          <PageSubTabs
            ariaLabel="Account sections"
            selected={accountTab}
            onSelect={(tab) => navigate(`/settings/account/${tab}`)}
            items={ACCOUNT_TABS}
          />
        ) : undefined
      }
    >
{/* Active section */}
        <div className="flex-1 min-w-0">
          <ContentActionScope>
          {/* Keep the editor mounted while navigating settings sections so an
              in-progress profile draft survives the section change. */}
          <div hidden={section !== "profile"}>
            <SettingsCard
              title="Public profile"
              description="Choose how you appear to other people in Cheers."
            >
              <ProfileEditCard />
            </SettingsCard>
          </div>

          {section === "appearance" && <AppearanceCard />}

          {section === "general" && (
            <>
              <ServerCard />
              <LaunchAtLoginCard />
              <PushNotificationsCard />
            </>
          )}

          {section === "about" && (
            <>
              <AppUpdateCard />
              <LegalLinks />
            </>
          )}

          {/* Admin-only; each self-gates (renders null for non-admins). */}
          {section === "scheduled" && <ScheduledMessagesManager />}
          {section === "members" && <AdminUsers />}
          {section === "reports" && <AdminReports />}
          {section === "speech" && <AdminSttSettings />}
          {section === "runtime" && <AdminRuntimeSettings />}

          {section === "account" && (
            <>
              {accountTab === "credentials" && (
                <div className="space-y-4">
                  <SettingsCard
                    title="Sign-in & Credentials"
                    icon={KeyRound}
                    description="Manage your email and password."
                  >
                    <ItemList presentationLevel="medium" controlSize="regular">
                      <EmailAction />
                      <ChangePasswordAction onRotated={(token) => setToken(token)} />
                    </ItemList>
                  </SettingsCard>

                  <ExternalIdentitiesCard />

                  <SettingsCard
                    title="Account access"
                    description="End this session or permanently remove your account."
                  >
                    <ItemList presentationLevel="medium" controlSize="regular">
                      <SignOutAction
                        onSignOut={async () => {
                          // Push first (the DELETE needs the auth token), then
                          // best-effort server revocation, then clear local state.
                          await disablePush().catch(() => {});
                          await logoutApi().catch(() => {});
                          logout();
                          navigate("/login", { replace: true });
                        }}
                      />
                      <DeleteAccountAction
                        onDeleted={() => {
                          logout();
                          navigate("/login", { replace: true });
                        }}
                      />
                    </ItemList>
                  </SettingsCard>

                  <LegalLinks />
                </div>
              )}

              {accountTab === "security" && (
                <SettingsCard
                  title="Security"
                  description="Manage two-step verification, passkeys, and trusted devices."
                >
                  <ItemList presentationLevel="medium" controlSize="regular">
                    <TwoFactorCard />
                  </ItemList>
                  <PasskeyCard />
                  <TrustedDevicesCard />
                </SettingsCard>
              )}

              {accountTab === "sessions" && (
                <SettingsCard
                  title="Devices & Access"
                  description="Review active sessions and external AI processor agreements."
                >
                  <DevicesSessionsCard />
                  <ExternalAIPermissionsCard />
                </SettingsCard>
              )}
            </>
          )}
          </ContentActionScope>
        </div>
    </PageLayout>
  );
}
