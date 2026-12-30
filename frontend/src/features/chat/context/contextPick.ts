import { useMemo } from "react";
import { create } from "zustand";
import { formatLocator, parseLocator, type Locator } from "../locator";

// Resource-context pickup (docs/design/RESOURCE_CONTEXT.md, F1). A participant
// attaches Cheers resources (plan / file / message / activity) to a message as
// structured context. Two entry points — the composer "add context" menu and
// in-panel "attach" affordances (Viewboard / Workbench) — both push items here;
// the composer reads them, renders chips, and includes them on send.

/** One resource reference in a context bundle. `verb`/`params` name an existing
 *  resource-protocol read; the receiving agent resolves it as itself. */
export interface ContextItem {
  /** Stable id for de-dup + chip keys (e.g. `plan:<sid>`, `file:<id>`). */
  id: string;
  /** Resource verb the agent resolves (`channel.plan.read`, `channel.files.read`, …). */
  verb: string;
  /** Params for the verb (channel_id is injected at send time if absent). */
  params: Record<string, unknown>;
  /** Human label shown on the chip. */
  label: string;
  /** Category — drives the chip icon. */
  kind: "plan" | "file" | "message" | "activity" | "sessions" | "cost" | "annotation";
}

/** Render the canonical Cheers locator for references that have a lossless URI form. */
export function contextItemLocator(item: ContextItem): string | null {
  const validLocator = (locator: Locator) => {
    const uri = formatLocator(locator);
    return parseLocator(uri) ? uri : null;
  };
  if (item.verb === "channel.artifacts.read" && typeof item.params.artifact_id === "string") {
    return validLocator({ kind: "artifact", artifactId: item.params.artifact_id, inspectableId: typeof item.params.inspectable_id === "string" ? item.params.inspectable_id : undefined });
  }
  if (item.verb === "channel.stacks.get" && typeof item.params.stack_id === "string") {
    return `cheers:stack/${item.params.stack_id}`;
  }
  if(item.verb==="resource.resolve"&&typeof item.params.uri==="string")return parseLocator(item.params.uri)?item.params.uri:null;

  const path = typeof item.params.path === "string" ? item.params.path : null;
  if (item.verb === "fs.read" && path) {
    const start = typeof item.params.start_line === "number" ? item.params.start_line : undefined;
    const end = typeof item.params.end_line === "number" ? item.params.end_line : undefined;
    return validLocator({ kind: "desk", path, line: start, lineEnd: end });
  }

  if (item.verb === "workspace.read" && path && typeof item.params.bot_id === "string" && !item.params.root) {
    return validLocator({ kind: "ws", bot: item.params.bot_id, path });
  }

  if (item.verb === "channel.files.read" && typeof item.params.file_id === "string") {
    return validLocator({ kind: "inbox", fileId: item.params.file_id });
  }

  const projections: Record<string, "plan" | "sessions" | "cost" | "activity"> = {
    "channel.plan.read": "plan",
    "channel.sessions.read": "sessions",
    "channel.usage.read": "cost",
    "channel.activity.read": "activity",
  };
  const projection = projections[item.verb];
  return projection ? validLocator({ kind: projection }) : null;
}

/** Reconstruct a ContextItem from a canonical Cheers locator URI.
 *  Provides a unified conversion path from locators to context chips. */
