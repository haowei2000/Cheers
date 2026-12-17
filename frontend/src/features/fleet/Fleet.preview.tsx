import { useState } from "react";
import { createRoot } from "react-dom/client";
import { MemoryRouter } from "react-router-dom";
import { Laptop } from "@/components/icons/actions/action-icons";
import { BotIcon, FleetIcon } from "@/components/icons/features/editorial-icons";
import { PageLayout } from "@/components/ui/page-layout";
import { SectionNav } from "@/components/ui/section-nav";
import { SettingsSection } from "@/components/ui/settings-card";
import { ThemeProvider } from "@/components/ui/theme";
import type { FleetBot, FleetHost } from "@/api/fleet";
import { FleetBots } from "./FleetBots";
import { FleetHosts } from "./FleetHosts";
import "@/index.css";

const SAMPLE_BOTS: FleetBot[] = [
  {
    bot_id: "bot-1",
    bot_name: "Code Reviewer",
    username: "code_reviewer",
    can_manage: true,
    host_count: 2,
    online: true,
    busy_sessions: 1,
    idle_sessions: 1,
    status_text: "Reviewing PR #832",
    status_emoji: "🔍",
    cost_today_usd: 1.42,
    pending_count: 1,
    channels: [{ channel_id: "ch-1", channel_name: "engineering" }],
  },
  {
    bot_id: "bot-2",
    bot_name: "Research Assistant",
    username: "researcher",
    can_manage: true,
    host_count: 1,
    online: true,
    busy_sessions: 0,
    idle_sessions: 2,
    status_text: "Ready",
    status_emoji: null,
    cost_today_usd: 0.35,
    pending_count: 0,
    channels: [{ channel_id: "ch-2", channel_name: "general" }],
  },
  {
    bot_id: "bot-3",
    bot_name: "Ops Runner",
    username: "ops_runner",
    can_manage: false,
    host_count: 1,
    online: false,
    busy_sessions: 0,
    idle_sessions: 0,
    status_text: null,
    status_emoji: null,
    cost_today_usd: 0,
    pending_count: 0,
    channels: [{ channel_id: "ch-3", channel_name: "alerts" }],
  },
];

const SAMPLE_HOSTS: FleetHost[] = [
  {
    host_id: "host-1",
    bot_id: "bot-1",
    bot_name: "Code Reviewer",
    bot_username: "code_reviewer",
    device_name: "Haoweis-MacBook-Pro.local",
    agent_type: "claude-code",
    credential_prefix: "chr_live_9a2f",
    status: "active",
    online: true,
    connector_version: "0.4.2",
    created_at: new Date().toISOString(),
    mcp_connection_state: "connected",
  },
  {
    host_id: "host-2",
    bot_id: "bot-2",
    bot_name: "Research Assistant",
    bot_username: "researcher",
    device_name: "studio-mac-mini",
    agent_type: "codex",
    credential_prefix: "chr_live_4c10",
    status: "standby",
    online: false,
    connector_version: "0.4.1",
    created_at: new Date().toISOString(),
    mcp_connection_state: "auth_required",
  },
];

function FleetPreviewApp() {
  const [section, setSection] = useState<"bots" | "hosts">("bots");
  return (
    <MemoryRouter>
      <ThemeProvider>
        <div className="h-dvh overflow-hidden">
          <PageLayout
            title="Fleet"
            icon={FleetIcon}
            sectionLabel={section === "bots" ? "Bots" : "Hosts"}
            onRootClick={() => setSection("bots")}
            navigation={
              <SectionNav
                ariaLabel="Fleet sections"
                selected={section}
                onSelect={setSection}
                items={[
                  { id: "bots", label: "Bots", icon: BotIcon },
                  { id: "hosts", label: "Hosts", icon: Laptop },
                ]}
              />
            }
          >
            <SettingsSection
              title={section === "bots" ? "Bots" : "Hosts"}
              icon={section === "bots" ? BotIcon : Laptop}
            >
              {section === "bots" ? (
                <FleetBots bots={SAMPLE_BOTS} onOpenBot={() => {}} onCreateBot={() => {}} />
              ) : (
                <FleetHosts items={SAMPLE_HOSTS} refresh={async () => {}} onAddHost={() => {}} />
              )}
            </SettingsSection>
          </PageLayout>
        </div>
      </ThemeProvider>
    </MemoryRouter>
  );
}

createRoot(document.getElementById("root")!).render(<FleetPreviewApp />);
