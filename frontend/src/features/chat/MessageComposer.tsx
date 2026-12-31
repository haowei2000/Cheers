import { authSessionGeneration } from "@/stores/authStore";
import { serverConfigRevision } from "@/lib/serverConfig";
import { reconcileSentDraft, reconcileSubmissionDraft } from "./submissionDraft";
import type { SubmissionConfirmation } from "@/lib/submissions/applicationSubmissions";
import { uuidV7, scopeKey, type PendingSubmission } from "@/lib/submissions/types";
import { copyDropTarget } from "@/components/ui/drop-target";
import {
  memo,
  useState,
  useRef,
  useCallback,
  useMemo,
  useEffect,
  type KeyboardEvent,
  type FormEvent,
  type ReactNode,
} from "react";
import {
  SendHorizontal,
  Paperclip,
  Upload,
  FolderOpen,
  Camera,
  Mic,
  Loader2,
  Square,
  SquareSlash,
} from "@/components/icons/actions/action-icons";
import toast from "react-hot-toast";
import { cn } from "@/lib/cn";
import { isComposing } from "@/lib/ime";
import { isTauri } from "@/lib/serverConfig";
import { clientSessionGeneration } from "@/lib/clientSession";
import {
  captureScreenshot,
  onQuickAttach,
  takePendingQuickAttach,
  releaseQuickAttach,
} from "@/lib/desktopQuick";
import { uploadFile, transcribeFile, getFileStatus } from "@/api/files";
import type { FileInfo } from "@/types";
import { ReplyComposerBanner } from "./ReplyComposerBanner";
import type { ReplyTarget } from "./replyDraft";
import { isAudioFile } from "./fileUtils";
import { CommandPalette, type CommandCandidate } from "./CommandPalette";
import { ExistingFilePicker } from "./ExistingFilePicker";
import { usePopoverDismiss, PopoverPanel } from "@/components/ui/popover";
import { appendMentionToken, createMentionContinuation, findMentionHighlightRanges, hasComposerBody, normalizeMentions, pickedMentionsInText } from "./mentionInsertion";
import { IconButton } from "@/components/ui/icon-button";
import { Button as UiButton } from "@/components/ui/button";
import { MenuOption } from "@/components/ui/menu-option";
import {
  ComposerAttachments,
  ComposerMentionPicker,
  ComposerVoiceWarning,
} from "./ComposerOverlays";
import { useComposerDictation } from "./useComposerDictation";
import {
  clearComposerDrafts,
  getComposerDraft,
  persistComposerText, restoreTextOwner,
  persistComposerMentions,
  restoreComposerMentions,
  restoreComposerText,
  stashComposerDraft,
  persistSuggestionBindings,
  restoreSuggestionBindings,
  type SuggestionBinding,
  type ComposerDraft,
} from "./composerDrafts";
import { firstUnresolvedSlot, SLOT_PATTERN, type SuggestedQuestion } from "./suggestedQuestions";
import { useContextPickStore, type ContextItem } from "./context/contextPick";
import { hasCheersDragData, readCheersDragItem } from "./context/dragUri";

export type { CommandCandidate } from "./CommandPalette";

export interface MentionCandidate {
  id: string;
  /** "group" = a group token (@all/@bots/…) sent as a mention_name, not an id. */
  type: "user" | "bot" | "group";
  label: string;
  sublabel?: string;
  /** Profile or bot avatar. Group tokens use their shared group glyph. */
  avatarUrl?: string | null;
  /** Bots: live connector presence; users have no comparable state. */
  isOnline?: boolean | null;
  /** Bots: whether the agent accepts audio prompts (unknown → false, fail-safe). */
  canReceiveAudio?: boolean;
}

export interface ComposerPrefill {
  text: string;
  seq: number;
  /** Mention requests append inline, de-duplicate the token, and focus the
   * composer. Ordinary suggested content retains the existing new-line mode. */
  kind?: "text" | "mention" | "suggestion" | "clear";
  /** Stable member identity avoids ambiguous label-prefix matching. */
  memberId?: string;
  slots?: SuggestedQuestion["slots"];
}

// Group @-mention token the server expands to real members. Its `id` IS the
// token sent in `mention_names`; the label drives the "@label" text.
const GROUP_MENTIONS: MentionCandidate[] = [
  { id: "all", type: "group", label: "all", sublabel: "Everyone in the channel" },
];

// Picker ordering: bots (primary @target) → group tokens → people.
const mentionRank = (c: MentionCandidate): number =>
  c.type === "bot" ? 0 : c.type === "group" ? 1 : 2;

/** Restored picks plus any mention a restored suggestion binding still carries. */
function withBindingMentions(picked: MentionCandidate[], bindings: SuggestionBinding[]): MentionCandidate[] {
  return [...picked, ...bindings.flatMap((b) =>
    b.mention && !picked.some((p) => p.id === b.mention?.id) ? [b.mention] : [],
  )];
}

interface Props {
  /** Reply context is displayed above the body, never inserted into the draft. */
  reply?: {
    target: ReplyTarget;
    senderName?: string;
    onCancel: () => void;
  };
  channelId?: string;
  channelName?: string;
  /** A fixed Session destination overrides @mention routing for this draft. */
  sessionTargetName?: string;
  disabled?: boolean;
  sendDisabled?: boolean;
  confirmation?: SubmissionConfirmation;
  editRejected?: PendingSubmission;
  mentionables?: MentionCandidate[];
  /** Slash-commands advertised by the channel's bots (⑦ command palette). */
  commands?: CommandCandidate[];
  /** Optional controls rendered in the card's controls row, between the attach
      button and the send button (session chip, model chip, …). */
  toolbar?: ReactNode;
  /** Context picks share the composer surface instead of floating as a separate bar. */
  contextBar?: ReactNode;
  /** Add-context picker rendered in the composer bottom action row. */
  contextAction?: ReactNode;
  /** Fires with the bots currently @mentioned in the draft (token still present),
      so the parent can surface per-bot controls contextual to the mention. */
  onMentionsChange?: (mentionedBots: MentionCandidate[]) => void;
  /** Fires with the raw draft text on change, so the parent can derive suggested
      context (F3 — e.g. a filename mentioned in the draft). */
  onTextChange?: (text: string, owner: string) => void;
  /** External PREFILL request (a renderer plugin's cheers:compose, or any host
      surface that suggests a message). Never sends: an empty draft is filled, a
      typed draft gets the text appended on a new line — user text is never lost.
      `seq` bumps per request so the same text can be prefilled again. Any `@label`
      tokens matching `mentionables` are registered as picked mentions, so the
      suggested command routes to its bot when the user presses send. */
  prefill?: ComposerPrefill | null;
  /** Bot turns currently streaming in the channel. With no message body the send
      button morphs into Stop; a typed draft always keeps Send (concurrent sends
      are legal in a channel chat). */
  streamingCount?: number;
  /** Stop every in-flight bot turn (each stop also halts its bot@bot chain). */
  onStopStreaming?: () => Promise<void> | void;
  onSend: (
    content: string,
    mentionIds: string[],
    fileIds: string[],
    mentionNames: string[],
    draftText: string,
    owner: string,
  ) => Promise<PendingSubmission | void>;
}