export function locatorToContextItem(uri: string, customLabel?: string): ContextItem | null {
  const loc = parseLocator(uri);
  if (!loc) return null;
  switch (loc.kind) {
    case "artifact":
      return { id: `artifact:${loc.artifactId}${loc.inspectableId ? `#^${loc.inspectableId}` : ""}`, verb: "channel.artifacts.read",
        params: { artifact_id: loc.artifactId, ...(loc.inspectableId ? { inspectable_id: loc.inspectableId } : {}) }, label: customLabel ?? "Artifact", kind: "file" };
    case "resource": return {id:`resource:${formatLocator(loc)}`,verb:"resource.resolve",params:{uri:formatLocator(loc)},label:customLabel??`${loc.resourceKind} ${loc.resourceId}`,kind:loc.resourceKind==="desk"||loc.resourceKind==="inbox"?"file":loc.resourceKind==="msg"?"message":loc.resourceKind};

    case "desk": {
      if (loc.line !== undefined) {
        const item = rangedFileContextItem(loc.path, loc.line, loc.lineEnd ?? loc.line);
        return customLabel ? { ...item, label: customLabel } : item;
      }
      const item = workbenchFileContextItem(loc.path);
      return customLabel ? { ...item, label: customLabel } : item;
    }
    case "ws": {
      return {
        id: `ws:${loc.bot}::${loc.path}`,
        verb: "workspace.read",
        params: { bot_id: loc.bot, path: loc.path },
        label: customLabel ?? `${loc.path.split("/").pop() || loc.path} (@${loc.bot} workspace)`,
        kind: "file",
      };
    }
    case "msg": {
      return {
        id: `msg:${loc.messageId}`,
        verb: "channel.messages.by-seq",
        params: { message_id: loc.messageId },
        label: customLabel ?? `Message ${loc.messageId}`,
        kind: "message",
      };
    }
    case "inbox": {
      return {
        id: `file:${loc.fileId}`,
        verb: "channel.files.read",
        params: { file_id: loc.fileId },
        label: customLabel ?? `Attachment ${loc.fileId}`,
        kind: "file",
      };
    }
    case "plan":
      return {
        id: "projection:plan",
        verb: "channel.plan.read",
        params: {},
        label: customLabel ?? "Plan",
        kind: "plan",
      };
    case "sessions":
      return {
        id: "projection:sessions",
        verb: "channel.sessions.read",
        params: {},
        label: customLabel ?? "Sessions",
        kind: "sessions",
      };
    case "cost":
      return {
        id: "projection:cost",
        verb: "channel.usage.read",
        params: {},
        label: customLabel ?? "Cost",
        kind: "cost",
      };
    case "activity":
      return {
        id: "projection:activity",
        verb: "channel.activity.read",
        params: {},
        label: customLabel ?? "Activity",
        kind: "activity",
      };
  }
}

/** The wire shape persisted on the message / delivered to the task frame. Every
 *  item is a pure REFERENCE (verb + params) the consumer resolves under its own
 *  read permission — no inline content. (The old `preview` snapshot field is
 *  deprecated: remote-workspace files now ride as a `workspace.read` reference the
 *  receiving bot pulls live; see docs/design/RESOURCE_CONTEXT.md P3.) */
export interface ContextBundle {
  origin: "human" | "handoff";
  items: Array<{
    verb: string;
    params: Record<string, unknown>;
    label: string;
    kind: string;
  }>;
}

interface ContextPickState {
  /** Pending items per channel (the composer draft's attached context). */
  byChannel: Record<string, ContextItem[]>;
  /** Suggestions the user dismissed this session, keyed `${channelId}:${itemId}`,
   *  so a declined suggestion doesn't nag again until reload (F3). */
  dismissed: Record<string, true>;
  add: (channelId: string, item: ContextItem) => void;
  remove: (channelId: string, itemId: string) => void;
  clear: (channelId: string) => void;
  dismissSuggestion: (channelId: string, itemId: string) => void;
}

export const useContextPickStore = create<ContextPickState>((set) => ({
  byChannel: {},
  dismissed: {},
  add: (channelId, item) =>
    set((s) => {
      const cur = s.byChannel[channelId] ?? [];
      if (cur.some((i) => i.id === item.id)) return s; // de-dup by id
      return { byChannel: { ...s.byChannel, [channelId]: [...cur, item] } };
    }),
  remove: (channelId, itemId) =>
    set((s) => ({
      byChannel: {
        ...s.byChannel,
        [channelId]: (s.byChannel[channelId] ?? []).filter((i) => i.id !== itemId),
      },
    })),
  clear: (channelId) =>
    set((s) => {
      if (!s.byChannel[channelId]?.length) return s;
      const next = { ...s.byChannel };
      delete next[channelId];
      return { byChannel: next };
    }),
  dismissSuggestion: (channelId, itemId) =>
    set((s) => ({ dismissed: { ...s.dismissed, [`${channelId}:${itemId}`]: true } })),
}));

// Stable empty reference so the selector doesn't return a fresh [] each render
// (which trips zustand's getSnapshot cache → infinite re-render loop).
const EMPTY: ContextItem[] = [];

/** Read the pending items for a channel (selector-friendly). */
export function usePendingContext(channelId: string | undefined): ContextItem[] {
  return useContextPickStore((s) =>
    channelId ? s.byChannel[channelId] ?? EMPTY : EMPTY
  );
}

