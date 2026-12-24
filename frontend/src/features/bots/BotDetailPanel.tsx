import { PageSubTabs } from "@/components/ui/page-layout";
import { Banner } from "@/components/ui/banner";
import { HelpLabel } from "@/components/ui/help-text";
import { useCallback, useEffect, useRef, useState } from "react";
import toast from "react-hot-toast";
import {
  Activity,
  Ban,
  Check,
  Info,
  Pencil,
  Power,
  Laptop,
  RefreshCw,
  ShieldCheck,
  Users,
} from "@/components/icons/actions/action-icons";
import {
  disableBot,
  enableBot,
  deleteBot,
  updateBotProfile,
  refreshBotStatus,
  getBotStatus,
  listConnectorHosts,
  type ConnectorHost,
} from "@/api/bots";
import { uploadBotAvatar } from "@/api/avatars";
import { Avatar } from "@/components/ui/avatar";
import { PresenceDot } from "@/components/ui/presence-dot";
import { AvatarUpload } from "@/components/ui/AvatarUpload";
import { ActionButton } from "@/components/icons";
import { Input } from "@/components/ui/input";
import { DropdownSelect } from "@/components/ui/dropdown-select";
import { Textarea } from "@/components/ui/textarea";
import { Dialog } from "@/components/ui/dialog";
import { ConfirmDialog } from "@/components/ui/confirm-dialog";
import { EmptyState } from "@/components/ui/empty-state";
import { Field, SectionHead } from "@/components/ui/field";
import { Tip } from "@/components/ui/tip";
import { IconButton } from "@/components/ui/icon-button";
import { Switch } from "@/components/ui/switch";
import { Badge } from "@/components/ui/badge";
import { ButtonGroup } from "@/components/ui/button-group";
import { ItemList } from "@/components/ui/item";
import { SettingsCardSection } from "@/components/ui/settings-card";
import { AutoSaveSection, type AutoSaveState } from "@/components/ui/settings-form";
import { cn } from "@/lib/cn";
import { messageOf } from "@/lib/notify";
import { HostItem } from "./HostItem";
import { BotPostureSection } from "./BotPostureSection";
import { BotMcpPolicySection } from "./BotMcpPolicySection";
import { BotSocialAccessSection } from "./BotSocialAccessSection";
import { BotPermissionGrantsSection } from "./BotPermissionGrantsSection";
import { BotToBotGrantsSection } from "./BotToBotGrantsSection";
import { BotActivitySection } from "./BotActivitySection";
import { BotConnectionHistorySection } from "./BotConnectionHistorySection";
import type { BotItem } from "@/types";

const BOT_STATUS_OPTIONS = [
  { value: "", label: "No status" },
  { value: "Ready", label: "Ready" },
  { value: "Working", label: "Working" },
  { value: "Reviewing", label: "Reviewing" },
  { value: "Researching", label: "Researching" },
  { value: "Monitoring", label: "Monitoring" },
  { value: "Paused", label: "Paused" },
] as const;

type Tab = "overview" | "terminals" | "social" | "agent" | "events";

const TABS: { id: Tab; label: string; icon: typeof Info }[] = [
  { id: "overview", label: "Overview", icon: Info },
  { id: "terminals", label: "Hosts", icon: Laptop },
  { id: "social", label: "Social Access", icon: Users },
  { id: "agent", label: "Agent Access", icon: ShieldCheck },
  { id: "events", label: "Audit", icon: Activity },
];

function routeTab(value?: string): Tab {
  if (value === "hosts" || value === "terminals") return "terminals";
  if (value === "social" || value === "social-access") return "social";
  if (value === "agent" || value === "agent-access" || value === "access" || value === "permissions") return "agent";
  if (value === "audit" || value === "events") return "events";
  return "overview";
}

export function BotDetailTabs({ tab, onSelect }: { tab?: string; onSelect: (tab: Tab) => void }) {
  return <PageSubTabs ariaLabel="Bot details" selected={routeTab(tab)} onSelect={onSelect}
    controlSize="regular" items={TABS.map(({ id, label, icon: Icon }) => ({
      id, label, leading: <Icon className="h-3.5 w-3.5" aria-hidden="true" />,
    }))} />;
}

/**
 * Bot detail content for Fleet and the inline manager. Built on the shared identity-card anatomy
 * (DESIGN.md §2.13–2.15): identity header →
 * sectioned Overview (status editor, Details, Danger zone) → Permissions → Events.
 */