// The composer runs one picker at a time, opened by either "@" (mention) or "/"
// (command). `kind` says which list to filter and how a selection is inserted.
interface PickerState {
  kind: "mention" | "command";
  /** index into `text` of the active trigger char ("@" or "/") */
  at: number;
  query: string;
  index: number;
}

function MessageComposerImpl({
  reply,
  channelId,
  channelName,
  sessionTargetName,
  disabled,
  sendDisabled,
  confirmation,
  editRejected,
  mentionables = [],
  commands = [],
  toolbar,
  contextBar,
  contextAction,
  onMentionsChange,
  onTextChange,
  prefill,
  streamingCount = 0,
  onStopStreaming,
  onSend,
}: Props) {
  const [text, setTextValue] = useState(() => restoreComposerText(channelId));
  const [textOwner, setTextOwner] = useState(() => restoreTextOwner(channelId));
  const setText = useCallback((value: React.SetStateAction<string>) => {
    setTextOwner(uuidV7());
    setTextValue(value);
  }, []);
  const [sending, setSending] = useState(false);
  const [attachments, setAttachments] = useState<FileInfo[]>(
    () => getComposerDraft(channelId)?.attachments ?? []
  );
  const [suggestionBindings, setSuggestionBindings] = useState<SuggestionBinding[]>(
    () => restoreSuggestionBindings(channelId),
  );
  const [bindingChannelId, setBindingChannelId] = useState(channelId);
  const [suggestionFileOpen, setSuggestionFileOpen] = useState(false);
  const [panelSlotKey, setPanelSlotKey] = useState<string | null>(null);
  const [fileSlotKey, setFileSlotKey] = useState<string | null>(null);
  const [mentionSlotKey, setMentionSlotKey] = useState<string | null>(null);
  const addContext = useContextPickStore((s) => s.add);
  const removeContext = useContextPickStore((s) => s.remove);
  const [contextDropActive, setContextDropActive] = useState(false);
  const [uploading, setUploading] = useState(false);
  // Mentions the user has picked, keyed by id. Routing source of truth.
  const [picked, setPicked] = useState<MentionCandidate[]>(
    () => withBindingMentions(restoreComposerMentions(channelId), restoreSuggestionBindings(channelId)),
  );
  const [picker, setPicker] = useState<PickerState | null>(null);
  // Paperclip → small menu (upload vs. pick existing) + the channel-file picker dialog.
  const [attachMenuOpen, setAttachMenuOpen] = useState(false);
  const [libraryOpen, setLibraryOpen] = useState(false);
  const textareaRef = useRef<HTMLTextAreaElement>(null);
  const replyTarget = reply?.target;
  useEffect(() => {
    if (replyTarget) textareaRef.current?.focus();
  }, [replyTarget]);
  const fileInputRef = useRef<HTMLInputElement>(null);
  const adjustHeight = useCallback(() => {
    const element = textareaRef.current;
    if (!element) return;
    element.style.height = "auto";
    element.style.height = `${Math.min(element.scrollHeight, 200)}px`;
  }, []);
  const {
    dictating,
    transcribingDictation,
    startDictation,
    stopDictation,
  } = useComposerDictation({
    channelId,
    disabled,
    sending,
    uploading,
    setText,
    textareaRef,
    adjustHeight,
  });
  const stopDictationRef = useRef(stopDictation);
  stopDictationRef.current = stopDictation;

  useEffect(() => {
    window.addEventListener("cheers:session-cleared", clearComposerDrafts);
    return () => window.removeEventListener("cheers:session-cleared", clearComposerDrafts);
  }, []);

  // External prefill (see Props.prefill): fill empty / append to typed, register any
  // @label mentions so routing works, focus with the cursor at the end. NEVER sends.
  const prefillSeq = useRef(0);
  useEffect(() => {
    if (!prefill || prefill.seq === prefillSeq.current) return;
    prefillSeq.current = prefill.seq;
    const replaceRecipients = prefill.kind === "mention" && !hasComposerBody(draftRef.current.text, draftRef.current.picked.map(p => p.label));
    setText((t) => {
      if (prefill.kind === "mention") {
        const base = replaceRecipients ? "" : t;
        return appendMentionToken(base, prefill.text.replace(/^@/, "").trim());
      }
      if (prefill.kind === "suggestion") {
        return prefill.text;
      }
      if (prefill.kind === "clear") {
        return "";
      }
      return t.trim() ? `${t}\n${prefill.text}` : prefill.text;
    });
    if (prefill.kind === "suggestion" || prefill.kind === "clear") {
      setSuggestionBindings([]);
    }
    if (prefill.kind === "clear") {
      requestAnimationFrame(adjustHeight);
      return;
    }
    const mentioned =
      prefill.kind === "mention" && prefill.memberId
        ? mentionables.filter((m) => m.id === prefill.memberId)
        : mentionables.filter((m) => prefill.text.includes(`@${m.label}`));
    if (mentioned.length) {
      setPicked((prev) => {
        if (replaceRecipients) return mentioned;
        const have = new Set(prev.map((p) => p.id));
        return [...prev, ...mentioned.filter((m) => !have.has(m.id))];
      });
    }
    const el = textareaRef.current;
    if (el) {
      el.focus();
      requestAnimationFrame(() => {
        el.style.height = "auto";
        el.style.height = `${el.scrollHeight}px`;
        const slot = prefill.kind === "suggestion" ? firstUnresolvedSlot(el.value) : null;
        if (slot) el.setSelectionRange(slot.index, slot.index + slot[0].length);
        else el.setSelectionRange(el.value.length, el.value.length);
      });
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [prefill]);
  const attachRef = useRef<HTMLDivElement>(null);
  // Voice-to-deaf-bot guard state (used further below): audio attachments the
  // transcribe-then-send flow completed, and the paused-send warning.
  const [transcribedIds, setTranscribedIds] = useState<Set<string>>(
    () => getComposerDraft(channelId)?.transcribedIds ?? new Set()
  );
  const [voiceWarning, setVoiceWarning] = useState<{
    deafBots: string[];
    error?: string;
  } | null>(null);
  const [transcribing, setTranscribing] = useState(false);

  // Live snapshot of the stashable draft (read by the channel-switch effect and
  // the unmount stash below — refreshed every render, so always current).
  const draftRef = useRef<ComposerDraft>({ textOwner, text, attachments, picked, transcribedIds, suggestionBindings });
  draftRef.current = { textOwner, text, attachments, picked, transcribedIds, suggestionBindings };
  const appliedConfirmations = useRef(new Set<string>());
  const appliedEdits = useRef(new Set<string>());
  const applyDraft = useCallback((next: ComposerDraft) => {
    draftRef.current = next; setTextOwner(next.textOwner); setTextValue(next.text); setAttachments(next.attachments); setPicked(next.picked);
    setTranscribedIds(next.transcribedIds); setSuggestionBindings(next.suggestionBindings ?? []);
  }, []);
  useEffect(() => {
    if (bindingChannelId !== channelId || !confirmation || confirmation.pending.scope.channel !== channelId) return;
    const key = `${scopeKey(confirmation.pending.scope)}:${confirmation.pending.id}`;
    if (appliedConfirmations.current.has(key)) return;
    appliedConfirmations.current.add(key);
    const current = draftRef.current;
    let next = reconcileSubmissionDraft(current, confirmation.pending);
    if (next !== current && current.textOwner === confirmation.pending.textOwner) {
      const survivors = normalizeMentions(current.text.trim(), current.picked, [...GROUP_MENTIONS, ...mentionables], channelId).candidates;
      const continuation = createMentionContinuation(survivors, mentionables, Boolean(sessionTargetName));
      next = { ...next, textOwner: uuidV7(), text: continuation.text, picked: continuation.picked };
    }
    if (next !== current) applyDraft(next);
  }, [confirmation, bindingChannelId, channelId, mentionables, sessionTargetName, applyDraft]);
  useEffect(() => {
    if (!editRejected || editRejected.scope.channel !== channelId || appliedEdits.current.has(editRejected.id)) return;
    appliedEdits.current.add(editRejected.id);
    if (!draftRef.current.text) applyDraft({ ...draftRef.current, textOwner: uuidV7(), text: editRejected.draft });
  }, [editRejected, channelId, applyDraft]);
  const restoredChannelTextRef = useRef(text);
  const prevChannelRef = useRef(channelId);

  // Channel switch: stash the outgoing channel's draft, restore (or blank) the
  // incoming one, and drop all transient popup state — none of it survives a
  // room change (the parent separately resets the session target and mentions).
  useEffect(() => {
    const prev = prevChannelRef.current;
    if (prev === channelId) return;
    prevChannelRef.current = channelId;
    if (prev) stashComposerDraft(prev, draftRef.current);
    const mem = getComposerDraft(channelId);
    const incomingText = restoreComposerText(channelId);
    restoredChannelTextRef.current = incomingText;
    setTextOwner(restoreTextOwner(channelId));
    setTextValue(incomingText);
    setAttachments(mem?.attachments ?? []);
    const restoredBindings = mem?.suggestionBindings ?? restoreSuggestionBindings(channelId);
    setPicked(() => withBindingMentions(restoreComposerMentions(channelId), restoredBindings));
    setTranscribedIds(mem?.transcribedIds ?? new Set());
    setSuggestionBindings(restoredBindings);
    setBindingChannelId(channelId);
    setPicker(null);
    setAttachMenuOpen(false);
    setLibraryOpen(false);
    setVoiceWarning(null);
    stopDictationRef.current(true);
    requestAnimationFrame(adjustHeight);
  }, [channelId, adjustHeight]);

  // Unmount (e.g. mobile back-navigation unmounts ChannelView): keep the draft.
  useEffect(
    () => () => {
      const prev = prevChannelRef.current;
      if (prev) stashComposerDraft(prev, draftRef.current);
    },
    []
  );

  // Reload survival for the text (declared after the switch effect on purpose:
  // on a channel switch the restore reads sessionStorage before this rewrites it).
  useEffect(() => {
    if (!channelId || bindingChannelId !== channelId) return;
    persistComposerText(channelId, text, textOwner);
  }, [channelId, bindingChannelId, text, textOwner]);

  useEffect(() => {
    if (!channelId || bindingChannelId !== channelId) return;
    persistComposerMentions(channelId, pickedMentionsInText(text, picked));
  }, [channelId, bindingChannelId, picked, text]);

  useEffect(() => {
    if (!channelId || bindingChannelId !== channelId) return;
    persistSuggestionBindings(channelId, suggestionBindings);
  }, [channelId, bindingChannelId, suggestionBindings]);

  useEffect(() => {
    const onRemoved = (event: Event) => {
      const detail = (event as CustomEvent<{ channelId: string; id: string }>).detail;
      if (detail?.channelId === channelId) {
        setSuggestionBindings((old) => old.filter((binding) => binding.context?.id !== detail.id));
      }
    };
    window.addEventListener("cheers:context-pick-removed", onRemoved);
    return () => window.removeEventListener("cheers:context-pick-removed", onRemoved);
  }, [channelId]);

  useEffect(() => {
    if (!channelId) return;
    const restoredText = restoredChannelTextRef.current;
    for (const binding of restoreSuggestionBindings(channelId)) {
      if (binding.context && restoredText.includes(binding.insertedText)) addContext(channelId, binding.context);
    }
    // Rehydrate only when entering a channel; a deliberate chip removal stays removed.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [channelId]);

  // Bots whose "@label" token still survives in the draft — the live mention set
  // (mirrors submit()'s routing filter). Emitted up so the parent can show the
  // mentioned bot's session controls. Keyed by id so we only notify on change.
  const mentionBackdropRef = useRef<HTMLDivElement>(null);
  const mentionHighlights = useMemo(
    () => findMentionHighlightRanges(text, picked),
    [picked, text]
  );
  const hasMentionHighlights = mentionHighlights.length > 0;
  const mentionedBots = useMemo(
    () => pickedMentionsInText(text, picked).filter(p => p.type === "bot"),
    [picked, text]
  );
  const mentionKey = mentionedBots.map((b) => b.id).join(",");
  useEffect(() => {
    onMentionsChange?.(mentionedBots);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [mentionKey]);

  // Surface the draft text up for F3 suggested context (filename detection).
  useEffect(() => {
    onTextChange?.(text, textOwner);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [text, textOwner]);

  async function handleFiles(files: FileList | null) {
    if (!files || !channelId) return;
    setUploading(true);
    try {
      // Per-file try/catch so one bad upload doesn't silently drop the rest of
      // the batch, and every failure surfaces a toast (the "uploading…" chip
      // just vanishing otherwise gives no signal the attachment was lost).
      for (const file of Array.from(files)) {
        try {
          const info = await uploadFile(channelId, file);
          setAttachments((prev) => [...prev, info]);
        } catch {
          toast.error(`Couldn't upload ${file.name} — try again`);
        }
      }
    } finally {
      setUploading(false);
      if (fileInputRef.current) fileInputRef.current.value = "";
    }
  }

  // Desktop-only: upload a single File already produced natively (a screenshot,
  // or a file handed in via Finder "Open With") through the SAME channel upload
  // path as the file picker — nothing bypasses the gateway.
  async function uploadNativeFile(file: File) {
    if (!channelId) return;
    setUploading(true);
    try {
      const info = await uploadFile(channelId, file);
      setAttachments((prev) => [...prev, info]);
    } catch {
      toast.error(`Couldn't attach ${file.name} — try again`);
    } finally {
      setUploading(false);
    }
  }

  async function takeScreenshot() {
    try {
      const file = await captureScreenshot();
      if (file) await uploadNativeFile(file);
    } catch {
      toast.error("Screen capture failed");
    }
  }

  // Finder "Open With → Cheers" (or `open -a Cheers <file>`) hands a file to the
  // running app; attach it to the open channel. Desktop-only. With no channel
  // open we tell Rust to STASH incoming files (not emit into the void); once a
  // channel opens we drain the stash and take over the live stream — so a file
  // opened at cold start (or before any channel) survives.
  useEffect(() => {
    if (!isTauri()) return;
    if (!channelId) {
      void releaseQuickAttach();
      return;
    }
    let unlisten = () => {};
    let cancelled = false;
    // Drain anything stashed while no composer was listening…
    void takePendingQuickAttach().then((files) => {
      if (cancelled) return;
      for (const f of files) void uploadNativeFile(f);
    });
    // …then handle live opens for this channel.
    void onQuickAttach((file) => void uploadNativeFile(file)).then((u) =>
      cancelled ? u() : (unlisten = u)
    );
    return () => {
      cancelled = true;
      unlisten();
      void releaseQuickAttach();
    };
    // channelId is read fresh inside uploadNativeFile via closure on each event.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [channelId]);

  function removeAttachment(fileId: string) {
    setAttachments((prev) => prev.filter((a) => a.file_id !== fileId));
  }

  // Attach files already uploaded to the channel — append, deduped by file_id (submit()
  // maps attachments → file_ids, so existing files flow through unchanged, no re-upload).
  function addExisting(files: FileInfo[]) {
    setAttachments((prev) => {
      const have = new Set(prev.map((a) => a.file_id));
      return [...prev, ...files.filter((f) => !have.has(f.file_id))];
    });
  }

  function replaceSuggestionSlot(key: string, kind: "file" | "panel", replacement: string, context: ContextItem) {
    const marker = `{{${kind}:${key}}}`;
    const at = text.indexOf(marker);
    if (at < 0 || !channelId) return;
    setText(text.slice(0, at) + replacement + text.slice(at + marker.length));
    addContext(channelId, context);
    setSuggestionBindings((old) => [...old.filter((b) => b.key !== key), { key, insertedText: replacement, context }]);
    requestAnimationFrame(() => {
      textareaRef.current?.focus();
      textareaRef.current?.setSelectionRange(at + replacement.length, at + replacement.length);
      adjustHeight();
    });
  }

  function chooseSuggestionSlot(kind: "mention" | "file" | "panel", key: string) {
    const marker = `{{${kind}:${key}}}`;
    const at = text.indexOf(marker);
    if (at < 0) return;
    if (kind === "mention") {
      setMentionSlotKey(key);
      setPicker({ kind: "mention", at, query: "", index: 0 });
      requestAnimationFrame(() => {
        textareaRef.current?.focus();
        textareaRef.current?.setSelectionRange(at, at + marker.length);
      });
    } else if (kind === "file") {
      setFileSlotKey(key);
      setSuggestionFileOpen(true);
    } else {
      setPanelSlotKey(key);
    }
  }

  const unresolvedSlots = Array.from(text.matchAll(SLOT_PATTERN));
  const panelContexts: ContextItem[] = [
    { id: "plan", verb: "channel.plan.read", params: {}, label: "Plan", kind: "plan" },
    { id: "sessions", verb: "channel.sessions.read", params: {}, label: "Sessions", kind: "sessions" },
    { id: "activity", verb: "channel.activity.read", params: {}, label: "Activity", kind: "activity" },
    { id: "cost", verb: "channel.usage.read", params: {}, label: "Cost", kind: "cost" },
  ];

  // Close the attach menu on outside click / Escape.
  const closeAttachMenu = useCallback(() => setAttachMenuOpen(false), []);
  usePopoverDismiss(attachMenuOpen, closeAttachMenu, attachRef);

  // Recompute the active picker token from the text up to the caret. The picker
  // opens on whichever trigger ("@" mention or "/" command) most recently starts
  // a word before the caret; it stays open only while the token has no whitespace.
  const refreshPicker = useCallback((value: string, caret: number) => {
    const upto = value.slice(0, caret);
    const atPos = upto.lastIndexOf("@");
    const slashPos = upto.lastIndexOf("/");
    // The later trigger wins (it's the one the caret is actually inside).
    const pos = Math.max(atPos, slashPos);
    if (pos === -1) return setPicker(null);
    const kind = pos === atPos ? "mention" : "command";
    const token = upto.slice(pos + 1);
    const startsWord = pos === 0 || /\s/.test(value[pos - 1]);
    if (!startsWord || /\s/.test(token)) return setPicker(null);
    setPicker({ kind, at: pos, query: token, index: 0 });
  }, []);

  // Group tokens (@all/@bots/…) join the real members in the picker so a human
  // can group-mention the room, just like a bot does via post_message.
  const mentionPool = useMemo(
    () => [...GROUP_MENTIONS, ...mentionables],
    [mentionables]
  );
  const filteredMentions =
    picker?.kind === "mention"
      ? mentionPool
          .filter((c) => {
            const q = picker.query.toLowerCase();
            return (
              c.label.toLowerCase().includes(q) ||
              (c.sublabel?.toLowerCase().includes(q) ?? false)
            );
          })
          // bots first (primary @target), then group tokens, then people.
          .sort((a, b) => mentionRank(a) - mentionRank(b))
          .slice(0, 8)
      : [];

  // Commands from more than one bot render grouped under bot headers; the sort
  // happens HERE (not in CommandPalette) so `picker.index` and the keyboard
  // navigation stay aligned with the render order.
  const multiBotCommands = useMemo(
    () => new Set(commands.map((c) => c.botId)).size > 1,
    [commands]
  );
  const filteredCommands =
    picker?.kind === "command"
      ? (() => {
          const q = picker.query.toLowerCase();
          const hits = commands.filter(
            (c) =>
              c.name.toLowerCase().includes(q) ||
              (c.description?.toLowerCase().includes(q) ?? false)
          );
          if (multiBotCommands)
            hits.sort(
              (a, b) =>
                a.botLabel.localeCompare(b.botLabel) || a.name.localeCompare(b.name)
            );
          return hits.slice(0, 8);
        })()
      : [];

  // The active list length drives keyboard navigation regardless of which picker
  // is open.
  const activeCount =
    picker?.kind === "command" ? filteredCommands.length : filteredMentions.length;

  function selectCandidate(c: MentionCandidate) {
    if (!picker) return;
    const el = textareaRef.current;
    const caret = mentionSlotKey ? (el?.selectionEnd ?? text.length) : (el?.selectionStart ?? text.length);
    const next =
      text.slice(0, picker.at) + `@${c.label} ` + text.slice(caret);
    setText(next);
    setPicked((prev) =>
      prev.some((p) => p.id === c.id) ? prev : [...prev, c]
    );
    if (mentionSlotKey) {
      setSuggestionBindings((old) => [...old.filter((b) => b.key !== mentionSlotKey), {
        key: mentionSlotKey, insertedText: `@${c.label}`, mention: c,
      }]);
      setMentionSlotKey(null);
    }
    setPicker(null);
    requestAnimationFrame(() => {
      const newPos = picker.at + c.label.length + 2; // "@label "
      el?.focus();
      el?.setSelectionRange(newPos, newPos);
      adjustHeight();
    });
  }

  // Insert "/name " at the active "/" trigger. Commands are not routed like
  // mentions — they live inline in the message text for the bot to interpret.
  function selectCommand(c: CommandCandidate) {
    if (!picker) return;
    const el = textareaRef.current;
    const caret = el?.selectionStart ?? text.length;
    const next = text.slice(0, picker.at) + `/${c.name} ` + text.slice(caret);
    setText(next);
    setPicker(null);
    requestAnimationFrame(() => {
      const newPos = picker.at + c.name.length + 2; // "/name "
      el?.focus();
      el?.setSelectionRange(newPos, newPos);
      adjustHeight();
    });
  }

  // The "/" toolbar button: mouse/touch entry into the command picker. Inserts a
  // "/" trigger at the caret (padded to a word start — refreshPicker's rule) and
  // opens the same picker the keyboard path uses, keyboard navigation included.
  function openCommandPicker() {
    const el = textareaRef.current;
    if (!el) return;
    const caret = el.selectionStart ?? text.length;
    const before = text.slice(0, caret);
    const insert = before && !/\s$/.test(before) ? " /" : "/";
    const next = before + insert + text.slice(caret);
    const newCaret = caret + insert.length;
    setText(next);
    setPicker({ kind: "command", at: newCaret - 1, query: "", index: 0 });
    requestAnimationFrame(() => {
      el.focus();
      el.setSelectionRange(newCaret, newCaret);
      adjustHeight();
    });
  }

  // Voice-to-deaf-bot guard: audio attachments not yet transcribed, headed at a
  // bot that can't hear audio, pause the send behind an explicit choice
  // (transcribe-then-send vs send-as-is). State lives in the top block above.
  function untranscribedAudio(): FileInfo[] {
    return attachments.filter(
      (a) => isAudioFile(a) && !a.summary && !transcribedIds.has(a.file_id)
    );
  }

  // Request transcription for every pending audio attachment, poll until all
  // transcripts land (2s interval, 120s ceiling), then send. Any failure keeps
  // the warning open with the error so "Send anyway" stays available.
  async function transcribeThenSend() {
    setTranscribing(true);
    try {
      const pending = untranscribedAudio();
      await Promise.all(pending.map((a) => transcribeFile(a.file_id)));
      const deadline = Date.now() + 120_000;
      const remaining = new Set(pending.map((a) => a.file_id));
      while (remaining.size && Date.now() < deadline) {
        await new Promise((r) => setTimeout(r, 2000));
        for (const id of Array.from(remaining)) {
          const s = await getFileStatus(id);
          if (s.transcript_status === "done") remaining.delete(id);
          else if (s.last_error) throw new Error(`Transcription failed: ${s.last_error}`);
        }
      }
      if (remaining.size) throw new Error("Transcription timed out — retry later or send anyway");
      setTranscribedIds((prev) => {
        const next = new Set(prev);
        pending.forEach((a) => next.add(a.file_id));
        return next;
      });
      setVoiceWarning(null);
      setTranscribing(false);
      await submit(true);
    } catch (e) {
      setTranscribing(false);
      setVoiceWarning((prev) =>
        prev
          ? { ...prev, error: e instanceof Error ? e.message : "Transcription failed" }
          : prev
      );
    }
  }

  async function submit(skipVoiceCheck = false) {
    if (firstUnresolvedSlot(text)) return;
    const typed = text.trim();
    const fileIds = attachments.map((a) => a.file_id);
    // Backend requires non-empty content; fall back to attachment names.
    const content =
      typed ||
      (fileIds.length
        ? attachments.map((a) => a.original_filename || "file").join(", ")
        : "");
    // Normalize both dropdown-picked and uniquely matched manually typed mentions
    // into one canonical list before body checks, voice recipient checks, and submission.
    const { candidates: survivors } = normalizeMentions(typed, picked, [...GROUP_MENTIONS, ...mentionables], channelId);
    if ((!hasComposerBody(text, survivors.map(p => p.label)) && !fileIds.length) || !content || sending || uploading || disabled || sendDisabled) return;
    // Pause the send when untranscribed voice is headed at a bot that can't
    // hear it (capability persisted from the connector handshake). Audio-capable
    // bots get native audio blocks, so no warning there.
    if (!skipVoiceCheck && untranscribedAudio().length > 0) {
      const normalizedBotIds = new Set(
        survivors.filter((p) => p.type === "bot").map((p) => p.id),
      );
      const deafBots = mentionables
        .filter((b) => b.type === "bot" && normalizedBotIds.has(b.id) && b.canReceiveAudio !== true)
        .map((b) => b.label);
      if (deafBots.length > 0) {
        setVoiceWarning({ deafBots });
        return;
      }
    }
    setVoiceWarning(null);
    const ids = Array.from(
      new Set(survivors.filter((p) => p.type !== "group").map((p) => p.id))
    );
    const names = Array.from(
      new Set(survivors.filter((p) => p.type === "group").map((p) => p.id))
    );
    const sentChannelId = channelId;
    const sentSessionGeneration = clientSessionGeneration();
    const sentAuthGeneration = authSessionGeneration();
    const sentServerRevision = serverConfigRevision();
    const original = draftRef.current;
    setSending(true); setPicker(null);
    try {
      const committed = await onSend(content, ids, fileIds, names, original.text, original.textOwner);
      const sentOwner = committed ? committed.textOwner : original.textOwner;
      if (clientSessionGeneration() !== sentSessionGeneration || authSessionGeneration() !== sentAuthGeneration || serverConfigRevision() !== sentServerRevision) return;
      if (prevChannelRef.current === sentChannelId) {
        const current = draftRef.current;
        let next = reconcileSentDraft(current, sentOwner, fileIds);
        if (current.textOwner === sentOwner) {
          const continuation = createMentionContinuation(survivors, mentionables, Boolean(sessionTargetName));
          next = { ...next, textOwner: uuidV7(), text: continuation.text, picked: continuation.picked };
        }
        applyDraft(next);
      } else if (sentChannelId) {
        const current = getComposerDraft(sentChannelId);
        if (current) {
          const next = reconcileSentDraft(current, sentOwner, fileIds);
          stashComposerDraft(sentChannelId, next); persistComposerText(sentChannelId, next.text, next.textOwner);
          persistComposerMentions(sentChannelId, next.picked); persistSuggestionBindings(sentChannelId, next.suggestionBindings ?? []);
        }
      }
    } catch {
      // The exact draft remains in place. Never overwrite edits made while waiting.
    } finally {
      setSending(false);
      if (prevChannelRef.current === sentChannelId) requestAnimationFrame(adjustHeight);
    }
  }

  function handleKeyDown(e: KeyboardEvent<HTMLTextAreaElement>) {
    // Every branch below claims Enter/Arrow/Escape, all of which belong to the
    // IME candidate popup while it is up.
    if (isComposing(e)) return;
    if (e.key === "Tab" && !picker && unresolvedSlots.length) {
      const position = e.currentTarget.selectionEnd;
      const next = e.shiftKey
        ? [...unresolvedSlots].reverse().find((slot) => slot.index + slot[0].length <= e.currentTarget.selectionStart)
        : unresolvedSlots.find((slot) => slot.index > position || (slot.index === position && e.currentTarget.selectionStart === position));
      if (next) {
        e.preventDefault();
        e.currentTarget.setSelectionRange(next.index, next.index + next[0].length);
        return;
      }
    }
    if (picker && activeCount) {
      if (e.key === "ArrowDown") {
        e.preventDefault();
        setPicker({ ...picker, index: (picker.index + 1) % activeCount });
        return;
      }
      if (e.key === "ArrowUp") {
        e.preventDefault();
        setPicker({
          ...picker,
          index: (picker.index - 1 + activeCount) % activeCount,
        });
        return;
      }
      if (e.key === "Enter" || e.key === "Tab") {
        e.preventDefault();
        if (picker.kind === "command") selectCommand(filteredCommands[picker.index]);
        else selectCandidate(filteredMentions[picker.index]);
        return;
      }
      if (e.key === "Escape") {
        e.preventDefault();
        setPicker(null);
        setMentionSlotKey(null);
        return;
      }
    }
    if (e.key === "Enter" && !e.shiftKey) {
      e.preventDefault();
      void submit();
    }
  }

  function handleInput(e: FormEvent<HTMLTextAreaElement>) {
    const value = e.currentTarget.value;
    setText(value);
    for (const binding of suggestionBindings) {
      if (!value.includes(binding.insertedText) && binding.context && channelId) {
        removeContext(channelId, binding.context.id);
      }
    }
    setSuggestionBindings((old) => old.filter((binding) => value.includes(binding.insertedText)));
    refreshPicker(value, e.currentTarget.selectionStart ?? value.length);
    adjustHeight();
  }

  const canSend =
    (hasComposerBody(
      text,
      normalizeMentions(text, picked, [...GROUP_MENTIONS, ...mentionables], channelId).candidates.map(
        (p) => p.label,
      ),
    ) ||
      attachments.length > 0) &&
    unresolvedSlots.length === 0 &&
    !sending &&
    !uploading &&
    !disabled && !sendDisabled;

  // Send→stop morph: with no message body while bot turns stream, the send slot
  // becomes Stop. A typed draft always keeps Send — interrupting is never the
  // price of talking. `stopping` guards double-fire; it re-arms when a new turn
  // starts streaming after all previous ones ended.
  const [stopping, setStopping] = useState(false);
  useEffect(() => {
    if (streamingCount === 0) setStopping(false);
  }, [streamingCount]);
  const showStop =
    !canSend && !disabled && !sending && streamingCount > 0 && !!onStopStreaming;
  const stopTitle =
    streamingCount > 1 ? "Stop all responses" : "Stop response";
  async function stopStreaming() {
    if (!onStopStreaming || stopping) return;
    setStopping(true);
    try {
      await onStopStreaming();
    } finally {
      // If some turns are still streaming (cancel refused / new turn), let the
      // button be pressed again; the effect above re-arms on full stop anyway.
      setStopping(false);
    }
  }

  return (
    // Mobile: tighter gutters + safe-area bottom padding so the input clears the
    // home indicator; the dvh root + interactive-widget=resizes-content keep it
    // above the on-screen keyboard.
    <div className="relative mx-auto w-full max-w-6xl px-4 pb-4 pt-2 max-md:px-3 max-md:pb-[max(0.75rem,env(safe-area-inset-bottom))]">
      {picker?.kind === "mention" && filteredMentions.length > 0 && (
        <ComposerMentionPicker
          candidates={filteredMentions}
          activeIndex={picker.index}
          onSelect={selectCandidate}
        />
      )}

      {picker?.kind === "command" && filteredCommands.length > 0 && (
        <CommandPalette
          commands={filteredCommands}
          activeIndex={picker.index}
          onSelect={selectCommand}
          grouped={multiBotCommands}
        />
      )}

      <ComposerAttachments
        attachments={attachments}
        uploading={uploading}
        onRemove={removeAttachment}
      />

      {/* design-system-native: file-input */}
      <input
        ref={fileInputRef}
        type="file"
        aria-label="Attach files"
        multiple
        className="hidden"
        onChange={(e) => void handleFiles(e.target.files)}
      />

      {libraryOpen && channelId && (
        <ExistingFilePicker
          channelId={channelId}
          attachedIds={attachments.map((a) => a.file_id)}
          onPick={addExisting}
          onClose={() => setLibraryOpen(false)}
        />
      )}
      {suggestionFileOpen && channelId && (
        <ExistingFilePicker
          channelId={channelId}
          attachedIds={[]}
          single
          onPick={(files) => {
            const file = files[0];
            if (file && fileSlotKey) {
              replaceSuggestionSlot(fileSlotKey, "file", file.original_filename || "file", {
                id: `suggestion:file:${file.file_id}`,
                verb: "channel.files.read",
                params: { file_id: file.file_id },
                label: file.original_filename || "file",
                kind: "file",
              });
            }
            setSuggestionFileOpen(false);
            setFileSlotKey(null);
          }}
          onClose={() => { setSuggestionFileOpen(false); setFileSlotKey(null); }}
        />
      )}

      {voiceWarning && (
        <ComposerVoiceWarning
          botNames={voiceWarning.deafBots}
          error={voiceWarning.error}
          transcribing={transcribing}
          onTranscribe={() => void transcribeThenSend()}
          onSendWithoutTranscript={() => void submit(true)}
          onCancel={() => setVoiceWarning(null)}
        />
      )}

      {/* Unified composer card (DESIGN.md §2.3 borderless field): the textarea on
          top, a controls row (attach · session/model chips · commands · send)
          along the bottom. The ring is the focus state — no resting border. */}
      <div
        {...copyDropTarget(
          "Message composer",
          (data) => !disabled && Boolean(channelId) && hasCheersDragData(data),
          setContextDropActive,
          (data) => {
            if (disabled || !channelId) return false;
            const item = readCheersDragItem(data);
            if (!item) return false;
            addContext(channelId, item);
            return true;
          },
        )}
        className={cn(
          "rounded-sm bg-panel transition-colors shadow-2xs",
          disabled
            ? "opacity-60"
            : contextDropActive
              ? "bg-selected/15 ring-1 ring-inset ring-accent-400/60"
              : "focus-within:ring-1 focus-within:ring-content-strong/40"
        )}
      >
        {reply && (
          <ReplyComposerBanner
            message={reply.target.message}
            quote={reply.target.quote}
            senderName={reply.senderName}
            onCancel={() => {
              reply.onCancel();
              textareaRef.current?.focus();
            }}
          />
        )}
        {unresolvedSlots.length > 0 && (
          <div className="flex min-w-0 flex-wrap items-center gap-1 px-2 pt-2" aria-label="Fill question references">
            {unresolvedSlots.map((slot) => (
              <UiButton key={`${slot[1]}:${slot[2]}`} action="choose" content="text" variant="ghost"
                controlSize="regular" onClick={() => chooseSuggestionSlot(slot[1] as "mention" | "file" | "panel", slot[2])}
                className="text-content-primary hover:bg-control">
                Choose {slot[1]}
              </UiButton>
            ))}
            {panelSlotKey && (
              <div className="flex flex-wrap gap-1" role="group" aria-label="Choose panel context">
                {panelContexts.map((item) => (
                  <UiButton key={item.id} action="choose" content="text" variant="ghost" controlSize="regular"
                    onClick={() => { replaceSuggestionSlot(panelSlotKey, "panel", item.label, item); setPanelSlotKey(null); }}>
                    {item.label}
                  </UiButton>
                ))}
              </div>
            )}
          </div>
        )}
        {contextBar}
        <div className="relative min-h-9 w-full">
          {hasMentionHighlights && (
            <div
              ref={mentionBackdropRef}
              aria-hidden="true"
              className="pointer-events-none absolute inset-0 overflow-hidden whitespace-pre-wrap break-words px-3 pb-2 pt-2 font-reading text-comfortable leading-reading text-content-primary md:text-regular"
            >
              {(() => {
                const nodes: ReactNode[] = [];
                let cursor = 0;
                for (const range of mentionHighlights) {
                  if (range.start > cursor) {
                    nodes.push(text.slice(cursor, range.start));
                  }
                  nodes.push(
                    <mark
                      key={`${range.start}-${range.end}`}
                      className="rounded-sm bg-accent-400/20 text-accent-300"
                    >
                      {text.slice(range.start, range.end)}
                    </mark>
                  );
                  cursor = range.end;
                }
                if (cursor < text.length) {
                  nodes.push(text.slice(cursor));
                }
                if (text.endsWith("\n")) nodes.push("\u200b");
                return nodes;
              })()}
            </div>
          )}
          {/* design-system-native: composer-editor */}
          <textarea title="Press Enter to send, Shift plus Enter for a new line, at to mention, or slash for commands."
            ref={textareaRef}
            aria-label={sessionTargetName ? `Message selected session for @${sessionTargetName}; mentions ignored` : "Message"}
            rows={1}
            value={text}
            onInput={handleInput}
            onScroll={(e) => {
              if (mentionBackdropRef.current) {
                mentionBackdropRef.current.scrollTop = e.currentTarget.scrollTop;
              }
            }}
            onKeyDown={handleKeyDown}
            onClick={(e) =>
              refreshPicker(
                e.currentTarget.value,
                e.currentTarget.selectionStart ?? 0
              )
            }
            disabled={disabled}
            placeholder={
              disabled
                ? "Select a channel to start chatting"
                : sessionTargetName
                  ? "Message this session…"
                  : channelName ? `Message #${channelName}` : "Message…"
            }
            // text-comfortable (16px) below md stops iOS Safari's auto-zoom on focus.
            className={cn(
              "relative block min-h-9 max-h-[200px] w-full resize-none bg-transparent px-3 pb-2 pt-2 font-reading text-comfortable leading-reading outline-none placeholder:font-ui placeholder:text-content-primary/50 md:text-regular",
              hasMentionHighlights
                ? "text-transparent caret-content-primary selection:bg-accent-400/25"
                : "text-content-primary",
            )}
          />
        </div>

        <div className="flex min-w-0 flex-wrap items-center gap-1 px-2 pb-2">
          <IconButton
            onClick={() => (dictating ? stopDictation() : void startDictation())}
            disabled={disabled || !channelId || uploading || sending || transcribingDictation}
            controlSize="regular"
            label={dictating ? "Stop dictation" : "Start voice dictation"}
            className={cn(
 "disabled:opacity-50",
 dictating
 ? "bg-rose-500/15 text-removed-300 hover:bg-rose-500/25 animate-pulse": "text-content-primary hover:text-content-strong hover:bg-control",
 )}
            title={transcribingDictation ? "Transcribing voice input…" : dictating ? "Stop dictation" : "Start voice dictation"}
          >
            {transcribingDictation ? (
              <Loader2 className="w-4 h-4 animate-spin" />
            ) : dictating ? (
              <Square className="w-3.5 h-3.5" fill="currentColor" />
            ) : (
              <Mic className="w-4 h-4" />
            )}
          </IconButton>
          <div ref={attachRef} className="relative shrink-0">
            <IconButton
              onClick={() => setAttachMenuOpen((o) => !o)}
              disabled={disabled || !channelId}
              controlSize="regular"
              label="Attach file"
              className={cn(
 "disabled:opacity-50",
 attachMenuOpen
 ? "text-content-primary bg-control": "text-content-primary hover:text-content-strong hover:bg-control"
 )}
              title="Attach file"
            >
              <Paperclip className="w-4 h-4" />
            </IconButton>
            {attachMenuOpen && (
              <PopoverPanel className="w-48 overflow-hidden rounded-sm py-1">
                <MenuOption
                  onClick={() => {
                    setAttachMenuOpen(false);
                    fileInputRef.current?.click();
                  }}
                  controlSize="regular"
                  label="Upload file"
                  leading={<Upload className="w-3.5 h-3.5 text-content-muted" />}
                />
                <MenuOption
                  onClick={() => {
                    setAttachMenuOpen(false);
                    setLibraryOpen(true);
                  }}
                  controlSize="regular"
                  label="Channel file"
                  leading={<FolderOpen className="w-3.5 h-3.5 text-content-muted" />}
                />
                {isTauri() && (
                  <MenuOption
                    onClick={() => {
                      setAttachMenuOpen(false);
                      void takeScreenshot();
                    }}
                    controlSize="regular"
                    label="Screenshot"
                    leading={<Camera className="w-3.5 h-3.5 text-content-muted" />}
                  />
                )}
              </PopoverPanel>
            )}
          </div>

          {contextAction}

          {commands.length > 0 && (
            <IconButton
              onClick={openCommandPicker}
              disabled={disabled || sending}
              controlSize="regular"
              className="disabled:opacity-50 text-content-primary hover:text-content-strong hover:bg-control"
              label="Insert a command"
              title="Commands (/)"
            >
              <SquareSlash className="w-4 h-4" />
            </IconButton>
          )}

          {toolbar && (
            <div className="order-last flex min-w-0 flex-1 basis-full flex-wrap items-center justify-end gap-2 md:order-none md:basis-auto">
              {toolbar}
            </div>
          )}
          {!toolbar && <div className="flex-1" />}

          {showStop ? (
            <IconButton
              onClick={() => void stopStreaming()}
              disabled={stopping}
              controlSize="regular"
              className="ml-auto shrink-0 bg-control text-danger-400 hover:bg-red-950/40 hover:text-danger-300 disabled:opacity-50"
              label={stopTitle}
              title={stopTitle}
            >
              <Square className="w-3.5 h-3.5" fill="currentColor" />
            </IconButton>
          ) : (
            <IconButton
              onClick={() => void submit()}
              disabled={!canSend}
              controlSize="regular"
              label="Send message"
              className={cn(
                "ml-auto shrink-0",
                canSend
                  ? "bg-content-strong text-content-on-light hover:opacity-90 active:scale-[0.98] cursor-pointer shadow-sm"
                  : "bg-transparent text-content-primary opacity-50 cursor-not-allowed"
              )}
              title="Send message"
            >
              <SendHorizontal className="w-4 h-4" />
            </IconButton>
          )}
        </div>
      </div>

    </div>
  );
}

// Memoized: the composer holds live draft/typing state, so keeping it out of
// ChannelView's per-delta streaming re-renders preserves typing latency. All props
// are now stable (memoized toolbar, useCallback onSend/onMentionsChange).
export const MessageComposer = memo(MessageComposerImpl);
