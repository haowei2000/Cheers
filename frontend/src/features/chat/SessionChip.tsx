import { HelpLabel } from "@/components/ui/help-text";
import { ComposerToolbarButton } from "@/components/ui/composer-toolbar-button";
import { MenuOption } from "@/components/ui/menu-option";
// Composer-side session target (docs/arch/SESSION_MODEL.md) — the successor to
// the old native-<UiSelect> SessionSwitcher. A chip that shows where the next
// message goes ("Auto" = mention routing → each bot's primary session, or one
// pinned bot+session), opening a popover with every live session grouped by
// bot, plus "New session…" (grant-gated) and a jump to the Sessions board.
//
// Renders whenever the channel has a bot — even with 0–1 sessions — because the
// chip is also where sessions are DISCOVERED and created; hiding it below two
// sessions (the old rule) buried the whole concept.
//
// Data: one `channel.sessions.read` over the socket (all bots, with cwd/
// created_at for good labels), refreshed on every open; falls back to per-bot
// REST when the socket isn't up yet. There is no server push for session-set
// changes, so fetch-on-open is the freshness model.
import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import toast from "react-hot-toast";
import { Check, Layers, LayoutDashboard, Plus } from "@/components/icons/actions/action-icons";
import { DropdownIndicator } from "@/components/icons";
import { cn } from "@/lib/cn";
import {
  getSessionControls,
  listChannelBotSessions,
  type ChannelSessionInfo,
  type SessionControls,
} from "@/api/sessionControl";
import { usePopoverDismiss, PopoverPanel } from "@/components/ui/popover";
import { NavigationItem } from "@/components/ui/item";
import { IconButton } from "@/components/ui/icon-button";
import { controlIconClasses } from "@/components/ui/control-size";
import { PresenceDot } from "@/components/ui/presence-dot";
import type { SendResourceReq } from "./workbench/fsClient";
import { cwdBasename, sessionTag } from "@/features/bot-execution/sessionLabel";
import { sessionActivity } from "@/features/bot-execution/sessionActivity";
import { formatWorkspaceDisplayPath } from "@/lib/recentWorkspaces";
import { NewSessionDialog } from "./NewSessionDialog";
import { whenPointerMeans } from "@/lib/hoverIntent";
import { highlightedClasses } from "@/components/ui/selection";

export interface SwitcherBot {
  botId: string;
  name: string;
}

interface SessionEntry extends Pick<ChannelSessionInfo, "session_id" | "bot_id" | "is_primary" | "status" | "state"> {
  bot_name: string;
  cwd: string | null;
  /** created_at (socket) or last_used_at (REST fallback) — the tag's time fallback. */
  when: string | null;
}

/** One keyboard-navigable popover row (group headers are skipped by the index). */
type Item =
  | { kind: "auto" }
  | { kind: "session"; entry: SessionEntry }
  | { kind: "new" }
  | { kind: "manage" };

interface SessionChipProps {
  channelId: string;
  bots: SwitcherBot[];
  /** "" = Auto (no session_id sent; mention routing → primary sessions). */
  value: string;
  /** `botId` is the session's owning bot (omitted for Auto) — lets the composer
   *  narrow the model chip to the single bot this pinned session targets. */
  onChange: (sessionId: string, botId?: string) => void;
  sendResourceReq: SendResourceReq;
  /** Open the ViewBoard focused on the Sessions board. */
  onManageSessions: () => void;
}

// Remount before paint so late reads and grants belong only to the old channel.
export function SessionChip(props: SessionChipProps) {
  return <ChannelSessionChip key={props.channelId} {...props} />;
}

