import { BotHostBindingStatus, HostLifecycle, ConnectionState } from "@/api/hosts";
import { useState } from "react";
import { createRoot } from "react-dom/client";
import { MemoryRouter } from "react-router-dom";
import { Laptop } from "@/components/icons/actions/action-icons";
import { BotIcon, FleetIcon } from "@/components/icons/features/editorial-icons";
import { PageLayout, PageSubTabs } from "@/components/ui/page-layout";
import { SectionNav } from "@/components/ui/section-nav";
import { SettingsSection } from "@/components/ui/settings-card";
import { ThemeProvider } from "@/components/ui/theme";
import type { FleetBot, FleetHost } from "@/api/fleet";
import type { Host } from "@/api/hosts";
import type { BotItem } from "@/types";
import { FleetBots } from "./FleetBots";
import { FleetHosts } from "./FleetHosts";
import { FleetHostDetail } from "./FleetHostDetail";
import { HostWorkspaceDialog } from "./HostWorkspaceDialog";
import { ActionButton } from "@/components/icons/actions/action-button";
import { BotDetailPanel, BotDetailTabs } from "@/features/bots/BotDetailPanel";
import "@/index.css";
import { hostDisplayName } from "@/lib/hostName";
import type { HostSession } from "@/api/sessionControl";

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
    host_id: "device-1",
    bot_id: "bot-1",
    bot_name: "Code Reviewer",
    bot_username: "code_reviewer",
    device_name: "Local Mac",
    agent_type: "claude-code",
    credential_prefix: "chr_live_9a2f",
    status: BotHostBindingStatus.Active,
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
    status: BotHostBindingStatus.Standby,
    online: false,
    connector_version: "0.4.1",
    created_at: new Date().toISOString(),
    mcp_connection_state: "auth_required",
  },
  {
    host_id: "device-1",
    bot_id: "bot-2",
    bot_name: "Research Assistant",
    bot_username: "researcher",
    device_name: "Local Mac",
    agent_type: "codex",
    credential_prefix: "chr_live_6e12",
    status: BotHostBindingStatus.Active,
    online: true,
    created_at: new Date().toISOString(),
    mcp_connection_state: "connected",
  },
  {
    host_id: "device-3",
    bot_id: "bot-3",
    bot_name: "Ops Runner",
    bot_username: "ops_runner",
    device_name: "Unnamed terminal",
    agent_type: "codex",
    credential_prefix: "",
    status: BotHostBindingStatus.Disabled,
    online: false,
    created_at: "2026-12-23T06:04:30Z",
    mcp_connection_state: "unconfigured",
  },
];

const SAMPLE_DEVICE: Host = {
  host_id: "device-1",
  uri: "cheers:host/device-1",
  device_name: "Local Mac",
  credential_prefix: null,
  status: HostLifecycle.Active,
  connection_state: ConnectionState.Online,
  connector_version: "0.1.61",
  capabilities: null,
  allowed_roots: ["/workspace/project"],
  last_seen_at: null,
  connected_at: null,
  created_at: "2026-12-01T10:00:00Z",
  updated_at: "2026-12-01T10:00:00Z",
  revoked_at: null,
  bindings: [
    { binding_id: "binding-1", bot_id: "bot-1", bot_uri: "cheers:bot/bot-1", username: "code_reviewer", display_name: "Code Reviewer", avatar_url: null, agent_type: "claude-code", status: BotHostBindingStatus.Active, root_scope: null },
    { binding_id: "binding-2", bot_id: "bot-2", bot_uri: "cheers:bot/bot-2", username: "researcher", display_name: "Research Assistant", avatar_url: null, agent_type: "codex", status: BotHostBindingStatus.Active, root_scope: null },
  ],
};
const SAMPLE_EMPTY_DEVICE: Host = {
  ...SAMPLE_DEVICE,
  host_id: "device-2",
  uri: "cheers:host/device-2",
  device_name: "Spare Mac",
  bindings: [],
};
const SAMPLE_DISABLED_BINDING_DEVICE: Host = {
  ...SAMPLE_DEVICE,
  host_id: "device-3",
  uri: "cheers:host/device-3",
  device_name: "Unnamed terminal",
  status: HostLifecycle.Active,
  connection_state: ConnectionState.Offline,
  connector_version: null,
  allowed_roots: [],
  created_at: "2026-12-23T06:04:30Z",
  bindings: [
    { binding_id: "binding-3", bot_id: "bot-3", bot_uri: "cheers:bot/bot-3", username: "ops_runner", display_name: "Ops Runner", avatar_url: null, agent_type: "codex", status: BotHostBindingStatus.Disabled, root_scope: null },
  ],
};
const SAMPLE_BOT_DETAIL: BotItem = {
  bot_id: "bot-1",
  username: "code_reviewer",
  display_name: "Code Reviewer",
  status_text: "Reviewing PR #832",
  is_online: true,
  can_manage: true,
  description: "Reviews code changes and summarizes findings.",
};