export function BotDetailPanel({
  bot,
  onError,
  onChanged,
  onPoll,
  onAddHost,
  onOpenHost,
  initialTab,
  tabsInPage = false,
  onEditorStateChange,
}: {
  bot: BotItem;
  onError: (msg: string) => void;
  onChanged: () => void;
  /** Silent background refetch for "live while open" (item 8) — no spinner. */
  onPoll: () => void;
  /** Starts the shared setup flow with this bot already selected. */
  onAddHost: () => void;
  onOpenHost?: (hostId: string, botId: string) => void;
  initialTab?: string;
  tabsInPage?: boolean;
  onEditorStateChange?: (state: { dirty: boolean; busy: boolean }) => void;
}) {
  const [tab, setTab] = useState<Tab>(() => routeTab(initialTab));
  const [toggling, setToggling] = useState(false);
  const [pendingDanger, setPendingDanger] = useState<"disable" | "delete" | null>(null);
  const [copiedId, setCopiedId] = useState(false);

  useEffect(() => setTab(routeTab(initialTab)), [initialTab, bot.bot_id]);

  async function copyBotId() {
    try {
      await navigator.clipboard.writeText(bot.bot_id);
      setCopiedId(true);
      window.setTimeout(() => setCopiedId(false), 1500);
    } catch {
      toast.error("Clipboard unavailable — select and copy manually");
    }
  }

  async function removeBot() {
    setToggling(true);
    try {
      await deleteBot(bot.bot_id);
      toast.success(`Deleted ${bot.display_name || bot.username}`);
      setPendingDanger(null);
      onChanged();
    } catch (e) {
      onError(messageOf(e));
    } finally {
      setToggling(false);
    }
  }

  async function setBotDisabled(disabled: boolean) {
    if (toggling) return;
    setToggling(true);
    try {
      if (disabled) {
        await disableBot(bot.bot_id);
        toast.success(`Disabled ${bot.display_name || bot.username} (host disconnected)`);
      } else {
        await enableBot(bot.bot_id);
        toast.success(`Enabled ${bot.display_name || bot.username}`);
      }
      setPendingDanger(null);
      onChanged();
    } catch (e) {
      onError(messageOf(e));
    } finally {
      setToggling(false);
    }
  }

  // A manual "Update status now" lifecycle (item 4) is actively polling. While
  // true, the live-while-open poll below stands down so the two don't overlap.
  const refreshLifecycleActive = useRef(false);

  // "Live while open" (item 8): no new websocket — just a bounded background
  // refetch so status set elsewhere (another admin, the bot, the scheduler)
  // shows up. Poll every ~20s and on window focus / tab becoming visible.
  // Paused while the manual refresh lifecycle is mid-poll, and skipped while
  // the tab is hidden. Cleaned up on unmount / bot change.
  useEffect(() => {
    const tick = () => {
      if (refreshLifecycleActive.current) return;
      if (document.visibilityState === "hidden") return;
      onPoll();
    };
    const id = window.setInterval(tick, 20_000);
    const onFocus = () => tick();
    const onVisibility = () => {
      if (document.visibilityState === "visible") tick();
    };
    window.addEventListener("focus", onFocus);
    document.addEventListener("visibilitychange", onVisibility);
    return () => {
      clearInterval(id);
      window.removeEventListener("focus", onFocus);
      document.removeEventListener("visibilitychange", onVisibility);
    };
  }, [bot.bot_id, onPoll]);

  async function handleAvatarUpload(file: File) {
    const url = await uploadBotAvatar(bot.bot_id, file);
    onChanged(); // refetch so avatar_url updates wherever the bot is shown
    return url;
  }

  const name = bot.display_name || bot.username;

  return (
    <div className={tabsInPage ? "space-y-4" : "rounded-sm bg-panel"}>
      {/* Identity header — the avatar is the upload entry (managers); presence dot
          per §2.7 sits on it, with the online/offline pill carrying the text. */}
      <div className={cn("flex items-start gap-3", tabsInPage
        ? "rounded-sm bg-panel p-6 max-md:p-4" : "pb-4 border-b border-control/80")}>
        <div className="relative shrink-0">
          {bot.can_manage ? (
            <AvatarUpload
              name={name}
              id={bot.bot_id}
              src={bot.avatar_url}
              size="large"
              onUpload={handleAvatarUpload}
            />
          ) : (
            <Avatar name={name} id={bot.bot_id} src={bot.avatar_url} size="large" />
          )}
          <PresenceDot
            contentSize="large"
            className={cn(
              "absolute bottom-0 right-0 ring-panel",
              bot.is_online ? "bg-success-400" : "bg-zinc-600"
            )}
            aria-hidden
          />
        </div>
        <div className="min-w-0 flex-1">
          <h2 className="font-semibold text-content-primary truncate">
            {name}
          </h2>
          <div className="flex flex-wrap items-center gap-2 text-regular text-content-muted">
            <span className="truncate">
              @{bot.username}
              {bot.status_text ? ` · ${bot.status_text}` : ""}
            </span>
            <Tip content={`Bot ID: ${bot.bot_id}`}>
              <span className="inline-flex items-center gap-1 font-code text-compact text-content-muted">
                <span>{copiedId ? "Copied" : `ID ${bot.bot_id.slice(0, 8)}`}</span>
                <ActionButton
                  action="copy"
                  context="resourceCard"
                  controlSize="compact"
                  accessibleLabel="Copy Bot ID"
                  onClick={() => void copyBotId()}
                />
              </span>
            </Tip>
          </div>
        </div>
        <ButtonGroup label="Bot status and actions" className="ml-auto shrink-0">
          {bot.is_disabled && (
            <Badge tone="danger" indicator>Disabled</Badge>
          )}
          <Badge tone={bot.is_online ? "success" : "neutral"} indicator title={bot.is_online ? "A host is online" : "No host is online"}>
            {bot.is_online ? "Online" : "Offline"}
          </Badge>
          {bot.can_manage && (
            <>
              <Tip align="end" content={bot.is_disabled ? "Enable bot — allow its host to reconnect." : "Disable bot — disconnect its host and keep it offline. Channels and history are kept."}>
                <IconButton
                  label={bot.is_disabled ? "Enable bot" : "Disable bot"}
                  tone={bot.is_disabled ? "neutral" : "danger"}
                  controlSize="compact"
                  disabled={toggling}
                  onClick={() => (bot.is_disabled ? void setBotDisabled(false) : setPendingDanger("disable"))}
                >
                  {bot.is_disabled ? <Power className="h-3.5 w-3.5" aria-hidden="true" /> : <Ban className="h-3.5 w-3.5" aria-hidden="true" />}
                </IconButton>
              </Tip>
              <Tip align="end" content="Delete bot — remove it from all channels and delete its hosts. This cannot be undone.">
                <ActionButton
                  action="delete"
                  context="inlineEdit"
                  accessibleLabel="Delete bot"
                  controlSize="compact"
                  disabled={toggling}
                  onClick={() => setPendingDanger("delete")}
                />
              </Tip>
            </>
          )}
        </ButtonGroup>
      </div>

      {/* Tab strip */}
      {!tabsInPage && <BotDetailTabs tab={tab} onSelect={setTab} />}

      <div className={tabsInPage ? "rounded-sm bg-panel p-6 max-md:p-4" : "pt-4"}>
        <div hidden={tab !== "overview"}>
          <BotOverview
            bot={bot}
            onError={onError}
            onChanged={onChanged}
            lifecycleActiveRef={refreshLifecycleActive}
            onEditorStateChange={onEditorStateChange}
          />
        </div>
        {tab === "social" && (
          <BotSocialAccessSection botId={bot.bot_id} />
        )}
        {tab === "agent" && (
          <div className="space-y-2">
            <BotPostureSection botId={bot.bot_id} />
            {bot.can_manage && <BotMcpPolicySection botId={bot.bot_id} />}
            <BotPermissionGrantsSection botId={bot.bot_id} />
            <BotToBotGrantsSection botId={bot.bot_id} />
          </div>
        )}
        {tab === "terminals" && (
          bot.can_manage ? (
            <BotHostsSection
              botId={bot.bot_id}
              onError={onError}
              onAddHost={onAddHost}
              onOpenHost={onOpenHost}
            />
          ) : (
            <p className="text-compact text-content-muted">Only the bot owner or an administrator can view hosts.</p>
          )
        )}
        {tab === "events" && (
          <div className="space-y-4">
            <BotConnectionHistorySection botId={bot.bot_id} />
            <BotActivitySection botId={bot.bot_id} />
          </div>
        )}
      </div>

      {pendingDanger === "disable" && (
        <ConfirmDialog
          title="Disable this bot?"
          confirmAction="disable"
          confirmLabel="Disable bot"
          busy={toggling}
          onClose={() => setPendingDanger(null)}
          onConfirm={() => void setBotDisabled(true)}
        >
          <p>
            <strong className="text-content-primary">@{bot.username}</strong> is disconnected
            immediately and stops answering, including any work in progress.
          </p>
          <p className="mt-2">
            Channel memberships, message history, and host bindings are kept. You can re-enable it anytime.
          </p>
        </ConfirmDialog>
      )}
      {pendingDanger === "delete" && (
        <ConfirmDialog
          title="Delete this bot?"
          confirmAction="delete"
          confirmLabel="Delete bot"
          busy={toggling}
          onClose={() => setPendingDanger(null)}
          onConfirm={() => void removeBot()}
        >
          <p>
            This permanently deletes <strong className="text-content-primary">@{bot.username}</strong>,
            disconnects and removes all of its hosts, and removes it from every channel.
          </p>
        </ConfirmDialog>
      )}
    </div>
  );
}