// Stable empty reference for the dismissed map, same rationale as EMPTY above.
const EMPTY_DISMISSED: Record<string, true> = {};

/** The minimal shape of the message the composer is replying to (F3 signal). */
export interface ReplyTargetLike {
  msg_id: string;
  channel_seq?: number;
  sender_name?: string;
}

/** A context ref for a single channel message, addressed by its seq — the wire
 *  verb is `channel.messages.by-seq` with a one-message [seq, seq] window. */
export function messageContextItem(msg: ReplyTargetLike): ContextItem | undefined {
  if (msg.channel_seq == null) return undefined; // can't address it without a seq
  const who = msg.sender_name?.trim();
  return {
    id: `msg:${msg.channel_seq}`,
    verb: "channel.messages.by-seq",
    params: { min_seq: msg.channel_seq, max_seq: msg.channel_seq },
    label: who ? `Message from ${who}` : `Message #${msg.channel_seq}`,
    kind: "message",
  };
}

/** A context ref for a channel file (the Workbench/inbox `channel.files.read`). */
export function fileContextItem(file: FileRef): ContextItem {
  return {
    id: `file:${file.file_id}`,
    verb: "channel.files.read",
    params: { file_id: file.file_id },
    label: file.filename,
    kind: "file",
  };
}

/** A context ref for a line range of a Workbench (desk) file — a picked passage.
 *  The `fs.read` verb takes `start_line`/`end_line` (1-indexed inclusive); the
 *  agent resolves just that slice on demand. */
export function rangedFileContextItem(
  path: string,
  startLine: number,
  endLine: number
): ContextItem {
  const base = path.split("/").pop() || path;
  return {
    id: `file:${path}:${startLine}-${endLine}`,
    verb: "fs.read",
    params: { path, start_line: startLine, end_line: endLine },
    label: `${base}:${startLine}-${endLine}`,
    kind: "file",
  };
}

/** A context ref for a complete Workbench file. */
export function workbenchFileContextItem(path: string): ContextItem {
  const base = path.split("/").pop() || path;
  return {
    id: `file:${path}`,
    verb: "fs.read",
    params: { path },
    label: base,
    kind: "file",
  };
}

/** Map a selected substring to its 1-indexed inclusive line range within
 *  `content`. Returns `null` when the selection is empty or not found (e.g. a
 *  selection spanning virtualized/off-screen lines the DOM didn't hand back). */
export function selectionLineRange(
  content: string,
  selected: string
): { start: number; end: number } | null {
  const text = selected.replace(/\r\n/g, "\n");
  if (!text.trim()) return null;
  const idx = content.indexOf(text);
  if (idx < 0) return null;
  const start = content.slice(0, idx).split("\n").length; // 1-indexed
  const end = start + text.split("\n").length - 1;
  return { start, end };
}

/** A channel file the draft might reference (built from loaded messages). */
export interface FileRef {
  file_id: string;
  filename: string;
}

/** Signals the composer can hand the suggester (all optional). */
export interface SuggestionSignals {
  /** The message being replied to → suggest it as context. */
  replyTo?: ReplyTargetLike | null;
  /** The live draft text → filename / "plan" keyword detection. */
  draftText?: string;
  /** Channel files (id + name) to match filenames against. */
  files?: FileRef[];
}

// Shortest filename we'll match in free text — avoids noise from 1-3 char names.
const MIN_FILENAME_MATCH = 4;
// Cap suggestions so the bar never floods.
const MAX_SUGGESTIONS = 4;
const EMPTY_FILES: FileRef[] = [];

/** Pure core of the suggester (unit-tested). Produces the ordered, de-duplicated,
 *  picked/dismissed-filtered, capped suggestion list from the raw signals. */