function FleetPreviewApp() {
  const [section, setSection] = useState<"bots" | "hosts">("bots");
  const [detailHost, setDetailHost] = useState<string | null>(null);
  const [detailBot, setDetailBot] = useState<string | null>(null);
  const [botTab, setBotTab] = useState("overview");
  const [hostTab, setHostTab] = useState<"device" | "agent" | "connection" | "sessions">("device");
  const [workspaceOpen, setWorkspaceOpen] = useState(false);
  const [selectedSession, setSelectedSession] = useState<{ botId: string; sessionId: string } | undefined>();
  const detailOpen = Boolean(detailBot || detailHost);
  const selectedHost = [SAMPLE_DEVICE, SAMPLE_EMPTY_DEVICE, SAMPLE_DISABLED_BINDING_DEVICE].find((host) => host.host_id === detailHost);
  const selectedBindings = SAMPLE_HOSTS.filter((host) => host.host_id === detailHost);
  const closeDetail = () => { setDetailBot(null); setDetailHost(null); setWorkspaceOpen(false); };
  return (
    <MemoryRouter>
      <ThemeProvider>
        <div className="h-dvh overflow-hidden">
          <PageLayout
            title="Fleet"
            icon={FleetIcon}
            sectionLabel={section === "bots" ? "Bots" : "Hosts"}
            subSectionLabel={detailBot ? SAMPLE_BOT_DETAIL.display_name : selectedHost
              ? hostDisplayName(selectedHost.device_name, selectedHost.host_id) : undefined}
            onRootClick={() => setSection("bots")}
            onSectionClick={closeDetail}
            onBack={detailOpen ? closeDetail : undefined}
            backLabel={detailBot ? "Back to bots" : detailHost ? "Back to hosts" : undefined}
            subNavigation={detailBot ? <BotDetailTabs tab={botTab} onSelect={setBotTab} /> : detailHost ?
              <PageSubTabs ariaLabel="Host details" selected={hostTab} onSelect={(tab) => { setHostTab(tab); setSelectedSession(undefined); }}
                items={[{ id: "device", label: "Device" }, { id: "agent", label: "Agent" },
                  { id: "connection", label: "Connection" }, { id: "sessions", label: "Sessions" }]}
                actions={hostTab === "sessions" && selectedHost && selectedBindings.some((item) => item.status === BotHostBindingStatus.Active && item.online)
                  ? <ActionButton action="add" context="toolbar" accessibleLabel="Create workspace from host"
                      onClick={() => setWorkspaceOpen(true)} /> : undefined} /> : undefined}
            navigation={
              <SectionNav
                ariaLabel="Fleet sections"
                selected={section}
                onSelect={(next) => { setSection(next); closeDetail(); }}
                items={[
                  { id: "bots", label: "Bots", icon: BotIcon },
                  { id: "hosts", label: "Hosts", icon: Laptop },
                ]}
              />
            }
          >
            {detailBot ? <BotDetailPanel bot={SAMPLE_BOT_DETAIL} initialTab={botTab} tabsInPage
              onError={() => {}} onChanged={() => {}} onPoll={() => {}} onAddHost={() => {}} />
              : detailHost ? <FleetHostDetail host={selectedHost} binding={selectedBindings[0]} bindings={selectedBindings}
                tab={hostTab} selectedSession={selectedSession} onChanged={() => {}} onOpenSession={() => {}}
                onSelectSession={(binding, session: HostSession | null) => setSelectedSession(session
                  ? { botId: binding.bot_id, sessionId: session.session_id } : undefined)} /> : <SettingsSection
              title={section === "bots" ? "Bots" : "Hosts"}
              icon={section === "bots" ? BotIcon : Laptop}
            >
              {section === "bots" ? (
                <FleetBots bots={SAMPLE_BOTS} onOpenBot={(id) => { setDetailBot(id); setBotTab("overview"); }} onCreateBot={() => {}} />
              ) : (
                <FleetHosts items={SAMPLE_HOSTS} myHosts={[SAMPLE_DEVICE, SAMPLE_EMPTY_DEVICE, SAMPLE_DISABLED_BINDING_DEVICE]} refresh={async () => {}} onAddHost={() => {}} onOpenHost={(id) => { setHostTab("device"); setSelectedSession(undefined); setDetailHost(id); }} />
              )}
            </SettingsSection>}
          </PageLayout>
          {workspaceOpen && selectedHost && <HostWorkspaceDialog hostId={selectedHost.host_id}
            deviceName={selectedHost.device_name} bindings={selectedBindings.filter((item) => item.status === BotHostBindingStatus.Active)}
            onClose={() => setWorkspaceOpen(false)} onCreated={() => setWorkspaceOpen(false)} />}
        </div>
      </ThemeProvider>
    </MemoryRouter>
  );
}

createRoot(document.getElementById("root")!).render(<FleetPreviewApp />);