function BotHostsSection({
  botId,
  onError,
  onAddHost,
  onOpenHost,
}: {
  botId: string;
  onError: (msg: string) => void;
  onAddHost: () => void;
  onOpenHost?: (hostId: string, botId: string) => void;
}) {
  const [items, setItems] = useState<ConnectorHost[]>([]);

  const load = useCallback(async () => {
    try {
      setItems(await listConnectorHosts(botId));
    } catch (e) {
      onError(String(e));
    }
  }, [botId, onError]);

  useEffect(() => {
    void load();
    const id = window.setInterval(() => void load(), 20_000);
    return () => clearInterval(id);
  }, [botId, load]);

  return (
    <section className="space-y-3">
      <div className="flex flex-wrap items-start justify-between gap-3">
        <div>
          <SectionHead><HelpLabel help={<>A host is this bot running on a specific device. Each one has its own
            credential, agent, workspace, and connection state. One host is active at a time.
          </>}>Hosts</HelpLabel></SectionHead>

        </div>
        <ActionButton
          action="add"
          context="toolbar"
          accessibleLabel="Add host"
          controlSize="compact"
          onClick={onAddHost}
        />
      </div>
      {items.length === 0 && (
        <EmptyState
          icon={Laptop}
          title="This bot has no hosts yet"
          hint="Add a host to choose where the bot runs."
          className="py-4"
        />
      )}
      <ItemList presentationLevel="medium" controlSize="regular">
        {items.map((item) => <HostItem key={item.host_id} item={{ ...item, bot_id: botId }}
          onOpen={onOpenHost ? (host) => onOpenHost(host.host_id, host.bot_id) : undefined} />)}
      </ItemList>
    </section>
  );
}

