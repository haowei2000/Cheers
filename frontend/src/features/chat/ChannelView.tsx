import { scopeKey } from "@/lib/submissions/types";
import { useSubmissionRecovery } from "@/lib/submissions/useSubmissionRecovery";
import { SubmissionRecoveryPanel } from "./SubmissionRecoveryPanel";
import { acknowledgeSubmissionContext } from "./submissionDraft";
import { fromJsonString } from "@bufbuild/protobuf";
import { SendMessageRequestSchema } from "@cheers/contracts/chat/v2";
import { ResourceCardProvider } from "./ResourceCardContext";
import { channelFileClient } from "./workbench/channelFileClient";
import { clientSessionGeneration } from "@/lib/clientSession";
import { AnnotationProvider, AnnotationsWindow } from "@/features/annotations/AnnotationProvider";
import { PanelWorkspace } from "./workbench/PanelWorkspace";
import { Button as UiButton } from "@/components/ui/button";
import { ButtonGroup } from "@/components/ui/button-group";
import {
  useState,
  useCallback,
  useEffect,
  useRef,
  useMemo,
  lazy,
  Suspense,
} from "react";
import {
  Loader2,
  PanelLeftClose,
  PanelLeftOpen,
  X,
  Copy,
  Forward,
  WifiOff,
} from "@/components/icons/actions/action-icons";
import toast from "react-hot-toast";
import { submitComposer } from "@/lib/submissions/applicationSubmissions";
import { listMessages, sendMessage, sendResourceInteraction } from "@/api/messages";
import {
  useContextPickStore,
  toBundle,
  messageContextItem,
  workbenchFileContextItem,
  contextItemLocator,
  type ContextItem,
} from "./context/contextPick";
import { ContextPickBar, ContextPickerButton } from "./context/ContextPickBar";
import { useChatStore } from "@/stores/chatStore";
import { MessageList } from "./MessageList";
import { DiscussionView } from "./DiscussionView";
import { ConversationViewport } from "./ConversationViewport";
import { contentWithReplyQuote, type ReplyTarget } from "./replyDraft";
import { SessionAttachBanner, useSessionAttach } from "./SessionAttachBanner";
import { findSessionReference, type SessionReference } from "./sessionReference";
import { SuggestedQuestionsComposerBanner } from "./SuggestedQuestionsComposerBanner";
import { findActiveBotSuggestions, type SuggestedQuestion } from "./suggestedQuestions";
import type { ForwardSource } from "@/api/messages";
import { ForwardDialog } from "./ForwardDialog";
import type { MessageActionHandlers } from "./MessageItem";
import {
  MessageComposer,
  type MentionCandidate,
  type CommandCandidate,
} from "./MessageComposer";
import { ComposerTurnPolicy, useTurnPolicy } from "./ComposerTurnPolicy";
import { SessionChip } from "./SessionChip";
import { ComposerModelPopover } from "./ComposerModelPopover";
import { stopTurn } from "./stopTurn";
import {
  consumePushFocusMsg,
  onPushTarget,
  setActivePushChannel,
} from "@/lib/push";
import { useChatRealtime, type PresenceFocus } from "./hooks/useChatRealtime";
import { WorkbenchDrawer } from "./workbench/WorkbenchDrawer";
import { ViewBoardDrawer } from "./workbench/ViewBoardDrawer";
import { LaneBoundsContext } from "@/hooks/laneBounds";
import { SharedLayoutContext } from "@/hooks/sharedLayout";
import { useIsMobile } from "@/hooks/useIsMobile";
import { SPAWN_KINDS, type SpawnKind } from "@/features/chat/workbench/laneSnap";
import {
  parseLocalWorkspacePreference,
  workspacePreferenceKey,
} from "./workbench/panelWorkspaceLayout";
import { panelsFor } from "@/features/chat/panels/registry";
import { useChannelProfile } from "@/hooks/useChannelProfile";
import { ErrorDialog } from "@/components/ui/ErrorDialog";
import { Banner } from "@/components/ui/banner";
import { ErrorState } from "@/components/ui/error-state";
import { ChannelChrome } from "./ChannelChrome";
import { useWindowChromePlacement } from "@/features/desktop/WindowChromeContext";
import { usesMacKeyboardShortcuts } from "@/features/desktop/desktopPlatform";
import { CHANNEL_FEATURE_VOICE, hasChannelFeature } from "./channelFeatures";
import { VoiceToolbarHostProvider } from "./VoiceRoomToolbar";
// Load the workspace browser and the Activity topology editor only when opened.

const ChannelSettingsDialog = lazy(() =>
  import("./ChannelSettingsDialog").then((m) => ({
    default: m.ChannelSettingsDialog,
  })),
);
const RemoteWorkspaceDialog = lazy(() =>
  import("./RemoteWorkspaceDialog").then((m) => ({
    default: m.RemoteWorkspaceDialog,
  })),
);
const ActivityStacksWindow = lazy(() =>
  import("./workbench/panels/ActivityPanel").then((m) => ({
    default: m.ActivityStacksWindow,
  })),
);
const VoiceRoomPanel = lazy(() =>
  import("./VoiceRoomPanel").then((m) => ({ default: m.VoiceRoomPanel })),
);
import { ResolveRefContext, type RefClick } from "./workspaceLink";
import { LocatorOpenContext } from "./messageLinks";
import { ProfileCardProvider } from "./ProfileHovercard";
import { resolveRef, getWorkspaceFile } from "@/api/workspace";
import { resolveResource } from "@/api/resources";
import { parseLocator } from "./locator";
import { locateWorkspaceFile } from "./wsLocate";
import { useAuthStore } from "@/stores/authStore";
import type {
  Message,
  Channel,
} from "@/types";
import { isUnresolvedApproval, messageSessionId } from "./messageTree";
import { mergeMessages, sortMessages, upsertMessage } from "./messageCollection";
import { ChannelSelectionState } from "./ChannelSelectionState";
import { ChannelPreview } from "./ChannelPreview";
import { ChannelToolbar } from "./ChannelToolbar";
import { useChannelRoster } from "./hooks/useChannelRoster";
import { useChannelInstruments } from "./hooks/useChannelInstruments";
import { useChannelLayout } from "./hooks/useChannelLayout";
import { useChannelMessages } from "./hooks/useChannelMessages";
import { createDm } from "@/api/channels";
import type { MemberItem } from "@/types";

export { ChannelSelectionState } from "./ChannelSelectionState";

interface Props {
  channel: Channel | null;
  /** A workspace switch is waiting for its own channel snapshot. */
  channelSelectionPending?: boolean;
  /** Mobile stacked navigation: renders a back button that pops to the channel list. */
  onBack?: () => void;
  /** Desktop: whether the channel sidebar is expanded (drives the toggle icon). */
  sidebarOpen?: boolean;
  /** Desktop: collapse/expand the channel sidebar (renders a header toggle). */
  onToggleSidebar?: () => void;
}