export function computeSuggestions(
  channelId: string | undefined,
  signals: SuggestionSignals,
  picked: ContextItem[],
  dismissed: Record<string, true>
): ContextItem[] {
  if (!channelId) return [];
  const { replyTo, draftText = "", files = EMPTY_FILES } = signals;
  const candidates: ContextItem[] = [];

  // 1) Reply target.
  if (replyTo) {
    const it = messageContextItem(replyTo);
    if (it) candidates.push(it);
  }

  const lower = draftText.toLowerCase();
  if (lower.trim()) {
    // 2) Filenames named in the draft (match loaded channel files by basename).
    for (const f of files) {
      const name = (f.filename || "").trim();
      if (name.length >= MIN_FILENAME_MATCH && lower.includes(name.toLowerCase())) {
        candidates.push(fileContextItem(f));
      }
    }
    // 3) The plan, when the draft talks about "the plan".
    if (/\bplan\b/.test(lower)) {
      candidates.push({
        id: "plan",
        verb: "channel.plan.read",
        params: {},
        label: "Plan",
        kind: "plan",
      });
    }
  }

  // De-dup by id, drop already-picked / dismissed, cap.
  const seen = new Set<string>();
  const out: ContextItem[] = [];
  for (const c of candidates) {
    if (seen.has(c.id)) continue;
    seen.add(c.id);
    if (picked.some((i) => i.id === c.id)) continue;
    if (dismissed[`${channelId}:${c.id}`]) continue;
    out.push(c);
    if (out.length >= MAX_SUGGESTIONS) break;
  }
  return out;
}

/** Suggested context for the current draft (docs/design/RESOURCE_CONTEXT.md, F3 —
 *  human, automatic pick). Surfaces one-click chips from signals the composer
 *  already has: the reply target, a filename named in the draft, and the plan
 *  when the draft talks about it. Per the hard rule these are only *suggestions*
 *  — visible, one-click to add, one-click to dismiss, NEVER auto-committed.
 *  Filters out anything already picked or dismissed this session. */
export function useContextSuggestions(
  channelId: string | undefined,
  signals: SuggestionSignals
): ContextItem[] {
  const picked = usePendingContext(channelId);
  const dismissed = useContextPickStore((s) =>
    channelId ? s.dismissed : EMPTY_DISMISSED
  );
  const { replyTo, draftText = "", files = EMPTY_FILES } = signals;
  const replySeq = replyTo?.channel_seq;
  const replyName = replyTo?.sender_name;
  return useMemo(() => {
    const out = computeSuggestions(channelId, { replyTo, draftText, files }, picked, dismissed);
    return out.length ? out : EMPTY;
    // replyTo captured via its stable fields; `files` is a memoized ref from the
    // caller so identical file sets don't rerun this.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [channelId, replySeq, replyName, draftText, files, picked, dismissed]);
}

/** Build the wire bundle from picked items, injecting channel_id into params. */
export function toBundle(
  items: ContextItem[],
  channelId: string
): ContextBundle | undefined {
  if (!items.length) return undefined;
  return {
    origin: "human",
    items: items.map((it) => ({
      verb: it.verb,
      params: { channel_id: channelId, ...it.params },
      label: it.label,
      kind: it.kind,
    })),
  };
}

/** A context ref for a file in a bot's REMOTE workspace (its live private
 *  machine). A consumer-governed REFERENCE (docs/design/RESOURCE_CONTEXT.md P3):
 *  `params` name WHOSE workspace + which file, and the receiving bot resolves it
 *  live via the `read_workspace` tool under its OWN read permission — no snapshot
 *  is captured or shipped. (Superseded the inline-snapshot pick; the gateway
 *  brokers the read and 400s if the owner bot is offline, at which point the agent
 *  can ask the owner directly via post_message — the locator names it.) */
export function workspaceContextItem(args: {
  botId: string;
  botName?: string;
  path: string;
  sessionId?: string;
  /** The canonical browse root `path` is relative to (the connector's `treeRoot`).
   *  Carried in the reference so resolution reads the SAME file the picker showed —
   *  without it the broker passes no root and the connector falls back to its default
   *  cwd / first allowed root, which can resolve a different same-named file. */
  root?: string;
}): ContextItem {
  const base = args.path.split("/").pop() || args.path;
  const who = args.botName?.trim() || args.botId;
  return {
    // Root is part of the identity — the same relative path under two roots is two
    // different files, so they must not dedup to one chip.
    id: `ws:${args.botId}:${args.root ?? ""}:${args.path}`,
    verb: "workspace.read",
    params: {
      bot_id: args.botId,
      path: args.path,
      ...(args.root ? { root: args.root } : {}),
      ...(args.sessionId ? { session_id: args.sessionId } : {}),
    },
    label: `${base} (@${who} workspace)`,
    kind: "file",
  };
}

// Context labels/IDs are private draft state; never carry them into another login.
if (typeof window !== "undefined") window.addEventListener("cheers:session-cleared", () => {
  useContextPickStore.setState({ byChannel: {}, dismissed: {} });
});