function ChannelSessionChip({
  channelId,
  bots,
  value,
  onChange,
  sendResourceReq,
  onManageSessions,
}: SessionChipProps) {
  const [open, setOpen] = useState(false);
  const [entries, setEntries] = useState<SessionEntry[]>([]);
  // True once a load actually completed (socket read, or every REST call
  // answered) — gates the stale-target reset so a failed/partial fetch can't
  // kick a valid selection back to Auto.
  const [loaded, setLoaded] = useState(false);
  const [controls, setControls] = useState<Record<string, SessionControls>>({});
  const [newOpen, setNewOpen] = useState(false);
  const [activeIndex, setActiveIndex] = useState(0);
  const rootRef = useRef<HTMLDivElement>(null);

  const close = useCallback(() => {
    setOpen(false);
    rootRef.current?.querySelector<HTMLButtonElement>("button")?.focus({ preventScroll: true });
  }, []);
  usePopoverDismiss(open, close, rootRef);

  // Bots arrive as a fresh array each render; key effects on the id set.
  const botKey = useMemo(() => bots.map((b) => b.botId).join(","), [bots]);
  const botName = useCallback(
    (botId: string, fromRead?: string | null) =>
      fromRead || bots.find((b) => b.botId === botId)?.name || botId.slice(0, 8),
    [bots]
  );

  // A create callback can outlive the chip and call the parent's onChange.
  const mounted = useRef(false);
  useLayoutEffect(() => {
    mounted.current = true;
    return () => { mounted.current = false; };
  }, []);

  const load = useCallback(async (): Promise<SessionEntry[] | null> => {
    if (bots.length === 0) {
      setEntries([]);
      return [];
    }
    // Preferred path: one socket read for all bots (carries cwd + created_at).
    try {
      const res = (await sendResourceReq("channel.sessions.read", {
        channel_id: channelId,
      })) as {
        sessions?: ChannelSessionInfo[];
      };
      const next = (res.sessions ?? []).map((s) => ({
        session_id: s.session_id,
        bot_id: s.bot_id,
        bot_name: botName(s.bot_id, s.bot_name),
        is_primary: s.is_primary,
        status: s.status,
        state: s.state,
        cwd: s.workspace?.cwd ?? null,
        when: s.created_at ?? null,
      }));
      setEntries(next);
      setLoaded(true);
      return next;
    } catch {
      /* socket not ready (DISCONNECTED) or older gateway — REST below */
    }
    let complete = true;
    const out = await Promise.all(
      bots.map(async (bot) => {
        try {
          const { sessions } = await listChannelBotSessions(channelId, bot.botId);
          return sessions.map((s) => ({
            session_id: s.session_id,
            bot_id: bot.botId,
            bot_name: bot.name,
            is_primary: s.is_primary,
            status: s.status,
            state: s.state,
            cwd: s.workspace?.cwd ?? null,
            when: s.created_at ?? s.last_used_at ?? null,
          }));
        } catch {
          complete = false;
          return [] as SessionEntry[];
        }
      })
    );
    const next = out.flat();
    setEntries(next);
    if (complete) setLoaded(true);
    return complete ? next : null;
  }, [channelId, botKey, sendResourceReq]); // eslint-disable-line react-hooks/exhaustive-deps

  useEffect(() => {
    void load();
  }, [load]);

  // The caller's per-bot grants — fetched lazily on open, only to gate the
  // "New session…" action (fail-closed: an error just hides it).
  const loadControls = useCallback(async () => {
    const pairs = await Promise.all(
      bots.map(async (b) => {
        try {
          return [b.botId, await getSessionControls(channelId, b.botId)] as const;
        } catch {
          return [b.botId, null] as const;
        }
      })
    );
    const next: Record<string, SessionControls> = {};
    for (const [bid, c] of pairs) if (c) next[bid] = c;
    setControls(next);
  }, [channelId, botKey]); // eslint-disable-line react-hooks/exhaustive-deps

  const creatableBots = useMemo(
    () =>
      bots
        .filter((b) => controls[b.botId]?.can_create_session)
        .map((b) => ({ id: b.botId, label: b.name })),
    [bots, controls]
  );

  // If the targeted session vanished (closed elsewhere), fall back to Auto so we
  // never send a stale session_id the backend would reject. Gated on `loaded` so
  // a failed fetch can't cause the reset. A session created outside this chip
  // (attached from a pasted link) is missing from the last load, so reload once
  // before treating it as gone.
  const reloadedFor = useRef<string | null>(null);
  useEffect(() => {
    if (!value || !loaded) return;
    if (entries.some((s) => s.session_id === value)) return;
    if (reloadedFor.current !== value) {
      reloadedFor.current = value;
      void load();
      return;
    }
    onChange("");
  }, [entries, loaded, value, onChange, load]);

  const selected = value ? entries.find((s) => s.session_id === value) : undefined;
  const selectedDirectory = selected?.cwd ? cwdBasename(selected.cwd) : null;

  function select(next: string) {
    setOpen(false);
    if (next === value) return;
    const t = next ? entries.find((s) => s.session_id === next) : undefined;
    onChange(next, t?.bot_id);
    if (!next) {
      toast("Default routing restored (@mention → primary session)");
      return;
    }
    if (t) toast.success(`Switched · messages will go directly to @${t.bot_name} (${sessionTag(t)})`);
  }

  // Popover rows, grouped by bot in the channel's bot order (unknown bots — a
  // session whose bot left — trail behind, still selectable), primary first.
  const groups = useMemo(() => {
    const order = new Map(bots.map((b, i) => [b.botId, i]));
    const byBot = new Map<string, SessionEntry[]>();
    for (const e of entries) {
      const list = byBot.get(e.bot_id) ?? [];
      list.push(e);
      byBot.set(e.bot_id, list);
    }
    return [...byBot.entries()]
      .sort(
        ([a], [b]) =>
          (order.get(a) ?? Number.MAX_SAFE_INTEGER) - (order.get(b) ?? Number.MAX_SAFE_INTEGER)
      )
      .map(([botId, list]) => ({
        botId,
        botName: list[0].bot_name,
        sessions: list,
      }));
  }, [entries, bots]);

  // Flat keyboard-navigation list mirroring render order (headers excluded).
  const items = useMemo<Item[]>(() => {
    const out: Item[] = [{ kind: "auto" }];
    for (const g of groups) for (const e of g.sessions) out.push({ kind: "session", entry: e });
    if (creatableBots.length > 0) out.push({ kind: "new" });
    out.push({ kind: "manage" });
    return out;
  }, [groups, creatableBots]);

  function openNewSession() {
    setOpen(false);
    setNewOpen(true);
  }

  function activate(item: Item) {
    if (item.kind === "auto") select("");
    else if (item.kind === "session") select(item.entry.session_id);
    else if (item.kind === "new") openNewSession();
    else {
      setOpen(false);
      onManageSessions();
    }
  }

  function toggle() {
    if (open) {
      setOpen(false);
      return;
    }
    // Fresh data on every open (no push signal exists for session changes).
    void load();
    void loadControls();
    const cur = items.findIndex(
      (it) =>
        (it.kind === "auto" && !value) ||
        (it.kind === "session" && it.entry.session_id === value)
    );
    setActiveIndex(cur === -1 ? 0 : cur);
    setOpen(true);
  }

  // Same keyboard model as the composer's mention/command picker: arrows wrap, Enter
  // activates, Escape (via usePopoverDismiss) closes. Focus stays on the trigger.
  function handleKeyDown(e: React.KeyboardEvent) {
    if (!open) {
      if (e.key === "ArrowDown" || e.key === "ArrowUp") {
        e.preventDefault();
        toggle();
      }
      return;
    }
    if (e.key === "ArrowDown") {
      e.preventDefault();
      setActiveIndex((i) => (i + 1) % items.length);
    } else if (e.key === "ArrowUp") {
      e.preventDefault();
      setActiveIndex((i) => (i - 1 + items.length) % items.length);
    } else if (e.key === "Enter") {
      e.preventDefault();
      const item = items[activeIndex];
      if (item) activate(item);
    }
  }

  if (bots.length === 0) return null;

  // Index bookkeeping while rendering the grouped list.
  let rowIndex = 0;
  const rowCls = (i: number, isSelected: boolean) =>
    cn(
      "flex w-full items-center gap-2 px-3 py-2 rounded-sm text-regular text-left transition-colors",
      !isSelected && (i === activeIndex ? highlightedClasses : "text-content-secondary")
    );

  return (
    <div ref={rootRef} className="relative inline-flex min-w-0 flex-wrap items-center gap-2">
      <ComposerToolbarButton
        type="button"
        selected={open}
        onClick={toggle}
        onKeyDown={handleKeyDown}
        aria-expanded={open}
        aria-haspopup="listbox"
        title={
          selected
            ? `Workspace: ${selected.cwd || "Bot default"}\nMessages go directly to @${selected.bot_name}, ignoring @mentions`
            : "Session target — Auto routes by @mention to each bot's primary session"
        }
        aria-label={selected ? `Pinned to @${selected.bot_name}; mentions ignored; workspace ${selectedDirectory ?? "Bot default"}; session ${sessionTag(selected)}` : "Workspace and session target: Auto"}
      >
        <span className="min-w-0 flex-1 truncate">{selected ? selected.bot_name : "Auto"}</span>
        <DropdownIndicator expanded={open} />
      </ComposerToolbarButton>
      {selected && (
        <span
          className="text-compact text-content-secondary"
          title={`Messages go directly to @${selected.bot_name}; @mentions are ignored`}
          aria-label={`Pinned target @${selected.bot_name}; ignores @mentions`}
        >
          Direct · mentions off
        </span>
      )}

      {open && (
        <PopoverPanel className="w-80 max-w-[calc(100vw-2rem)] max-h-[min(70vh,28rem)] overflow-y-auto p-1">
          <MenuOption
            label="Switch to workspace…"
            leading={<Plus className="h-4 w-4" />}
            trailing={creatableBots.length === 0 ? <span className="text-minimal text-content-muted">No permission</span> : undefined}
            controlSize="compact"
            disabled={creatableBots.length === 0}
            onClick={openNewSession}
            className="bg-accent-500/10 font-medium text-accent-200 hover:bg-accent-500/15"
          />
          <div className="px-3 pb-1 pt-2 text-minimal uppercase tracking-label text-content-muted">
            Existing sessions · switch back without losing work
          </div>
          {(() => {
            const autoIdx = rowIndex++;
            return (
              <NavigationItem
                title="Auto · @mention → primary"
                leading={<Layers className="w-3.5 h-3.5 text-content-muted shrink-0" />}
                trailing={!value ? <Check className="w-3.5 h-3.5 shrink-0" /> : undefined}
                selected={!value}
                role="option"
                aria-selected={!value}
                onClick={(e) => { if (e.detail === 0) select(""); }}
                onMouseDown={(e) => {
                  e.preventDefault();
                  select("");
                }}
                onMouseEnter={(event) => whenPointerMeans(event.currentTarget, () => setActiveIndex(autoIdx))}
                className={cn(rowCls(autoIdx, !value), "border-b-0")}
              />
            );
          })()}

          {groups.map((g) => (
            <div key={g.botId}>
              <div className="px-3 pt-2 pb-1 text-minimal uppercase tracking-label text-content-muted">
                {g.botName}
              </div>
              {g.sessions.map((s) => {
                const idx = rowIndex++;
                const isSel = s.session_id === value;
                const activity = sessionActivity(s.status, s.state);
                return (
                  <NavigationItem
                    key={s.session_id}
                    title={(
                      <span className="flex min-w-0 flex-col items-start gap-1" title={s.cwd || "Bot default"}>
                        <span className="truncate">{s.cwd ? cwdBasename(s.cwd) : "Bot default"}{s.is_primary ? " · primary" : ""}</span>
                        {s.cwd && <span className="truncate text-minimal text-content-muted">{formatWorkspaceDisplayPath(s.cwd)}</span>}
                      </span>
                    )}
                    leading={<PresenceDot contentSize="regular" className={activity.dot} />}
                    status={<span className="text-compact text-content-muted">{activity.label}</span>}
                    trailing={isSel ? <Check className="w-3.5 h-3.5 shrink-0" /> : undefined}
                    selected={isSel}
                    role="option"
                    aria-selected={isSel}
                    onClick={(e) => { if (e.detail === 0) select(s.session_id); }}
                    onMouseDown={(e) => {
                      e.preventDefault();
                      select(s.session_id);
                    }}
                    onMouseEnter={(event) => whenPointerMeans(event.currentTarget, () => setActiveIndex(idx))}
                    className={cn(rowCls(idx, isSel), "border-b-0")}
                  />
                );
              })}
            </div>
          ))}

          {loaded && entries.length === 0 && (
            <p className="px-3 py-2 text-compact text-content-muted"><HelpLabel help={<>A session is created when a bot first responds.</>}>No sessions yet</HelpLabel>
            </p>
          )}

          <div className="border-t border-zinc-800 my-1" />
          <div className="flex items-center justify-end gap-1 px-1">
            {creatableBots.length > 0 &&
              (() => {
                const idx = rowIndex++;
                return (
                <IconButton
                    label="Create session"
                    controlSize="regular"
                    type="button"
                    onClick={openNewSession}
                    onMouseEnter={(event) => whenPointerMeans(event.currentTarget, () => setActiveIndex(idx))}
                    className={idx === activeIndex ? highlightedClasses : undefined}
                  >
                    <Plus className={controlIconClasses.regular} />
                  </IconButton>
                );
              })()}
            {(() => {
              const idx = rowIndex++;
              return (
                <IconButton
                  label="Manage sessions"
                  controlSize="regular"
                  type="button"
                  onClick={() => {
                    setOpen(false);
                    onManageSessions();
                  }}
                  onMouseEnter={(event) => whenPointerMeans(event.currentTarget, () => setActiveIndex(idx))}
                  className={idx === activeIndex ? highlightedClasses : undefined}
                >
                  <LayoutDashboard className={controlIconClasses.regular} />
                </IconButton>
              );
            })()}
          </div>
        </PopoverPanel>
      )}

      {newOpen && (
        <NewSessionDialog
          channelId={channelId}
          bots={creatableBots}
          initialBotId={selected?.bot_id}
          onClose={() => setNewOpen(false)}
          onCreated={(created) => {
            // Refresh, then auto-target the new session — the user's next message
            // should go where they just created. The awaited load keeps the
            // stale-target reset from bouncing the fresh id back to Auto.
            void load().then((next) => {
              const entry = next?.find((s) => s.session_id === created.session_id);
              if (mounted.current && entry) onChange(created.session_id, entry.bot_id);
            });
          }}
        />
      )}
    </div>
  );
}