export function ChannelView({
  channel,
  channelSelectionPending = false,
  onBack,
  sidebarOpen,
  onToggleSidebar,
}: Props) {
  const user = useAuthStore((s) => s.user);
  const patchChannel = useChatStore((s) => s.patchChannel);
  const upsertChannel = useChatStore((s) => s.upsertChannel);
  const selectChannel = useChatStore((s) => s.selectChannel);
  const channelSettingsRequestId = useChatStore((s) => s.channelSettingsRequestId);
  const consumeChannelSettingsRequest = useChatStore((s) => s.consumeChannelSettingsRequest);
  // Public channel the caller can see (as a workspace member) but hasn't joined
  // yet — everything membership-gated (history, members, realtime, composer) is
  // skipped and a join prompt renders instead. Joining patches the store, which
  // flips this off and lets the normal effects run.
  const isPreview =
    !!channel && channel.type !== "dm" && channel.is_member === false;
  const submissionRecovery = useSubmissionRecovery(!isPreview ? channel?.channel_id : undefined);
  const activeChannelRef = useRef<string | null>(channel?.channel_id ?? null);
  activeChannelRef.current = channel?.channel_id ?? null;
  const mountedRef = useRef(false);
  useEffect(() => {
    mountedRef.current = true;
    return () => { mountedRef.current = false; };
  }, []);
  const {
    mentionables,
    setMembers,
    memberById,
    voiceSpeakerNames,
    voiceTranscripts,
    setVoiceTranscripts,
    loadVoiceTranscript,
  } = useChannelRoster({ channel, preview: isPreview, activeChannelRef });
  const discussionThreadRef = useRef<Message[]>([]);
  const discussionMessageUpdatedRef = useRef<((update: Partial<Message> & { msg_id: string }) => void) | null>(null);
  const permissionResolvedRef = useRef<() => void>(() => {});
  const onPermissionResolved = useCallback(
    () => permissionResolvedRef.current(),
    [],
  );
  const {
    messages,
    setMessages,
    loading,
    loadError,
    hasMore,
    setHasMore,
    loadingMore,
    loadingRef,
    pendingCatchUpRef,
    pendingDeltas,
    catchUp,
    loadHistory,
    loadMore,
    handleMessage,
    handleStreamDelta,
    handleStreamDone,
    handleContentDataUpdated,
    handleBotTrace,
    handleDeleted,
    handleFileTranscribed,
  } = useChannelMessages({
    channel,
    preview: isPreview,
    activeChannelRef,
    patchChannel,
    onPermissionResolved,
    additionalMessagesRef: discussionThreadRef,
    additionalMessageUpdatedRef: discussionMessageUpdatedRef,
  });
  // Slash-commands advertised by the channel's bots (⑦ command palette). Flat
  // list across all bots; refreshed on channel open and on reconnect catch-up.
  const [commands, setCommands] = useState<CommandCandidate[]>([]);
  const [onlineCount, setOnlineCount] = useState(0);
  // Workspace presence: who else is viewing which bot's workspace (from the `presence`
  // frame's `focus` array). Surfaced as viewer chips in the RemoteWorkspaceDialog.
  const [workspaceFocus, setWorkspaceFocus] = useState<PresenceFocus[]>([]);
  // Composer session target: "" = Auto (mention routing → primary); else a session_id.
  const [selectedSessionId, setSelectedSessionId] = useState("");
  // The owning bot of the pinned session (null for Auto) — narrows the composer's
  // model chip to the single bot a pinned session actually targets.
  const [selectedSessionBotId, setSelectedSessionBotId] = useState<
    string | null
  >(null);
  // Bots @mentioned in the current draft (from the composer), so we can show their
  // mode/config controls inline when the caller is allowed to change them.
  const [mentionedBots, setMentionedBots] = useState<MentionCandidate[]>([]);
  // Header members dropdown (read-only list; management stays in settings).
  // Message actions: reply target, multi-select set, pending forward payload.
  const [replyTarget, setReplyTarget] = useState<ReplyTarget | null>(null);
  const replyTo = replyTarget?.message ?? null;
  const [discussionComposerRoot, setDiscussionComposerRoot] =
    useState<Message | null>(null);
  const [creatingDiscussion, setCreatingDiscussion] = useState(false);
  const [openDiscussionRequest, setOpenDiscussionRequest] = useState<{
    id: string;
    nonce: number;
  } | null>(null);
  const discussionComposerRootRef = useRef<Message | null>(null);
  const handleDiscussionComposerContextChange = useCallback(
    (root: Message | null, creating: boolean) => {
      // React invokes updaters twice in StrictMode, so setReplyTarget cannot live
      // inside one. Compare against a ref that mirrors the committed root.
      if (discussionComposerRootRef.current?.msg_id !== root?.msg_id || creating) {
        setReplyTarget(null);
      }
      discussionComposerRootRef.current = root;
      setDiscussionComposerRoot(root);
      setCreatingDiscussion(creating);
    },
    [],
  );
  const [selectedIds, setSelectedIds] = useState<ReadonlySet<string>>(
    new Set(),
  );
  const [selectMode, setSelectMode] = useState(false);
  const [forward, setForward] = useState<ForwardSource | null>(null);
  // Live draft text (from the composer) → F3 suggested context (filename detection).
  const [draftText, setDraftText] = useState("");
  const draftOwner = useRef<string | undefined>(undefined);

  // Bots in the channel, derived from the mention candidates — the switcher lists
  // each bot's sessions under it.
  const switcherBots = useMemo(
    () =>
      mentionables
        .filter((m) => m.type === "bot")
        .map((m) => ({ botId: m.id, name: m.label })),
    [mentionables],
  );

  // Channel file index (id + name) built from loaded messages' attachments — no
  // extra fetch. Powers F3 filename suggestions (draft names a file → offer it).
  // Attachments never change during streaming, but `flushDeltas` swaps the whole
  // `messages` array identity every rAF, so keying this off `messages` would rebuild
  // the nested O(messages × attachments) index on every token delta. Instead key off a
  // cheap signature of just the messages that HAVE files (id + count) — it only changes
  // when attachments actually change, keeping both the work AND the value identity stable
  // across deltas. (Cheap enough to compute inline each render.)
  let channelFilesKey = `${messages.length}`;
  for (const m of messages) {
    const n = m.files?.length ?? 0;
    if (n) channelFilesKey += `|${m.msg_id}:${n}`;
  }
  const channelFiles = useMemo(() => {
    const byId = new Map<string, { file_id: string; filename: string }>();
    for (const m of messages) {
      for (const f of m.files ?? []) {
        const name = f.original_filename?.trim();
        if (f.file_id && name && !byId.has(f.file_id)) {
          byId.set(f.file_id, { file_id: f.file_id, filename: name });
        }
      }
    }
    return Array.from(byId.values());
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [channelFilesKey]);

  // A different channel means a different session set — drop any prior target.
  // Also drop any buffered stream deltas + cancel a pending flush so a stale frame
  // can't synthesize a phantom bubble in the newly opened channel.
  useEffect(() => {
    setSelectedSessionId("");
    setSelectedSessionBotId(null);
    setMentionedBots([]);
    setCommands([]);
    setReplyTarget(null);
    setDiscussionComposerRoot(null);
    setCreatingDiscussion(false);
    setOpenDiscussionRequest(null);
    setSelectMode(false);
    setSelectedIds(new Set());
    setForward(null);
  }, [channel?.channel_id]);

  // Esc backs out of the transient message-action states (reply draft / selection).
  // Composer popups (mention/command picker, attach menu) preventDefault their own
  // Escape — skip those so one Esc doesn't also cancel the reply underneath.
  useEffect(() => {
    if (!replyTo && !selectMode) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key !== "Escape" || e.defaultPrevented) return;
      setReplyTarget(null);
      setSelectMode(false);
      setSelectedIds(new Set());
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [replyTo, selectMode]);

  // Per-bot display label, so a command can show which bot advertised it.
  const botLabels = useMemo(() => {
    const map = new Map<string, string>();
    for (const m of mentionables) if (m.type === "bot") map.set(m.id, m.label);
    return map;
  }, [mentionables]);

  // Member id → display label (users and bots), so messages missing a
  // sender_name still render a name instead of a sliced id.
  const memberNames = useMemo(() => {
    const map = new Map<string, string>();
    for (const m of mentionables) map.set(m.id, m.label);
    return map;
  }, [mentionables]);

  // Refresh the slash-command palette from `channel.commands.read`. Bot-produced
  // command names/descriptions are untrusted — they only ever render as inert
  // text in the picker. Best-effort: a failure just leaves the palette empty.
  const sendResourceReqRef = useRef<
    | ((resource: string, params: Record<string, unknown>) => Promise<unknown>)
    | null
  >(null);
  const loadCommands = useCallback(async () => {
    if (!channel || isPreview) return;
    const send = sendResourceReqRef.current;
    if (!send) return;
    try {
      const res = (await send("channel.commands.read", {
        channel_id: channel.channel_id,
      })) as {
        bots?: {
          bot_id: string;
          commands?: { name: string; description?: string | null }[];
        }[];
      };
      const flat: CommandCandidate[] = (res.bots ?? []).flatMap((b) =>
        (b.commands ?? []).map((c) => ({
          name: c.name,
          description: c.description ?? undefined,
          botId: b.bot_id,
          botLabel: botLabels.get(b.bot_id) || b.bot_id.slice(0, 8),
        })),
      );
      setCommands(flat);
    } catch {
      /* best-effort; the composer just won't offer "/" commands */
    }
  }, [channel, isPreview, botLabels]);

  // Realtime "ready" → self-heal the message stream AND refresh the palette
  // (a bot may have advertised new commands while we were away). While the
  // initial history load is still in flight, defer the catch-up until it
  // resolves — a since_seq=0 catch-up would just re-fetch the same page.
  const handleReady = useCallback(() => {
    if (loadingRef.current) pendingCatchUpRef.current = true;
    else void catchUp();
    void loadCommands();
    void loadVoiceTranscript();
    submissionRecovery.controller.reconnect();
  }, [catchUp, loadCommands, loadVoiceTranscript, loadingRef, pendingCatchUpRef, submissionRecovery.controller]);


  const {
    sendResourceReq,
    sendPresenceFocus,
    status: rtStatus,
    reconnectNow,
  } = useChatRealtime(
    // Preview (not yet a member) → don't subscribe; the gateway gates realtime
    // frames on channel membership anyway.
    !channel || isPreview ? null : channel.channel_id,
    {
      onMessage: handleMessage,
      onStreamDelta: handleStreamDelta,
      onStreamDone: handleStreamDone,
      onContentDataUpdated: handleContentDataUpdated,
      onMessageDeleted: handleDeleted,
      onBotUnavailable: (botId, placeholderMsgId) => {
        pendingDeltas.current.delete(placeholderMsgId);
        setMessages((prev) =>
          prev.filter((m) => m.msg_id !== placeholderMsgId),
        );
        const botName = memberById.get(botId)?.display_name ?? "This bot";
        toast.error(
          `${botName} is offline and couldn't receive your message.`,
          {
            id: `bot-offline-${botId}`,
          },
        );
      },
      onReady: handleReady,
      // Backend `count` already includes online bots — display as-is, never re-add botIds.
      // `focus` carries workspace presence (who's viewing which bot's workspace).
      onPresence: (_ids, count, _botIds, focus) => {
        setOnlineCount(count);
        setWorkspaceFocus(focus ?? []);
      },
      onBotTrace: handleBotTrace,
      onBoardSignal: (board, botId) => {
        // "workspace" ticks live in their own bot-scoped cell (no ViewBoard consumes
        // a plain workspace count); everything else feeds the per-board counters.
        if (board === "workspace")
          setWorkspaceTick((prev) => ({
            seq: (prev?.seq ?? 0) + 1,
            botId: botId ?? null,
          }));
        else setBoardTick((t) => ({ ...t, [board]: (t[board] ?? 0) + 1 }));
      },
      // Live-watch: an agent touched files on its machine. Stash the bot-scoped signal
      // (bumping `seq` so repeat signals for the same paths still re-trigger); the open
      // workspace dialog filters by its own `botId` and refetches. See RemoteWorkspaceDialog.
      onWorkspaceSignal: (sig) =>
        setWorkspaceSignal((prev) => ({
          botId: sig.bot_id,
          root: sig.root,
          paths: sig.paths,
          seq: (prev?.seq ?? 0) + 1,
        })),
      onFileTranscribed: handleFileTranscribed,
      onVoiceTranscriptFinal: (segment) =>
        setVoiceTranscripts((previous) => {
          const existing = previous.findIndex(
            (item) => item.segment_id === segment.segment_id,
          );
          const next =
            existing === -1
              ? [...previous, segment]
              : previous.map((item, index) =>
                  index === existing ? segment : item,
                );
          return next.sort(
            (left, right) => left.channel_seq - right.channel_seq,
          );
        }),
      // A member edited their profile → patch their row in place so the hovercard
      // (which reads from `memberById`) reflects the new avatar/bio/status live.
      // Only overwrite fields the frame actually carries (undefined = unchanged).
      onMemberUpdated: (m) =>
        setMembers((prev) =>
          prev.map((row) =>
            row.member_id === m.member_id
              ? {
                  ...row,
                  ...(m.display_name !== undefined && {
                    display_name: m.display_name ?? undefined,
                  }),
                  ...(m.avatar_url !== undefined && {
                    avatar_url: m.avatar_url ?? undefined,
                  }),
                  ...(m.bio !== undefined && { bio: m.bio ?? undefined }),
                  ...(m.status_text !== undefined && {
                    status_text: m.status_text ?? undefined,
                  }),
                  ...(m.status_emoji !== undefined && {
                    status_emoji: m.status_emoji ?? undefined,
                  }),
                  ...(m.status_updated_at !== undefined && {
                    status_updated_at: m.status_updated_at ?? undefined,
                  }),
                }
              : row,
          ),
        ),
    },
  );
  // Keep a stable ref so loadCommands can reach the latest resource client
  // without re-subscribing the realtime hook.
  sendResourceReqRef.current = sendResourceReq;

  // Tier-M connection banner: a dropped socket only surfaces after a short grace
  // period (most blips heal within a retry or two), but a dead one (retry budget
  // spent) shows immediately. Clears itself the moment the socket is back.
  const [showConnBanner, setShowConnBanner] = useState(false);
  useEffect(() => {
    if (rtStatus === "reconnecting") {
      const t = setTimeout(() => setShowConnBanner(true), 1500);
      return () => clearTimeout(t);
    }
    setShowConnBanner(rtStatus === "offline");
  }, [rtStatus]);

  // If the realtime connection drops mid-stream, a bot bubble can be left with
  // `_streaming: true` indefinitely (no done frame arrives), which the streaming
  // fast-path renders as plain pre-wrap text. Finalize any lingering stream when we
  // go offline so it falls back to full Markdown; reconnect catch-up then reconciles
  // it with the persisted server state.
  useEffect(() => {
    if (rtStatus !== "offline") return;
    setMessages((prev) =>
      prev.some((m) => m._streaming)
        ? prev.map((m) => (m._streaming ? { ...m, _streaming: false } : m))
        : prev,
    );
  }, [rtStatus, setMessages]);

  // Re-flatten the palette when bot labels resolve after the initial fetch.
  useEffect(() => {
    void loadCommands();
  }, [loadCommands]);
  const {
    panelRequest,
    wbOpen,
    setWbOpen,
    vbOpen,
    setVbOpen,
    vbMinimal,
    setVbMinimal,
    boardTick,
    setBoardTick,
    workspaceTick,
    setWorkspaceTick,
    workspaceSignal,
    setWorkspaceSignal,
    filesOpen,
    setFilesOpen,
    settingsOpen,
    setSettingsOpen,
    wsOpen,
    setWsOpen,
    wsInit,
    setWsInit,
    composePrefill,
    setComposePrefill,
    filesFocus,
    setFilesFocus,
    setLaneEl,
    getLaneBounds,
  } = useChannelInstruments();
  useEffect(() => {
    if (!filesOpen) return;
    setWbTarget(filesFocus ? `cheers:inbox/${filesFocus}` : undefined);
    setWbOpen(true);
    setFilesOpen(false);
  }, [filesOpen, filesFocus, setFilesOpen, setWbOpen]);

  // The channel's shared window arrangement, from `.workbench.json`. Mobile renders
  // windows as full-screen sheets, so there is no geometry to share there.
  const isMobile = useIsMobile();
  const layoutChannelId = channel?.channel_id ?? "";
  const cardResources = useMemo(() => ({ principalId: user?.user_id, fs: channelFileClient(sendResourceReq, layoutChannelId) }), [sendResourceReq, layoutChannelId, user?.user_id]);
  const cardFileClient = cardResources.fs;
  const channelLayout = useChannelLayout({
    channelId: layoutChannelId,
    fileClient: cardFileClient,
    sendResourceReq,
    getLaneBounds,
    enabled: !isMobile && !!layoutChannelId && !isPreview,
    filesTick: boardTick.files,
  });
  const [activityOpen, setActivityOpen] = useState(false);
  const [annotationsOpen, setAnnotationsOpen] = useState(false);
  const setWindowOpen: Record<SpawnKind, (open: boolean) => void> = useMemo(
    () => ({
      files: setFilesOpen,
      workspace: setWsOpen,
      viewboard: setVbOpen,
      workbench: setWbOpen,
      activity: setActivityOpen,
      annotations: setAnnotationsOpen,
    }),
    [setFilesOpen, setWsOpen, setVbOpen, setWbOpen, setActivityOpen, setAnnotationsOpen]
  );
  // Track which channel's layout preferences have been restored into React state.
  const restoredLayoutChannelRef = useRef<string | null>(null);

  // Restore open windows for the current channel: preference from localStorage first,
  // falling back to shared layout from .workbench.json.
  useEffect(() => {
    if (isMobile || !layoutChannelId) return;

    let restoredOpen: Partial<Record<SpawnKind, boolean>> | undefined;
    try {
      const raw = localStorage.getItem(workspacePreferenceKey(layoutChannelId));
      if (raw) {
        const parsed = parseLocalWorkspacePreference(JSON.parse(raw));
        if (parsed?.open && Object.keys(parsed.open).length > 0) {
          restoredOpen = parsed.open;
        }
      }
    } catch {
      /* optional local preference */
    }

    if (restoredOpen) {
      if (restoredLayoutChannelRef.current !== layoutChannelId) {
        for (const kind of SPAWN_KINDS) {
          if (typeof restoredOpen[kind] === "boolean") {
            setWindowOpen[kind](restoredOpen[kind]!);
          }
        }
        restoredLayoutChannelRef.current = layoutChannelId;
      }
    } else {
      const declared = Object.entries(channelLayout.sharedOpen);
      if (declared.length > 0) {
        if (restoredLayoutChannelRef.current !== layoutChannelId) {
          for (const [kind, open] of declared) {
            setWindowOpen[kind as SpawnKind](open);
          }
          restoredLayoutChannelRef.current = layoutChannelId;
        }
      } else {
        restoredLayoutChannelRef.current = layoutChannelId;
      }
    }
  }, [layoutChannelId, isMobile, channelLayout.sharedOpen, setWindowOpen]);

  useEffect(() => {
    restoredLayoutChannelRef.current = null;
  }, [layoutChannelId]);

  // Persist the current channel's open windows by default whenever they change.
  useEffect(() => {
    if (isMobile || !layoutChannelId || restoredLayoutChannelRef.current !== layoutChannelId) return;
    try {
      const key = workspacePreferenceKey(layoutChannelId);
      const raw = localStorage.getItem(key);
      const existing = raw ? JSON.parse(raw) : {};
      const currentOpen: Record<SpawnKind, boolean> = {
        files: filesOpen,
        workspace: wsOpen,
        viewboard: vbOpen,
        workbench: wbOpen,
        activity: activityOpen,
        annotations: annotationsOpen,
      };
      localStorage.setItem(
        key,
        JSON.stringify({
          ...existing,
          open: currentOpen,
        })
      );
    } catch {
      /* optional local preference */
    }
  }, [layoutChannelId, isMobile, filesOpen, wsOpen, vbOpen, wbOpen, activityOpen, annotationsOpen]);
  useEffect(() => {
    if (!channel || channelSettingsRequestId !== channel.channel_id) return;
    setSettingsOpen(true);
    consumeChannelSettingsRequest();
  }, [channel, channelSettingsRequestId, consumeChannelSettingsRequest, setSettingsOpen]);
  permissionResolvedRef.current = () =>
    setBoardTick((ticks) => ({ ...ticks, audit: (ticks.audit ?? 0) + 1 }));

  const [wbTarget, setWbTarget] = useState<string | undefined>(undefined);
  const [refError, setRefError] = useState<string | null>(null);
  // Jump-to-message request from ViewBoard history items (activity rows, audit
  // cards). `nonce` lets a repeat click on the same row re-trigger the scroll.
  // If the target isn't in the loaded window (initial load is only the newest
  // page), page older history in — bounded — until it appears, then focus; the
  // old behavior just toasted "scroll up to load older history" at the user.
  const [focusMsg, setFocusMsg] = useState<{
    msgId: string;
    nonce: number;
    requestId?: string | null;
  } | null>(null);
  const messagesRef = useRef<Message[]>(messages);
  messagesRef.current = messages;
  const jumpBackfillRef = useRef(false);
  // × 50/page — comfortably covers the Activity board's 200-event window.
  const JUMP_BACKFILL_PAGES = 8;
  const jumpToMessage = useCallback(
    async (msgId: string, requestId?: string | null) => {
      const focus = () =>
        setFocusMsg((prev) => ({
          msgId,
          requestId: requestId ?? null,
          nonce: (prev?.nonce ?? 0) + 1,
        }));
      if (messagesRef.current.some((m) => m.msg_id === msgId)) return focus();
      if (!channel || jumpBackfillRef.current) return;
      jumpBackfillRef.current = true;
      const toastId = toast.loading("Loading older history…");
      try {
        let oldest = messagesRef.current[0];
        for (let page = 0; page < JUMP_BACKFILL_PAGES && oldest; page++) {
          const res = await listMessages(channel.channel_id, {
            before: oldest.msg_id,
            limit: 50,
          });
          if (activeChannelRef.current !== channel.channel_id) return;
          const batch = res.messages ?? res.data ?? [];
          setMessages((prev) => mergeMessages(prev, batch));
          setHasMore(res.meta?.has_more_before ?? false);
          // Focus in the same batch as setMessages: MessageList's focus effect
          // runs after the commit that renders the new rows, so the anchor exists.
          if (batch.some((m) => m.msg_id === msgId)) return focus();
          const sorted = sortMessages(batch);
          if (!sorted.length || !(res.meta?.has_more_before ?? false)) break;
          oldest = sorted[0];
        }
        toast("Couldn't find that message in this channel's history", {
          icon: "🔍",
          id: "jump-not-found",
        });
      } catch {
        toast.error("Couldn't load older messages — try again", {
          id: "load-older-failed",
        });
      } finally {
        toast.dismiss(toastId);
        jumpBackfillRef.current = false;
      }
    },
    [channel, setHasMore, setMessages],
  );
  // Web Push integration: report the open channel to the SW bridge (so a
  // notification for a channel the user is already viewing is suppressed), and
  // consume a clicked notification's target — jump straight to the card. The
  // onPushTarget subscription covers a click landing while this channel is
  // already mounted; the readiness gate covers arriving via navigation: the
  // consume must wait for THIS channel's initial history (consuming while
  // messages still holds the previous channel — or nothing — would hand
  // jumpToMessage a stale backfill cursor and burn the one-shot target).
  const channelIdForPush = channel?.channel_id;
  const pushHistoryReady = !loading && !isPreview && messages.length > 0;
  useEffect(() => {
    if (!channelIdForPush) return;
    setActivePushChannel(channelIdForPush);
    return () => setActivePushChannel(null);
  }, [channelIdForPush]);
  useEffect(() => {
    if (!channelIdForPush || !pushHistoryReady) return;
    const check = () => {
      const msgId = consumePushFocusMsg(channelIdForPush);
      if (msgId) void jumpToMessage(msgId);
    };
    check();
    return onPushTarget(check);
  }, [channelIdForPush, pushHistoryReady, jumpToMessage]);

  // "Open the ViewBoard on THIS board" request (same nonce pattern as focusMsg) —
  // the session chip's "Manage sessions…" jumps straight to the Sessions board.
  const [focusBoard, setFocusBoard] = useState<{
    id: string;
    nonce: number;
  } | null>(null);
  // Open the ViewBoard focused on one board. The nonce lets a repeat request for the
  // same board re-apply (see focusBoard). Used by the toolbar's Panels picker and by the
  // session chip below.
  const openBoard = useCallback(
    (id: string) => {
      setVbMinimal(false);
      setVbOpen(true);
      setFocusBoard((prev) => ({ id, nonce: (prev?.nonce ?? 0) + 1 }));
    },
    [setVbMinimal, setVbOpen]
  );
  const openSessionsBoard = useCallback(() => openBoard("sessions"), [openBoard]);

  // Add-context menu → open a side surface (untargeted) so the user can pick a
  // file to attach from its own panel.
  const browseWorkbench = useCallback(() => {
    setWbTarget(undefined);
    setWbOpen(true);
  }, [setWbOpen]);
  const browseWorkspace = useCallback(() => {
    setWsInit({});
    setWsOpen(true);
  }, [setWsInit, setWsOpen]);
  // A pending context chip → jump to where that resource actually lives: a
  // Workbench file (`fs.read`) opens the Workbench focused on it; a bot's
  // workspace file (`workspace.read`) opens the Remote workspace at that path.
  const jumpToContextSource = useCallback(
    (item: ContextItem) => {
      if (item.verb === "channel.artifacts.read") {
        const id = item.params.artifact_id;
        if (typeof id === "string") {
          setWbTarget(contextItemLocator(item) ?? `cheers:artifact/${id}`);
          setWbOpen(true);
        }
      } else if (item.verb === "channel.files.read") {
        const id = item.params.file_id;
        if (typeof id === "string") {
          setWbTarget(`cheers:inbox/${id}`);
          setWbOpen(true);
        }
      } else if (item.verb === "fs.read") {
        const path = item.params.path;
        if (typeof path === "string") {
          setWbTarget(path);
          setWbOpen(true);
        }
      } else if (item.verb === "workspace.read") {
        const botId = item.params.bot_id;
        const path = item.params.path;
        setWsInit({
          botId: typeof botId === "string" ? botId : undefined,
          path: typeof path === "string" ? path : undefined,
        });
        setWsOpen(true);
      }
    },
    [setWbOpen, setWsInit, setWsOpen]
  );

  // Stable handlers for the memoized drawers so a streaming re-render of ChannelView
  // doesn't hand them fresh closures (which would defeat React.memo).
  const closeViewBoard = useCallback(() => setVbOpen(false), [setVbOpen]);
  const toggleViewBoardMinimal = useCallback(
    () => setVbMinimal((m) => !m),
    [setVbMinimal],
  );
  const closeWorkbench = useCallback(() => setWbOpen(false), [setWbOpen]);

  // A pasted session link from another app (codex://threads/…) offers to
  // attach that Agent session here; a dismissed or attached link stays quiet.
  const draftSessionReference = useMemo(() => findSessionReference(draftText), [draftText]);
  const [quietSessionReference, setQuietSessionReference] = useState<string | null>(null);
  const handleSessionAttached = useCallback(
    (sessionId: string, botId: string, reference: SessionReference) => {
      setQuietSessionReference(reference.raw);
      setSelectedSessionId(sessionId);
      setSelectedSessionBotId(botId);
      // A draft that is only the link has served its purpose; anything the
      // user wrote around it stays.
      if (draftText.trim() === reference.raw) {
        setComposePrefill((previous) => ({
          kind: "clear",
          text: "",
          seq: (previous?.seq ?? 0) + 1,
        }));
      }
    },
    [draftText, setComposePrefill],
  );
  const sessionAttach = useSessionAttach({
    channelId: channel?.channel_id ?? "",
    reference: draftSessionReference,
    onAttached: handleSessionAttached,
  });

  const { policy: turnPolicy, owner: policyOwner, change: changeTurnPolicy, sent: turnSent } = useTurnPolicy(
    channel?.channel_id, submissionRecovery.confirmation?.pending.policyOwner,
  );
  const composerPinnedTargetName = selectedSessionId && selectedSessionBotId
    ? switcherBots.find((bot) => bot.botId === selectedSessionBotId)?.name ?? selectedSessionBotId
    : undefined;

  // Hoisted so the memoized MessageComposer isn't handed a fresh `toolbar` element
  // on every streaming delta render. Null when there's no channel (composer unmounted).
  const composerToolbar = useMemo(
    () =>
      channel ? (
        <>
          <SessionChip
            channelId={channel.channel_id}
            bots={switcherBots}
            value={selectedSessionId}
            onChange={(sid, botId) => {
              setSelectedSessionId(sid);
              setSelectedSessionBotId(botId ?? null);
            }}
            sendResourceReq={sendResourceReq}
            onManageSessions={openSessionsBoard}
          />
          {/* Model/mode + config for the target bot(s). A pinned session routes
              to exactly one bot (its own), so narrow to that bot and show its
              session's model; otherwise the @mentioned bots, falling back to the
              channel's bots so the controls are always reachable. */}
          <ComposerModelPopover
            channelId={channel.channel_id}
            bots={
              selectedSessionId && selectedSessionBotId
                ? [
                    {
                      botId: selectedSessionBotId,
                      name:
                        switcherBots.find(
                          (b) => b.botId === selectedSessionBotId,
                        )?.name ?? selectedSessionBotId,
                    },
                  ]
                : mentionedBots.length > 0
                  ? mentionedBots.map((m) => ({ botId: m.id, name: m.label }))
                  : switcherBots
            }
            selectedSessionId={selectedSessionId}
          />
          {(switcherBots.length > 0 || mentionedBots.length > 0 || turnPolicy.turn_profile) && (
            <ComposerTurnPolicy key={channel.channel_id} policy={turnPolicy} onChange={changeTurnPolicy} />
          )}
        </>
      ) : null,
    // sendResourceReq and openSessionsBoard are identity-stable (useCallback).
    [
      channel,
      switcherBots,
      turnPolicy,
      changeTurnPolicy,
      selectedSessionId,
      selectedSessionBotId,
      mentionedBots,
      sendResourceReq,
      openSessionsBoard,
    ],
  );

  // In-flight bot turns, for the composer's send→stop morph. The array identity
  // churns per delta flush, but the composer only receives the COUNT (changes on
  // stream start/end) and a stable callback reading the live ids from a ref — so
  // token streaming still never re-renders the memoized composer.
  const streamingIds = useMemo(
    () =>
      messages
        .filter(
          (m) =>
            m.sender_type === "bot" &&
            (m._streaming || m.is_partial) &&
            !m.is_deleted,
        )
        .map((m) => m.msg_id),
    [messages],
  );
  const streamingIdsRef = useRef(streamingIds);
  streamingIdsRef.current = streamingIds;
  const channelIdForStop = channel?.channel_id;
  const stopStreaming = useCallback(async () => {
    if (!channelIdForStop) return;
    await Promise.all(
      streamingIdsRef.current.map((id) => stopTurn(channelIdForStop, id)),
    );
  }, [channelIdForStop]);

  const [dismissedSuggestionMsgId, setDismissedSuggestionMsgId] = useState<string | null>(null);
  const [selectedSuggestionIndex, setSelectedSuggestionIndex] = useState<number>(0);
  const autoPrefilledMsgIdRef = useRef<string | null>(null);

  const activeSuggestion = useMemo(() => {
    return findActiveBotSuggestions({
      messages,
      currentUserId: user?.user_id,
      streamingIds,
    });
  }, [messages, user?.user_id, streamingIds]);

  const prevActiveMsgIdRef = useRef<string | null>(null);
  useEffect(() => {
    const currentId = activeSuggestion?.msgId ?? null;
    if (currentId !== prevActiveMsgIdRef.current) {
      prevActiveMsgIdRef.current = currentId;
      setSelectedSuggestionIndex(0);
    }
  }, [activeSuggestion?.msgId]);

  useEffect(() => {
    if (!activeSuggestion) return;
    if (dismissedSuggestionMsgId === activeSuggestion.msgId) return;
    const key = `${channel?.channel_id}:${activeSuggestion.msgId}`;
    if (autoPrefilledMsgIdRef.current === key) return;
    if (draftText.trim().length > 0) return;

    autoPrefilledMsgIdRef.current = key;
    setSelectedSuggestionIndex(0);
    const firstQ = activeSuggestion.questions[0];
    if (firstQ) {
      if (firstQ.slots.some((s) => s.kind === "mention")) setSelectedSessionId("");
      setComposePrefill((previous) => ({
        kind: "suggestion",
        text: firstQ.text,
        slots: firstQ.slots,
        seq: (previous?.seq ?? 0) + 1,
      }));
    }
  }, [
    activeSuggestion,
    dismissedSuggestionMsgId,
    draftText,
    channel?.channel_id,
    setComposePrefill,
    setSelectedSessionId,
  ]);

  const handleSelectSuggestion = useCallback(
    (question: SuggestedQuestion, index: number) => {
      setSelectedSuggestionIndex(index);
      if (question.slots.some((s) => s.kind === "mention")) setSelectedSessionId("");
      setComposePrefill((previous) => ({
        kind: "suggestion",
        text: question.text,
        slots: question.slots,
        seq: (previous?.seq ?? 0) + 1,
      }));
    },
    [setComposePrefill, setSelectedSessionId]
  );

  const handleDismissSuggestion = useCallback(
    (msgId: string, questions: SuggestedQuestion[]) => {
      setDismissedSuggestionMsgId(msgId);
      if (questions.some((q) => q.text.trim() === draftText.trim())) {
        setComposePrefill((previous) => ({
          kind: "clear",
          text: "",
          seq: (previous?.seq ?? 0) + 1,
        }));
      }
    },
    [draftText, setComposePrefill]
  );

  // Resolve a clicked file reference by PROVENANCE and TAKE THE USER TO where it
  // lives — the channel files view (inbox), the workbench File panel (desk), or the
  // workspace browser — instead of a silent download. Never assumes the bot followed
  // a convention; degrades to a clear error popup (not a 404) when it resolves to nothing.
  const resolveAndOpenRef = useCallback(
    async ({ senderBotId, ref, files }: RefClick) => {
      if (!channel) return;
      const base = ref.split("/").pop() || ref;
      const senderBotLabel =
        botLabels.get(senderBotId) || senderBotId.slice(0, 8);
      const openInbox = (fileId: string) => {
        setWbTarget(`cheers:inbox/${fileId}`);
        setWbOpen(true);
      };
      // 1) Strongest signal: a file THIS message attached (an inbox deliverable).
      const hit = (files || []).find(
        (f) => (f.original_filename || "") === base,
      );
      if (hit) {
        openInbox(hit.file_id);
        return;
      }
      try {
        const r = await resolveRef(channel.channel_id, ref, senderBotId);
        if (r.store === "inbox" && r.file_id) {
          openInbox(r.file_id);
        } else if (r.store === "desk" && r.path) {
          setWbTarget(r.path);
          setWbOpen(true);
        } else if (r.store === "workspace" && r.bot_id && r.path) {
          // The workspace candidate is unprobed — verify the file actually exists on
          // the bot's machine before dropping the user into the browser. If it
          // doesn't, it lives nowhere we can reach → clear error, not a broken view.
          try {
            await getWorkspaceFile(channel.channel_id, r.bot_id, r.path);
            setWsInit({ botId: r.bot_id, path: r.path });
            setWsOpen(true);
          } catch (e) {
            const offline = String(e).includes("offline");
            setRefError(
              offline
                ? `Can't open "${base}": this file lives on bot "${senderBotLabel}"'s machine, but its connector is currently offline.`
                : `Couldn't find "${base}".\nIt isn't attached to this reply, on the channel Desk, or in the workspace — the bot may have only mentioned it without actually producing or sharing it.`,
            );
          }
        } else {
          setRefError(
            `Couldn't find "${base}".\nIt isn't attached to this reply, on the channel Desk, or in any reachable workspace — the bot may have mentioned this file without actually producing or sharing it.`,
          );
        }
      } catch (e) {
        setRefError(
          `Failed to open "${base}": ${e instanceof Error ? e.message : String(e)}`,
        );
      }
    },
    [
      channel,
      botLabels,
      setWbOpen,
      setWsInit,
      setWsOpen,
    ],
  );

  // Resolve a `cheers:` locator (the DETERMINISTIC cousin of resolveAndOpenRef's
  // provenance heuristic — the locator names its store explicitly) and take the user
  // there: desk → Workbench deep-link, ws → existence-probe then the workspace browser
  // at the anchored line, inbox → channel files. Pure UI routing: every read behind
  // the jump still passes the existing authz. Fed by renderer plugins via cheers:open.
  const openLocator = useCallback(
    async (uri: string) => {
      if (!channel) return;
      const loc = parseLocator(uri);
      if (!loc) {
        setRefError(`Unrecognized locator:\n${uri.slice(0, 200)}`);
        return;
      }
      if (loc.kind === "resource") {
        const sourceChannel = channel.channel_id;
        const generation = clientSessionGeneration();
        const current = () => mountedRef.current && activeChannelRef.current === sourceChannel && generation === clientSessionGeneration();
        try {
          const target=await resolveResource(uri);
          if (!current()) return;
          if(target.channel_id!==channel.channel_id) {
            sessionStorage.setItem(`cheers:resource-focus:${target.channel_id}`,uri);
            await selectChannel(target.channel_id);
          } else if(target.kind==="desk") {setWbTarget(uri);setWbOpen(true);}
          else if(target.kind==="inbox") {setFilesFocus(target.resource_id);setFilesOpen(true);}
          else if(target.kind==="msg") {void jumpToMessage(target.resource_id);}
          else {openBoard(target.kind);}
        } catch(error){if (current()) setRefError(String(error));}
        return;
      }
      if (loc.kind === "desk") {
        setWbTarget(loc.inspectableId ? uri : loc.path);
        setWbOpen(true);
        return;
      }
      if (loc.kind === "inbox" || loc.kind === "artifact") {
        setWbTarget(uri);
        setWbOpen(true);
        return;
      }
      if (loc.kind === "msg") {
        void jumpToMessage(loc.messageId);
        return;
      }
      if (loc.kind !== "ws") {
        // A channel projection names a lane board directly. `cost` is the one place the
        // URI and the board id differ: the board is "cost", the verb is channel.usage.read.
        openBoard(loc.kind);
        return;
      }
      // ws: "@handle" resolves through this channel's bot members; anything else is a bot id.
      let botId = loc.bot;
      if (botId.startsWith("@")) {
        const handle = botId.slice(1).toLowerCase();
        const hits = [...botLabels.entries()].filter(
          ([, label]) => label.toLowerCase() === handle,
        );
        if (hits.length === 1) {
          botId = hits[0][0];
        } else if (hits.length === 0 && botLabels.size === 1) {
          // Wrong/stale/invented handle, but the channel has exactly ONE bot: the map is
          // channel-local, so the intent is unambiguous — resolve to it and let the
          // existence probe below gate the jump. (Agents do invent handles; a map full
          // of them should still be navigable in the common single-bot channel.)
          botId = [...botLabels.keys()][0];
        } else {
          const known =
            [...botLabels.values()].map((l) => `@${l}`).join(", ") || "(none)";
          setRefError(
            hits.length === 0
              ? `No bot named "@${handle}" in this channel — bots here: ${known}.\nThe locator may be stale or invented; ask the bot to fix the loc fields in its map file.`
              : `More than one bot answers to "@${handle}" here — open the workspace browser and pick one.`,
          );
          return;
        }
      }
      // Probe before navigating (same reasoning as resolveAndOpenRef): landing the user
      // in a browser for a file that isn't reachable is worse than a clear error. Bot-
      // written paths carry root-basis uncertainty, so the probe is TOLERANT — exact
      // path first, then bounded root-offset corrections (see wsLocate.ts).
      try {
        const resolved = await locateWorkspaceFile(
          channel.channel_id,
          botId,
          loc.path,
        );
        if (!resolved) {
          setRefError(
            `Couldn't find "${loc.path}" in that bot's workspace — not at that path, not one level up, not under any top-level folder.\nThe file may have moved or been renamed; ask the bot to refresh the loc fields in its map file.`,
          );
          return;
        }
        // A directory loc opens the folder view (the dialog's deep-link already falls
        // back to listing); a line anchor only makes sense on a file.
        setWsInit({
          botId,
          path: resolved.path,
          line: resolved.kind === "file" ? loc.line : undefined,
        });
        setWsOpen(true);
      } catch (e) {
        const offline = String(e).includes("offline");
        setRefError(
          offline
            ? `Can't open "${loc.path}": that bot's connector is currently offline.`
            : `Couldn't open "${loc.path}" in that workspace: ${e instanceof Error ? e.message : String(e)}`,
        );
      }
    },
    [
      channel,
      botLabels,
      selectChannel,
      jumpToMessage,
      setFilesFocus,
      setFilesOpen,
      setWbTarget,
      openBoard,
      setWbOpen,
      setWsInit,
      setWsOpen,
    ],
  );

  useEffect(()=>{
    if(!channel)return;
    const key=`cheers:resource-focus:${channel.channel_id}`;
    const uri=sessionStorage.getItem(key);
    if(uri){sessionStorage.removeItem(key);void openLocator(uri);}
  },[channel,openLocator]);

  // A renderer plugin suggested a message (cheers:compose). Prefill only — the human
  // reviews, edits, and presses send; that keystroke is what makes it a channel action.
  const composeMessage = useCallback((text: string) => {
    setComposePrefill((p) => ({
      kind: "text",
      text,
      seq: (p?.seq ?? 0) + 1,
    }));
  }, [setComposePrefill]);
  const requestInteraction = useCallback(async (event: Parameters<typeof sendResourceInteraction>[1]) => {
    if (!channel) return Promise.reject(new Error("The source channel is unavailable."));
    const source=parseLocator(event.sourceUri);
    const sourceChannel=source?.kind==="resource"?(await resolveResource(event.sourceUri)).channel_id:channel.channel_id;
    return sendResourceInteraction(sourceChannel, event);
  }, [channel]);

  const appliedSubmissions = useRef(new Set<string>());
  const submittedContext = useRef(new Map<string, ReturnType<typeof useContextPickStore.getState>["byChannel"][string]>());
  useEffect(() => {
    const result = submissionRecovery.confirmation;
    if (!result || result.pending.scope.channel !== channel?.channel_id) return;
    const key = `${scopeKey(result.pending.scope)}:${result.pending.id}`;
    if (appliedSubmissions.current.has(key)) return;
    appliedSubmissions.current.add(key);
    setMessages((current) => upsertMessage(current, result.message));
    acknowledgeSubmissionContext(result.pending, submittedContext.current.get(result.pending.scope.channel) ?? []);
    submittedContext.current.delete(result.pending.scope.channel);
    if (!result.recovered || !result.pending.textOwner || result.pending.textOwner !== draftOwner.current) return;
    const request = fromJsonString(SendMessageRequestSchema, result.pending.request);
    if (request.body.case !== "text" || request.interaction) return;
    if (replyTarget && draftText === result.pending.draft && replyTarget.message.msg_id === request.replyToMsgId
        && contentWithReplyQuote(draftText.trim(), replyTarget.quote) === request.body.value.content) setReplyTarget(null);
    if (channel.conversation_mode === "discuss" && creatingDiscussion && !request.replyToMsgId && draftText === result.pending.draft) {
      setCreatingDiscussion(false); setDiscussionComposerRoot(result.message);
      setOpenDiscussionRequest((current) => ({ id: result.message.msg_id, nonce: (current?.nonce ?? 0) + 1 }));
    }
  }, [submissionRecovery.confirmation, channel?.channel_id, channel?.conversation_mode, setMessages, draftText, replyTarget, creatingDiscussion]);

  const handleSend = useCallback(
    async (
      content: string,
      mentionIds: string[],
      fileIds: string[],
      mentionNames: string[] = [],
      originalDraft: string,
      textOwner: string,
    ) => {
      if (!channel) return;
      // Attached resource context (docs/design/RESOURCE_CONTEXT.md): read the
      // channel's pending picks and ship them as a bundle, then clear on success.
      const pending =
        useContextPickStore.getState().byChannel[channel.channel_id] ?? [];
      submittedContext.current.set(channel.channel_id, pending);
      const bundle = toBundle(pending, channel.channel_id);
      const sendParams: NonNullable<Message["_sendParams"]> = {
        ...turnPolicy,
        content: contentWithReplyQuote(content, replyTarget?.quote),
        ...(mentionIds.length ? { mention_ids: mentionIds } : {}),
        ...(mentionNames.length ? { mention_names: mentionNames } : {}),
        ...(fileIds.length ? { file_ids: fileIds } : {}),
        ...(selectedSessionId ? { session_id: selectedSessionId } : {}),
        ...(replyTo
          ? { reply_to_msg_id: replyTo.msg_id }
          : channel.conversation_mode === "discuss" &&
              !creatingDiscussion &&
              discussionComposerRoot
            ? { reply_to_msg_id: discussionComposerRoot.msg_id }
            : {}),
        ...(bundle ? { context_bundle: bundle } : {}),
      };
      const sendGeneration = clientSessionGeneration();
      try {
        const { content: body, ...opts } = sendParams;
        const { message: sent, pending: committed } = await submitComposer(
          channel.channel_id, body, opts, originalDraft, { textOwner, policyOwner },
        );
        if (sendGeneration !== clientSessionGeneration()) return;
        turnSent(committed.policyOwner);
        const currentPicks = useContextPickStore.getState();
        for (const item of pending) if (currentPicks.byChannel[channel.channel_id]?.includes(item)) currentPicks.remove(channel.channel_id, item.id);
        if (activeChannelRef.current !== channel.channel_id || committed.textOwner !== draftOwner.current) return committed;
        if (
          channel.conversation_mode === "discuss" &&
          creatingDiscussion
        ) {
          setOpenDiscussionRequest((current) => ({
            id: sent.msg_id,
            nonce: (current?.nonce ?? 0) + 1,
          }));
          setCreatingDiscussion(false);
          setDiscussionComposerRoot(sent);
        }
        setReplyTarget((current) => current === replyTarget ? null : current);
        return committed;
      } catch (error) {
        // Preserve the draft; the shared outbox retains the original request and refusal.
        toast.error(error instanceof Error ? error.message : "Couldn't send message");
        throw error;
      }
    },
    [
      channel,
      selectedSessionId,
      turnPolicy,
      policyOwner,
      turnSent,
      replyTo,
      replyTarget,
      creatingDiscussion,
      discussionComposerRoot,
    ],
  );

  // Retry a failed send: flip the placeholder to "sending", replay the original
  // arguments verbatim, then drop the placeholder on success (the confirmed row
  // is upserted from the response, and the WS echo dedups by msg_id).
  const retryMessage = useCallback(
    async (failed: Message) => {
      if (!channel || !failed._sendParams) return;
      const { content, ...opts } = failed._sendParams;
      setMessages((prev) =>
        prev.map((m) =>
          m.msg_id === failed.msg_id ? { ...m, _status: "sending" } : m,
        ),
      );
      try {
        const sent = await sendMessage(channel.channel_id, content, opts);
        setMessages((prev) =>
          upsertMessage(
            prev.filter((m) => m.msg_id !== failed.msg_id),
            sent,
          ),
        );
      } catch {
        setMessages((prev) =>
          prev.map((m) =>
            m.msg_id === failed.msg_id ? { ...m, _status: "failed" } : m,
          ),
        );
        toast.error("Still couldn't send — check your connection");
      }
    },
    [channel, setMessages],
  );

  // ── Message actions: reply / copy / forward / multi-select ────────────────
  const displayName = useCallback(
    (m: Message) =>
      m.sender_name ||
      memberNames.get(m.sender_id) ||
      m.sender_id?.slice(0, 8) ||
      (m.sender_type === "bot" ? "Bot" : "Unknown"),
    [memberNames],
  );

  const openForward = useCallback(
    (msgs: Message[]) => {
      if (!channel || !msgs.length) return;
      setForward({
        source_workspace_id: channel.workspace_id,
        source_channel_id: channel.channel_id,
        items: msgs.map(({ msg_id }) => ({ msg_id })),
      });
    },
    [channel],
  );

  /** Selected messages in channel order (selection set has no order of its own). */
  const selectedMessages = useMemo(
    () => messages.filter((m) => selectedIds.has(m.msg_id)),
    [messages, selectedIds],
  );
  const selectedMessagesRef = useRef(selectedMessages);
  selectedMessagesRef.current = selectedMessages;
  const discussionRealtimeVersion = useMemo(
    () =>
      messages.reduce(
        (version, message) =>
          Math.max(version, message.channel_seq ?? 0),
        0,
      ) * 1_000 + messages.length,
    [messages],
  );

  // Live pending ACP permission cards — feeds the ViewBoard minimal Approvals dropdown.
  const pendingPermissionMessages = useMemo(
    () =>
      messages.filter((m) => m.msg_type === "permission" && isUnresolvedApproval(m)),
    [messages],
  );

  // The reply target's context item, when the reply itself added it. The reply
  // banner stands in for that item, so backing out of the reply takes it back out.
  const replyContextRef = useRef<{ channelId: string; id: string } | null>(null);
  const releaseReplyContext = useCallback(() => {
    const added = replyContextRef.current;
    replyContextRef.current = null;
    if (added) useContextPickStore.getState().remove(added.channelId, added.id);
  }, []);
  useEffect(() => {
    if (!replyTo) releaseReplyContext();
  }, [replyTo, releaseReplyContext]);

  // Reply uses the same bottom composer as a normal send. The only difference is
  // defaults copied from the source turn: session target, @bot, and message context.
  // `reply_to_msg_id` still nests the outgoing message under the source.
  const applyReplyDefaults = useCallback(
    (m: Message) => {
      let bot: Message | null = null;
      if (m.sender_type === "bot") {
        bot = m;
      } else {
        // Prefer the latest bot child under this message (the turn being continued).
        // Discussion threads keep REST replies off the chat window — search both.
        const seen = new Set<string>();
        const pool: Message[] = [];
        for (const row of discussionThreadRef.current) {
          if (seen.has(row.msg_id)) continue;
          seen.add(row.msg_id);
          pool.push(row);
        }
        for (const row of messages) {
          if (seen.has(row.msg_id)) continue;
          seen.add(row.msg_id);
          pool.push(row);
        }
        const botKids = pool
          .filter(
            (x) =>
              x.reply_to_msg_id === m.msg_id &&
              x.sender_type === "bot" &&
              !x.is_deleted,
          )
          .sort((a, b) => (a.channel_seq ?? 0) - (b.channel_seq ?? 0));
        bot = botKids[botKids.length - 1] ?? null;
      }

      if (bot) {
        setSelectedSessionBotId(bot.sender_id);
        setSelectedSessionId(messageSessionId(bot) ?? "");
        const label =
          bot.sender_name ||
          mentionables.find((x) => x.id === bot!.sender_id)?.label;
        if (label) {
          setComposePrefill((p) => ({
            kind: "mention",
            memberId: bot!.sender_id,
            text: `@${label} `,
            seq: (p?.seq ?? 0) + 1,
          }));
        }
      }

      releaseReplyContext();
      if (channel?.channel_id) {
        const ctx = messageContextItem(m);
        const store = useContextPickStore.getState();
        const alreadyPicked = (store.byChannel[channel.channel_id] ?? []).some((item) => item.id === ctx?.id);
        if (ctx && !alreadyPicked) {
          store.add(channel.channel_id, ctx);
          replyContextRef.current = { channelId: channel.channel_id, id: ctx.id };
        }
      }
    },
    [messages, mentionables, channel?.channel_id, setComposePrefill, releaseReplyContext],
  );

  const mentionMember = useCallback(
    (memberId: string) => {
      if (memberId === user?.user_id) return;
      const candidate = mentionables.find((item) => item.id === memberId);
      if (!candidate) {
        toast.error("This member is no longer available to mention");
        return;
      }
      setComposePrefill((previous) => ({
        kind: "mention",
        memberId: candidate.id,
        text: `@${candidate.label} `,
        seq: (previous?.seq ?? 0) + 1,
      }));
    },
    [mentionables, user?.user_id, setComposePrefill],
  );
  const startDirectMessage = useCallback(async (member: MemberItem) => {
    try {
      const dm = await createDm(
        member.member_type === "bot"
          ? { target_bot_id: member.member_id }
          : { target_user_id: member.member_id },
      );
      const name = member.display_name || member.username || member.member_id.slice(0, 8);
      upsertChannel({ ...dm, peer_name: name });
      selectChannel(dm.channel_id);
    } catch (error) {
      toast.error(error instanceof Error ? error.message : "Couldn't start direct message");
    }
  }, [selectChannel, upsertChannel]);
  const copySelectedRef = useRef<() => void | Promise<void>>(() => {});
  const clearSelectionRef = useRef<() => void>(() => {});

  // Stable identity: selection state deliberately NOT captured here (it travels
  // as scalar props), so a selection toggle only re-renders the affected rows
  // instead of defeating memo(MessageItem) list-wide.
  const messageActions: MessageActionHandlers = useMemo(
    () => ({
      onReply: (m) => {
        setReplyTarget({ message: m });
        applyReplyDefaults(m);
      },
      onReplyWithQuote: (m, selectedText) => {
        setReplyTarget({ message: m, quote: selectedText.trim() });
        applyReplyDefaults(m);
      },
      onForward: (m) => openForward([m]),
      onMention: (m) => mentionMember(m.sender_id),
      onUseSuggestedQuestion: (question) => {
        if (question.slots.some((slot) => slot.kind === "mention")) setSelectedSessionId("");
        if (activeSuggestion) {
          const idx = activeSuggestion.questions.findIndex((q) => q.text === question.text);
          if (idx !== -1) setSelectedSuggestionIndex(idx);
        }
        setComposePrefill((previous) => ({
          kind: "suggestion",
          text: question.text,
          slots: question.slots,
          seq: (previous?.seq ?? 0) + 1,
        }));
      },
      onContentDataUpdated: handleContentDataUpdated,
      onSuggestionsLoaded: (msgId, questions) => {
        handleContentDataUpdated(msgId, {
          ...((messages.find((m) => m.msg_id === msgId)?.content_data as object) ?? {}),
          suggested_questions: questions,
        });
      },
      onToggleSelect: (m) => {
        setSelectMode(true);
        // Entering select mode — disarm reply so the next send can't silently
        // nest under an invisible target.
        setReplyTarget(null);
        setSelectedIds((prev) => {
          const next = new Set(prev);
          if (next.has(m.msg_id)) next.delete(m.msg_id);
          else next.add(m.msg_id);
          return next;
        });
      },
      onCopySelection: () => copySelectedRef.current(),
      onForwardSelection: () => openForward(selectedMessagesRef.current),
      onClearSelection: () => clearSelectionRef.current(),
      onRetry: retryMessage,
    }),
    [
      openForward,
      retryMessage,
      applyReplyDefaults,
      mentionMember,
      setComposePrefill,
      setSelectedSessionId,
      activeSuggestion,
      handleContentDataUpdated,
      messages,
    ],
  );

  function clearSelection() {
    setSelectMode(false);
    setSelectedIds(new Set());
  }

  async function copySelected() {
    const currentSelection = selectedMessagesRef.current;
    const text = currentSelection
      .map(
        (m) =>
          `${displayName(m)}: ${(m.content ?? "").replace(/<#file:[^>]+>/g, "").trim()}`,
      )
      .join("\n");
    try {
      await navigator.clipboard.writeText(text);
      toast.success(
        `Copied ${currentSelection.length} message${currentSelection.length > 1 ? "s" : ""}`,
      );
      clearSelection();
    } catch {
      toast.error("Clipboard unavailable");
    }
  }
  copySelectedRef.current = copySelected;
  clearSelectionRef.current = clearSelection;

  // Inline shells keep the collapse toggle in the channel surface (and float it
  // in the empty state). The desktop window frame owns the hosted toggle.
  const isMac = usesMacKeyboardShortcuts();
  const chromePlacement = useWindowChromePlacement();
  const sidebarToggle = onToggleSidebar && chromePlacement === "inline" ? (
    <UiButton variant="ghost"
      onClick={onToggleSidebar}
      title={`${sidebarOpen ? "Hide" : "Show"} sidebar (${isMac ? "⌘B" : "Ctrl+B"})`}
      aria-label={sidebarOpen ? "Hide sidebar" : "Show sidebar"}
      content="icon" controlSize="compact" className="max-md:hidden flex items-center justify-center rounded-sm text-content-primary hover:text-content-strong hover:bg-zinc-800 shrink-0 transition-colors"
    >
      {sidebarOpen ? (
        <PanelLeftClose className="w-4 h-4" aria-hidden="true" />
      ) : (
        <PanelLeftOpen className="w-4 h-4" aria-hidden="true" />
      )}
    </UiButton>
  ) : null;

  // Boards for the toolbar's Panels picker — the same list the ViewBoard tab strip
  // renders, so a contributed board is reachable from both. Must sit ABOVE the early
  // returns below: hooks run in the same order on every render.
  // `enabled` gates the fetch until a channel is selected — the hook itself must still
  // run every render, which is why this sits above the guards rather than inside them.
  const laneChannelProfile = useChannelProfile(channelIdForPush ?? "", !!channelIdForPush);
  const laneBoards = panelsFor("lane", laneChannelProfile?.profile);
  const workspacePanels = useMemo(
    () => [
      ...(vbOpen ? [{ id: "viewboard" as const, label: "Viewboard" }] : []),
      ...(wbOpen ? [{ id: "workbench" as const, label: "Artifacts" }] : []),
      ...(wsOpen ? [{ id: "workspace" as const, label: "Workspace" }] : []),
      ...(activityOpen ? [{ id: "activity" as const, label: "Activity" }] : []),
      ...(annotationsOpen ? [{ id: "annotations" as const, label: "Annotations" }] : []),
    ],
    [vbOpen, wbOpen, wsOpen, activityOpen, annotationsOpen],
  );
  if (!channel) {
    return (
      <ChannelSelectionState
        pending={channelSelectionPending}
        sidebarToggle={sidebarToggle}
      />
    );
  }

  // Public channel the caller hasn't joined: a join prompt instead of the chat.
  // No history/members/composer — those are membership-gated server-side.
  if (isPreview) {
    return (
      <ChannelPreview channel={channel} sidebarToggle={sidebarToggle} onBack={onBack} />
    );
  }

  const anyWorkOpen = vbOpen || wbOpen || wsOpen || filesOpen || activityOpen || annotationsOpen;
  // DM channels are nameless on the wire (`channels.name` is '') — label them by
  // the other participant, same fallback chain as Sidebar/ForwardDialog/QuickPanel.
  const isDm = channel.type === "dm";
  const channelTitle = isDm
    ? channel.peer_name || channel.name || "Direct Message"
    : channel.name;
  const isVoiceChannel = hasChannelFeature(channel, CHANNEL_FEATURE_VOICE);

  // Same composer for root sends, replies and discussion threads — reply only
  // pre-fills session / @ / context (and sets reply_to on send). Esc clears nesting.
  const composerFooter = (
    <>
      <SubmissionRecoveryPanel recovery={submissionRecovery} />
      {activeSuggestion && dismissedSuggestionMsgId !== activeSuggestion.msgId && (
        <SuggestedQuestionsComposerBanner
          questions={activeSuggestion.questions}
          selectedIndex={selectedSuggestionIndex}
          onSelect={handleSelectSuggestion}
          onDismiss={() => handleDismissSuggestion(activeSuggestion.msgId, activeSuggestion.questions)}
        />
      )}
      {draftSessionReference && draftSessionReference.raw !== quietSessionReference && (
        <SessionAttachBanner
          reference={draftSessionReference}
          phase={sessionAttach.phase}
          matches={sessionAttach.matches}
          attachingBotId={sessionAttach.attachingBotId}
          error={sessionAttach.error}
          onLookUp={() => void sessionAttach.lookUp()}
          onAttach={(match) => void sessionAttach.attach(match)}
          onDismiss={() => setQuietSessionReference(draftSessionReference.raw)}
        />
      )}
      <MessageComposer
        sendDisabled={submissionRecovery.blocked}
        confirmation={submissionRecovery.confirmation}
        editRejected={submissionRecovery.editingID ? submissionRecovery.pending : undefined}
        reply={replyTarget ? {
          target: replyTarget,
          senderName: memberNames.get(replyTarget.message.sender_id),
          onCancel: () => setReplyTarget(null),
        } : undefined}
        channelId={channel.channel_id}
        channelName={channel.name}
        sessionTargetName={composerPinnedTargetName}
        mentionables={mentionables}
        commands={commands}
        toolbar={composerToolbar}
        contextBar={
          <ContextPickBar
            channelId={channel.channel_id}
            replyTo={replyTo}
            draftText={draftText}
            files={channelFiles}
            onJumpToSource={jumpToContextSource}
          />
        }
        contextAction={
          <ContextPickerButton
            channelId={channel.channel_id}
            onBrowseWorkbench={browseWorkbench}
            onBrowseWorkspace={browseWorkspace}
          />
        }
        onMentionsChange={setMentionedBots}
        onTextChange={(text, owner) => { draftOwner.current = owner; setDraftText(text); }}
        prefill={composePrefill}
        streamingCount={streamingIds.length}
        onStopStreaming={stopStreaming}
        onSend={handleSend}
      />
    </>
  );

  const channelToolbar = (
    <ChannelToolbar
      channelId={channel.channel_id}
      isDm={isDm}
      memberCount={mentionables.length}
      onlineCount={onlineCount}
      filesOpen={filesOpen}
      workspaceOpen={wsOpen}
      viewBoardOpen={vbOpen}
      workbenchOpen={wbOpen}
      activityOpen={activityOpen}
      onToggleActivity={() => setActivityOpen((open) => !open)}
      boards={laneBoards}
      onOpenBoard={openBoard}
      onManage={() => setSettingsOpen(true)}
      currentUserId={user?.user_id}
      onMentionMember={(member) => mentionMember(member.member_id)}
      onStartDm={(member) => void startDirectMessage(member)}
      onToggleFiles={() => {
        setFilesFocus(undefined);
        setFilesOpen((open) => !open);
      }}
      onToggleWorkspace={() => {
        setWsInit({});
        setWsOpen((open) => !open);
      }}
      onToggleViewBoard={() =>
        setVbOpen((open) => !open)
      }
      onToggleWorkbench={() => {
        setWbTarget(undefined);
        setWbOpen((open) => !open);
      }}
    />
  );
  return (
    <AnnotationProvider key={channel.channel_id} channelId={channel.channel_id} userId={user?.user_id} canWrite={channel.my_role !== "readonly"} canManage={channel.my_role === "owner" || channel.my_role === "admin"}
      externalHost
      open={annotationsOpen}
      onOpenChange={setAnnotationsOpen}
      onCompose={(_text, item) => {
        const target = item.target;
        const source =
          target.kind === "file"
            ? workbenchFileContextItem(target.path)
            : messageContextItem({
                msg_id: target.msg_id,
                channel_seq:
                  target.snapshot.channel_seq ??
                  messagesRef.current.find((m) => m.msg_id === target.msg_id)?.channel_seq,
              });
        const store = useContextPickStore.getState();
        if (source) store.add(channel.channel_id, source);
        store.add(channel.channel_id, {
          id: `annotation:${item.id}`,
          verb: "channel.annotations.read",
          params: {
            annotation_id: item.id,
            label: item.label,
            note: item.note,
            target: item.target,
          },
          label: item.label,
          kind: "annotation",
        });
        composeMessage(item.note);
      }}
      onReveal={async (item) => {
        if (item.target.kind === "file") {
          const anchor = item.target.anchor;
          if (anchor.kind === "uri") openLocator(anchor.uri);
          else { setWbTarget(item.target.path); setWbOpen(true); }
        } else {
          await jumpToMessage(item.target.msg_id);
        }
      }}>
    <ResourceCardProvider key={cardResources.principalId} fs={cardFileClient} channelId={channel.channel_id} filesTick={boardTick.files ?? 0}
      sendResourceReq={sendResourceReq}
      openLocator={openLocator} composeMessage={composeMessage}
      requestInteraction={channel.my_role === "readonly" ? undefined : requestInteraction}>
    <ProfileCardProvider
      members={memberById}
      currentUserId={user?.user_id}
      onMention={(member) => mentionMember(member.member_id)}
    >
      {/* Instruments share a responsive workspace with the conversation. */}
      <VoiceToolbarHostProvider>
      <div className="flex flex-col h-full">
        <PanelWorkspace
          header={() => (
            <ChannelChrome
              channelId={channel.channel_id}
              title={channelTitle}
              purpose={channel.purpose}
              isDm={isDm}
              sidebarToggle={sidebarToggle}
              onBack={onBack}
              actions={channelToolbar}
              isVoiceChannel={isVoiceChannel}
            />
          )}
          channelId={channel.channel_id}
          openPanels={workspacePanels}
          onLaneElement={setLaneEl}
          revealMessageKey={focusMsg}
          activationRequest={panelRequest}
          sharedLayout={channelLayout.workspace}
          sharedGeometryFor={channelLayout.geomFor}
          panels={(
            <LaneBoundsContext.Provider
              value={anyWorkOpen ? getLaneBounds : null}
            >
              <SharedLayoutContext.Provider value={isMobile ? null : channelLayout.geomFor}>
              {wsOpen && (
                <Suspense fallback={null}>
                  <RemoteWorkspaceDialog
                    channelId={channel.channel_id}
                    onClose={() => setWsOpen(false)}
                    initialBotId={wsInit.botId}
                    initialPath={wsInit.path}
                    initialLine={wsInit.line}
                    // Default the browse to the composer's active session ("" = Auto → no
                    // session scope → the dialog shows the bot's full allowed roots).
                    sessionId={selectedSessionId || undefined}
                    // "workspace" board tick (an agent finished a turn; carries the emitting
                    // bot) → the dialog refetches its current dir + a clean open file, but
                    // only when the tick's bot is the one being browsed.
                    workspaceTick={workspaceTick}
                    // Live-watch: the bot-scoped `workspace_signal` (agent touched a file). The
                    // dialog registers a watch while open and refetches when a signal for ITS bot
                    // arrives. See onWorkspaceSignal → workspaceSignal above.
                    workspaceSignal={workspaceSignal}
                    // Workspace presence: broadcast our own focus + render who ELSE is viewing this
                    // bot's workspace. `focus` is the parsed presence list; names resolve via the
                    // channel member map; currentUserId filters ourselves out of the chips.
                    sendPresenceFocus={sendPresenceFocus}
                    workspaceFocus={workspaceFocus}
                    currentUserId={user?.user_id}
                    memberNames={memberNames}
                  />
                </Suspense>
              )}

              <AnnotationsWindow />

              {activityOpen && (
                <Suspense fallback={null}>
                  <ActivityStacksWindow
                    open={activityOpen}
                    onClose={() => setActivityOpen(false)}
                    channelId={channel.channel_id}
                    sendResourceReq={sendResourceReq}
                    boardTick={boardTick}
                  />
                </Suspense>
              )}

              <ViewBoardDrawer
                open={vbOpen}
                onClose={closeViewBoard}
                channelId={channel.channel_id}
                sendResourceReq={sendResourceReq}
                selectedSessionId={selectedSessionId}
                boardTick={boardTick}
                minimal={vbMinimal}
                onToggleMinimal={toggleViewBoardMinimal}
                onJumpToMessage={jumpToMessage}
                onSelectComposerSession={(sessionId, botId) => {
                  setSelectedSessionId(sessionId);
                  setSelectedSessionBotId(botId);
                }}
                pendingApprovals={pendingPermissionMessages}
                currentUserId={user?.user_id}
                focusBoard={focusBoard ?? undefined}
              />

              <WorkbenchDrawer
                open={wbOpen}
                onClose={closeWorkbench}
                channelId={channel.channel_id}
                sendResourceReq={sendResourceReq}
                openFilePath={wbTarget}
                fileClient={cardFileClient}
                filesTick={boardTick.files}
                onOpenLocator={openLocator}
                onCompose={composeMessage}
                onRequestInteraction={channel.my_role === "readonly" ? undefined : requestInteraction}
                sendPresenceFocus={sendPresenceFocus}
                workspaceFocus={workspaceFocus}
                currentUserId={user?.user_id}
                memberNames={memberNames}
              />

              </SharedLayoutContext.Provider>
            </LaneBoundsContext.Provider>
          )}
        >
          <ConversationViewport
            conversationMode={channel.conversation_mode ?? "chat"}
          >
              {isVoiceChannel && (
                <Suspense
                  fallback={
                    <div className="mx-4 mb-3 h-[74px] rounded-sm bg-zinc-900/50 animate-pulse" />
                  }
                >
                  <VoiceRoomPanel
                    channelId={channel.channel_id}
                    transcripts={voiceTranscripts}
                    speakerNames={voiceSpeakerNames}
                    canManage={
                      channel.can_manage === true ||
                      channel.my_role === "owner" ||
                      channel.my_role === "admin"
                    }
                    onFinalSegment={() => {
                      // Re-renders clear any in-progress interim bubbles for this segment
                      // (VoiceRoomPanel drops them from local state on the data-channel
                      // final too — this just forces the React render pass).
                      setVoiceTranscripts((prev) => [...prev]);
                    }}
                  />
                </Suspense>
              )}
              {/* Live-connection banner (tier M): the channel is readable but frozen. */}
              {showConnBanner && (
                <Banner
                  severity={rtStatus === "offline" ? "error" : "warning"}
                  icon={WifiOff}
                  className="mx-4 mt-2 shrink-0"
                  action={{ label: "Retry now", onClick: reconnectNow }}
                >
                  {rtStatus === "offline"
                    ? "Connection lost — new messages are paused."
                    : "Connection lost — reconnecting…"}
                </Banner>
              )}
              {/* Messages */}
              {channel.conversation_mode === "discuss" ? (
                <LocatorOpenContext.Provider value={openLocator}>
                <ResolveRefContext.Provider value={resolveAndOpenRef}>
                  <DiscussionView
                    channelId={channel.channel_id}
                    currentUserId={user?.user_id}
                    senderNames={memberNames}
                    actions={messageActions}
                    replyToId={replyTo && !selectMode ? replyTo.msg_id : null}
                    realtimeVersion={discussionRealtimeVersion}
                    openDiscussionId={openDiscussionRequest?.id ?? null}
                    liveMessages={messages}
                    discussionThreadRef={discussionThreadRef}
                    messageUpdatedRef={discussionMessageUpdatedRef}
                    footer={!selectMode ? composerFooter : null}
                    onComposerContextChange={handleDiscussionComposerContextChange}
                  />
                </ResolveRefContext.Provider>
                </LocatorOpenContext.Provider>
              ) : loading ? (
                <div className="flex-1 flex items-center justify-center">
                  <Loader2 className="w-5 h-5 text-content-muted animate-spin" />
                </div>
              ) : loadError ? (
                <ErrorState
                  className="flex-1"
                  title="Couldn't load messages"
                  description="Check your connection and try again."
                  action={{ label: "Retry", onClick: loadHistory }}
                />
              ) : (
                <LocatorOpenContext.Provider value={openLocator}>
                <ResolveRefContext.Provider value={resolveAndOpenRef}>
                  <MessageList
                    messages={messages}
                    currentUserId={user?.user_id}
                    channelId={channel.channel_id}
                    senderNames={memberNames}
                    hasMore={hasMore}
                    onLoadMore={loadMore}
                    loading={loadingMore}
                    actions={messageActions}
                    selectMode={selectMode}
                    selectedIds={selectedIds}
                    focusMsg={focusMsg}
                    replyToId={replyTo && !selectMode ? replyTo.msg_id : null}
                    conversationMode={channel.conversation_mode ?? "chat"}
                  />
                </ResolveRefContext.Provider>
                </LocatorOpenContext.Provider>
              )}

              {/* Multi-select toolbar — replaces the composer while selecting messages. */}
              {selectMode && (
                <div className="flex justify-center px-4 pb-4 pt-2">
                  <ButtonGroup
                    floating
                    role="toolbar"
                    label="Selected message actions"
                    controlSize="regular"
                    className="w-full max-w-3xl gap-2 rounded-sm px-3 py-2 text-compact"
                  >
                    <span className="font-medium text-content-strong">
                      {selectedIds.size} selected
                    </span>
                    <span className="hidden text-content-muted sm:inline">
                      · click messages to toggle
                    </span>
                    <div className="flex-1" />
                    <UiButton
                      action="copy"
                      content="iconText"
                      variant="secondary"
                      type="button"
                      disabled={selectedIds.size === 0}
                      onClick={() => void copySelected()}
                    >
                      <Copy className="w-3.5 h-3.5" />
                    </UiButton>
                    <UiButton
                      action="forward"
                      content="iconText"
                      variant="primary"
                      type="button"
                      disabled={selectedIds.size === 0}
                      onClick={() => openForward(selectedMessages)}
                    >
                      <Forward className="w-3.5 h-3.5" />
                    </UiButton>
                    <UiButton
                      action="cancel"
                      content="iconText"
                      variant="ghost"
                      type="button"
                      onClick={clearSelection}
                    >
                      <X className="w-3.5 h-3.5" />
                    </UiButton>
                  </ButtonGroup>
                </div>
              )}

              {/* Chat channels render the shared composer footer here; Discuss passes it as `footer`. */}
              {!selectMode && channel.conversation_mode !== "discuss" && composerFooter}
          </ConversationViewport>

        </PanelWorkspace>
        {settingsOpen && (
          <Suspense fallback={null}>
            <ChannelSettingsDialog
              channel={channel}
              onClose={() => setSettingsOpen(false)}
            />
          </Suspense>
        )}
        {forward && (
          <ForwardDialog
            source={forward}
            onClose={() => {
              setForward(null);
              clearSelection();
            }}
          />
        )}
        {refError && (
          <ErrorDialog message={refError} onClose={() => setRefError(null)} />
        )}
      </div>
      </VoiceToolbarHostProvider>
    </ProfileCardProvider>
    </ResourceCardProvider>
    </AnnotationProvider>
  );
}