function BotOverview({
  bot,
  onError,
  onChanged,
  lifecycleActiveRef,
  onEditorStateChange,
}: {
  bot: BotItem;
  onError: (msg: string) => void;
  onChanged: () => void;
  lifecycleActiveRef: React.MutableRefObject<boolean>;
  onEditorStateChange?: (state: { dirty: boolean; busy: boolean }) => void;
}) {
  if (!bot.can_manage) {
    return (
      <EmptyState
        icon={Info}
        title="Read-only bot"
        hint="Only the bot owner or an administrator can edit this bot's profile."
        className="py-6"
      />
    );
  }

  return (
    <BotStatusEditor
      bot={bot}
      onError={onError}
      onChanged={onChanged}
      lifecycleActiveRef={lifecycleActiveRef}
      onEditorStateChange={onEditorStateChange}
    />
  );
}

/**
 * Manager editor for a bot's status line, "information" (description), and the
 * scheduled self-update. Three ways the status gets set — manual (this form), the
 * bot writing its own via POST /bots/:id/self-status (bot token), and the schedule
 * (connector re-runs the prompt every N minutes and writes back) — all land in the
 * same fields; this form owns the manual path + the schedule config.
 */
function BotStatusEditor({
  bot,
  onError,
  onChanged,
  lifecycleActiveRef,
  onEditorStateChange,
}: {
  bot: BotItem;
  onError: (msg: string) => void;
  onChanged: () => void;
  lifecycleActiveRef: React.MutableRefObject<boolean>;
  onEditorStateChange?: (state: { dirty: boolean; busy: boolean }) => void;
}) {
  const [statusText, setStatusText] = useState(bot.status_text ?? "");
  const [description, setDescription] = useState(bot.description ?? "");
  const [externalProcessor, setExternalProcessor] = useState(bot.external_processor ?? false);
  const [processorName, setProcessorName] = useState(bot.processor_name ?? "");
  const [processorPrivacyUrl, setProcessorPrivacyUrl] = useState(bot.processor_privacy_url ?? "");
  const [processorDataUse, setProcessorDataUse] = useState(bot.processor_data_use ?? "");
  const [processorPolicyVersion, setProcessorPolicyVersion] = useState(bot.processor_policy_version ?? "1");
  const [auto, setAuto] = useState(bot.status_auto_update ?? false);
  const [prompt, setPrompt] = useState(bot.status_update_prompt ?? "");
  const [interval, setIntervalMin] = useState(
    bot.status_update_interval_minutes != null ? String(bot.status_update_interval_minutes) : "60"
  );
  const [saveState, setSaveState] = useState<AutoSaveState>("idle");
  const savedTimerRef = useRef<number | null>(null);
  const [toggleBusy, setToggleBusy] = useState<"external" | "auto" | null>(null);
  const [externalDialogOpen, setExternalDialogOpen] = useState(false);
  const [externalDialogError, setExternalDialogError] = useState<string | null>(null);
  const [promptOpen, setPromptOpen] = useState(false);
  const [promptDraft, setPromptDraft] = useState("");
  const [intervalDraft, setIntervalDraft] = useState("60");
  const [promptDialogError, setPromptDialogError] = useState<string | null>(null);

  const [saveError, setSaveError] = useState<string | null>(null);
  const resetDraft = useCallback(() => {
    setStatusText(bot.status_text ?? "");
    setDescription(bot.description ?? ""); setExternalProcessor(bot.external_processor ?? false);
    setProcessorName(bot.processor_name ?? ""); setProcessorPrivacyUrl(bot.processor_privacy_url ?? "");
    setProcessorDataUse(bot.processor_data_use ?? ""); setProcessorPolicyVersion(bot.processor_policy_version ?? "1");
    setAuto(bot.status_auto_update ?? false); setPrompt(bot.status_update_prompt ?? "");
    setIntervalMin(String(bot.status_update_interval_minutes ?? 60));
    setSaveError(null);
    setSaveState("idle");
  }, [bot.status_text, bot.description, bot.external_processor, bot.processor_name,
    bot.processor_privacy_url, bot.processor_data_use, bot.processor_policy_version,
    bot.status_auto_update, bot.status_update_prompt, bot.status_update_interval_minutes]);
  useEffect(() => { resetDraft(); }, [bot.bot_id, resetDraft]);
  useEffect(() => () => {
    if (savedTimerRef.current !== null) window.clearTimeout(savedTimerRef.current);
  }, []);
  const busy = saveState === "saving";
  const dirty = description.trim() !== (bot.description ?? "").trim();
  useEffect(() => { onEditorStateChange?.({ dirty, busy }); }, [dirty, busy, onEditorStateChange]);
  useEffect(() => () => onEditorStateChange?.({ dirty: false, busy: false }), [onEditorStateChange]);

  // Manual "Update status now" completion lifecycle (item 4). Instead of blind
  // 5/15/30s reloads, we ask the agent then POLL the bot's status every ~4s for
  // up to ~60s, watching for status_updated_at to advance past the value we
  // captured at click time. Newer → re-pull + a transient "✓ status updated".
  // 60s with no change → a soft "still working" note (not an error). The button
  // shows "Waiting for the agent…" throughout.
  type RefreshPhase = "idle" | "waiting" | "done" | "timeout";
  const [refreshPhase, setRefreshPhase] = useState<RefreshPhase>("idle");
  // All pending timeouts (poll ticks + the transient-state auto-clear) live here
  // so unmount / bot change tears every one down.
  const timersRef = useRef<number[]>([]);
  const clearTimers = () => {
    timersRef.current.forEach(clearTimeout);
    timersRef.current = [];
  };
  useEffect(
    () => () => {
      clearTimers();
      lifecycleActiveRef.current = false;
    },
    [bot.bot_id, lifecycleActiveRef]
  );

  const POLL_INTERVAL_MS = 4000;
  const POLL_BUDGET_MS = 60_000;
  const TRANSIENT_MS = 5000;

  async function refreshNow() {
    if (refreshPhase === "waiting") return;
    // "before" anchor — a status write is detected when the server reports a
    // strictly newer timestamp than this. Captured before we ask the agent.
    const before = bot.status_updated_at ? Date.parse(bot.status_updated_at) : 0;
    clearTimers();
    setRefreshPhase("waiting");
    try {
      await refreshBotStatus(bot.bot_id);
      toast.success("Asked the bot to update its status");
    } catch (e) {
      onError(String(e));
      setRefreshPhase("idle");
      return;
    }

    lifecycleActiveRef.current = true;
    const deadline = Date.now() + POLL_BUDGET_MS;
    const finish = (phase: "done" | "timeout") => {
      lifecycleActiveRef.current = false;
      setRefreshPhase(phase);
      // Auto-clear the transient state back to idle.
      timersRef.current.push(
        window.setTimeout(() => setRefreshPhase("idle"), TRANSIENT_MS)
      );
    };
    const poll = async () => {
      try {
        const st = await getBotStatus(bot.bot_id);
        const updated = st.status_updated_at ? Date.parse(st.status_updated_at) : 0;
        if (updated > before) {
          onChanged(); // re-pull the full profile → drafts re-seed below
          finish("done");
          return;
        }
      } catch {
        // Transient read error — keep polling until the budget runs out.
      }
      if (Date.now() >= deadline) {
        finish("timeout");
        return;
      }
      timersRef.current.push(window.setTimeout(poll, POLL_INTERVAL_MS));
    };
    timersRef.current.push(window.setTimeout(poll, POLL_INTERVAL_MS));
  }

  async function autoSaveProfile(patch: { status_emoji?: string; status_text?: string; description?: string }) {
    if (savedTimerRef.current !== null) {
      window.clearTimeout(savedTimerRef.current);
      savedTimerRef.current = null;
    }
    setSaveState("saving");
    setSaveError(null);
    try {
      await updateBotProfile(bot.bot_id, patch);
      setSaveState("saved");
      savedTimerRef.current = window.setTimeout(() => setSaveState("idle"), 2000);
      onChanged();
    } catch (e) {
      setSaveState("error");
      setSaveError(e instanceof Error ? e.message : "Couldn't save bot profile");
    }
  }

  function handleStatusChange(next: string) {
    setStatusText(next);
    void autoSaveProfile({ status_emoji: "", status_text: next.trim() });
  }

  function handleDescriptionBlur() {
    const trimmed = description.trim();
    if (trimmed === (bot.description ?? "").trim()) return;
    void autoSaveProfile({ description: trimmed });
  }

  async function saveExternalConfig() {
    if (!processorName.trim() || !processorDataUse.trim() || !/^https:\/\//i.test(processorPrivacyUrl.trim())) {
      setExternalDialogError("Provider name, data-use disclosure, and an HTTPS privacy URL are required.");
      return;
    }
    setExternalDialogError(null);
    setToggleBusy("external");
    try {
      await updateBotProfile(bot.bot_id, {
        external_processor: true,
        processor_name: processorName.trim(),
        processor_privacy_url: processorPrivacyUrl.trim(),
        processor_data_use: processorDataUse.trim(),
        processor_policy_version: processorPolicyVersion.trim() || "1",
      });
      setExternalProcessor(true);
      setExternalDialogOpen(false);
      toast.success("External AI turned on");
      onChanged();
    } catch (e) {
      setExternalDialogError(e instanceof Error ? e.message : "Couldn't save external AI settings");
    } finally {
      setToggleBusy(null);
    }
  }

  async function toggleExternalProcessor(next: boolean) {
    if (!next) {
      setToggleBusy("external");
      try {
        await updateBotProfile(bot.bot_id, { external_processor: false });
        setExternalProcessor(false);
        toast.success("External AI turned off");
        onChanged();
      } catch (e) {
        onError(messageOf(e));
      } finally {
        setToggleBusy(null);
      }
      return;
    }
    if (
      processorName.trim() &&
      processorDataUse.trim() &&
      /^https:\/\//i.test(processorPrivacyUrl.trim())
    ) {
      await saveExternalConfig();
    } else {
      setExternalDialogError(null);
      setExternalDialogOpen(true);
    }
  }

  async function saveAutoRefreshConfig(nextPrompt: string, nextInterval: string) {
    if (!nextPrompt.trim()) {
      setPromptDialogError("A status update prompt is required.");
      return;
    }
    const mins = Number(nextInterval);
    const clamped = Number.isFinite(mins) ? Math.max(5, Math.min(10_080, Math.round(mins))) : 60;
    setPromptDialogError(null);
    setToggleBusy("auto");
    try {
      await updateBotProfile(bot.bot_id, {
        status_auto_update: true,
        status_update_prompt: nextPrompt.trim(),
        status_update_interval_minutes: clamped,
      });
      setPrompt(nextPrompt.trim());
      setIntervalMin(String(clamped));
      setAuto(true);
      setPromptOpen(false);
      toast.success("Auto-refresh turned on");
      onChanged();
    } catch (e) {
      setPromptDialogError(e instanceof Error ? e.message : "Couldn't update auto-refresh");
    } finally {
      setToggleBusy(null);
    }
  }

  async function toggleAutoRefresh(next: boolean) {
    if (!next) {
      setToggleBusy("auto");
      try {
        await updateBotProfile(bot.bot_id, { status_auto_update: false });
        setAuto(false);
        toast.success("Auto-refresh turned off");
        onChanged();
      } catch (e) {
        onError(messageOf(e));
      } finally {
        setToggleBusy(null);
      }
      return;
    }
    if (prompt.trim()) {
      await saveAutoRefreshConfig(prompt, interval);
    } else {
      setPromptDraft(prompt);
      setIntervalDraft(interval);
      setPromptDialogError(null);
      setPromptOpen(true);
    }
  }

  return (
    <div className="space-y-2">
      <AutoSaveSection
        title="Profile"
        saveState={saveState}
        error={saveError}
        className="border-t-0 pt-0"
        actions={
          <Tip align="end" content={refreshPhase === "waiting" ? "Waiting for the agent to update its status…" : refreshPhase === "done" ? "Status updated" : "Update status now — ask the bot to refresh its status using the saved prompt."}>
            <IconButton label="Update bot status" controlSize="compact" type="button" onClick={() => void refreshNow()} disabled={refreshPhase === "waiting"} aria-busy={refreshPhase === "waiting"}>
              {refreshPhase === "done" ? <Check className="h-4 w-4 text-success-400" /> : <RefreshCw className={cn("h-4 w-4", refreshPhase === "waiting" && "animate-spin motion-reduce:animate-none")} />}
            </IconButton>
          </Tip>
        }
      >
        <Field label="Status" htmlFor="bot-status-select">
          <DropdownSelect
            ariaLabel="Bot status"
            controlWidth="fill"
            label={
              BOT_STATUS_OPTIONS.find((o) => o.value === statusText)?.label ??
              (statusText || "No status")
            }
            value={statusText}
            options={[
              ...BOT_STATUS_OPTIONS.map((option) => ({
                value: option.value,
                label: option.label,
              })),
              ...(statusText && !BOT_STATUS_OPTIONS.some((option) => option.value === statusText)
                ? [{ value: statusText, label: statusText }]
                : []),
            ]}
            onSelect={(next) => {
              if (!busy) handleStatusChange(next);
            }}
          />
        </Field>

        <Field label="Description" hint="Saves automatically when you finish editing.">
          <Textarea
            value={description}
            disabled={busy}
            onChange={(e) => setDescription(e.target.value)}
            onBlur={handleDescriptionBlur}
            placeholder="What this bot does"
            rows={3}
            className="resize-y"
            aria-label="Bot description"
          />
        </Field>

        {refreshPhase === "timeout" && (
          <p className="text-compact text-warning-400/80 leading-heading">
            The agent hasn't responded yet — it may still be working. Its status will update
            here on its own once it writes back.
          </p>
        )}
      </AutoSaveSection>

      <SettingsCardSection title="Automation & disclosure">
        <div className="space-y-4">
          <div className="flex items-center gap-2">
            <Switch
              label="Sends channel data to an external AI provider"
              stateText={externalProcessor ? processorName || "On" : "Off"}
              labelPosition="start"
              className="min-w-0 flex-1"
              checked={externalProcessor}
              disabled={toggleBusy === "external"}
              onChange={(e) => void toggleExternalProcessor(e.target.checked)}
            />
            {externalProcessor && (
              <IconButton
                label="Edit external AI disclosure"
                controlSize="compact"
                type="button"
                onClick={() => {
                  setExternalDialogError(null);
                  setExternalDialogOpen(true);
                }}
              >
                <Pencil className="w-3.5 h-3.5" aria-hidden="true" />
              </IconButton>
            )}
          </div>

          <div className="flex items-center gap-2">
            <Switch
              label={<HelpLabel help="Asks the bot with the status prompt on a schedule (min 5 minutes) and writes the answer back. Needs the bot online.">Auto-refresh status</HelpLabel>}
              stateText={auto ? `Every ${interval} min` : "Off"}
              labelPosition="start"
              className="min-w-0 flex-1"
              checked={auto}
              disabled={toggleBusy === "auto"}
              onChange={(e) => void toggleAutoRefresh(e.target.checked)}
            />
            {auto && (
              <IconButton
                label="Edit auto-refresh settings"
                controlSize="compact"
                type="button"
                onClick={() => {
                  setPromptDraft(prompt);
                  setIntervalDraft(interval);
                  setPromptDialogError(null);
                  setPromptOpen(true);
                }}
              >
                <Pencil className="w-3.5 h-3.5" aria-hidden="true" />
              </IconButton>
            )}
          </div>
        </div>
      </SettingsCardSection>

      {externalDialogOpen && (
        <Dialog
          title="External AI disclosure"
          onClose={() => toggleBusy !== "external" && setExternalDialogOpen(false)}
          maxWidth="max-w-md"
        >
          <div className="space-y-3">
            {externalDialogError && <Banner severity="error">{externalDialogError}</Banner>}
            <Field label="Provider name">
              <Input
                value={processorName}
                onChange={(e) => setProcessorName(e.target.value)}
                placeholder="OpenAI, Anthropic, or operator name"
              />
            </Field>
            <Field label="Provider privacy URL">
              <Input
                value={processorPrivacyUrl}
                onChange={(e) => setProcessorPrivacyUrl(e.target.value)}
                placeholder="https://…"
              />
            </Field>
            <Field label="Data use shown to members">
              <Textarea
                value={processorDataUse}
                onChange={(e) => setProcessorDataUse(e.target.value)}
                rows={2}
                placeholder="Messages and selected workspace context are sent to generate replies."
              />
            </Field>
            <Field hint="Changing the disclosure version requires members to consent again before their next AI-directed message." label="Disclosure version">
              <Input
                value={processorPolicyVersion}
                onChange={(e) => setProcessorPolicyVersion(e.target.value)}
                placeholder="1"
              />
            </Field>
          </div>
          <ButtonGroup label="External AI disclosure actions" className="justify-end">
            <ActionButton
              action="cancel"
              context="dialog"
              disabled={toggleBusy === "external"}
              onClick={() => setExternalDialogOpen(false)}
            />
            <ActionButton
              action="save"
              context="settings"
              loading={toggleBusy === "external"}
              disabled={toggleBusy === "external"}
              onClick={() => void saveExternalConfig()}
            />
          </ButtonGroup>
        </Dialog>
      )}

      {promptOpen && (
        <Dialog
          title={<HelpLabel help="The bot answers this prompt on the schedule and the reply becomes its status.">Auto-refresh status</HelpLabel>}
          onClose={() => toggleBusy !== "auto" && setPromptOpen(false)}
          maxWidth="max-w-md"
        >
          <div className="space-y-3">
            {promptDialogError && <Banner severity="error">{promptDialogError}</Banner>}
            <Field label="Interval (minutes)" htmlFor="bot-status-interval" hint="Minimum 5 minutes.">
              <Input
                id="bot-status-interval"
                type="number"
                min={5}
                value={intervalDraft}
                onChange={(e) => setIntervalDraft(e.target.value)}
              />
            </Field>
            <Field label="Status update prompt" htmlFor="bot-status-prompt">
              <Textarea
                id="bot-status-prompt"
                value={promptDraft}
                onChange={(e) => setPromptDraft(e.target.value)}
                placeholder="Prompt the bot runs to compose its own status, e.g. 'Summarize what you're working on in under 10 words.'"
                rows={4}
              />
            </Field>
          </div>
          <ButtonGroup label="Status prompt actions" className="justify-end">
            <ActionButton
              action="cancel"
              context="dialog"
              disabled={toggleBusy === "auto"}
              onClick={() => setPromptOpen(false)}
            />
            <ActionButton
              action="save"
              context="settings"
              loading={toggleBusy === "auto"}
              disabled={toggleBusy === "auto"}
              onClick={() => void saveAutoRefreshConfig(promptDraft, intervalDraft)}
            />
          </ButtonGroup>
        </Dialog>
      )}
    </div>
  );
}
