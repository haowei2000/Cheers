import { useFocusOnOpen } from "@/hooks/useFocusOnOpen";
import { sessionActivity } from "@/features/bot-execution/sessionActivity";
import { useEffect, useMemo, useRef, useState } from "react";
import toast from "react-hot-toast";
import { Layers, X, Info, Folder, ArrowUp, Save, Plus } from "@/components/icons/actions/action-icons";
import { InlineEditActions } from "@/components/ui/inline-edit-actions";
import { Input } from "@/components/ui/input";
import { Avatar } from "@/components/ui/avatar";
import { Button as UiButton } from "@/components/ui/button";
import { Badge } from "@/components/ui/badge";
import { Select as UiSelect } from "@/components/ui/select";
import { Textarea as UiTextarea } from "@/components/ui/textarea";
import { IconButton } from "@/components/ui/icon-button";
import { EmptyState } from "@/components/ui/empty-state";
import { ItemSection, OperationsItem } from "@/components/ui/item";
import { useContextSurface, type ContextAction } from "@/components/ui/context-actions";
import {
  getSessionControls,
  setBindingPriority,
  setSessionBound,
  closeChannelBotSession,
  setPrimaryChannelBotSession,
  setSessionMode,
  setSessionConfigOption,
  setSessionAdditionalDirs,
  attachSessionReference,
  type ChannelSessionInfo as SessionRow,
  type SessionControls,
} from "@/api/sessionControl";
import { addChannelMember, listChannelMembers } from "@/api/channels";
import { NewSessionDialog } from "@/features/chat/NewSessionDialog";
import { HostSessionPicker, type PickedHostSession } from "@/features/chat/HostSessionPicker";
import { bustBotControls } from "@/features/chat/sessionControlsCache";
import { notify, messageOf } from "@/lib/notify";
import { registerDataPanel } from "@/features/chat/panels/definePanel";
import type { PanelContext } from "@/features/chat/panels/registry";

function fmtTime(iso?: string): string {
  if (!iso) return "—";
  const d = new Date(iso);
  if (Number.isNaN(d.getTime())) return iso;
  return d.toLocaleString(undefined, { month: "short", day: "numeric", hour: "2-digit", minute: "2-digit" });
}

function shortWorkspaceName(cwd: string | null): string {
  if (!cwd) return "Default workspace";
  const trimmed = cwd.replace(/[\\/]+$/, "");
  if (!trimmed) return cwd;
  const parts = trimmed.split(/[\\/]/);
  return parts[parts.length - 1] || trimmed;
}

interface SessionsRead {
  channel_id: string;
  sessions: SessionRow[];
}

function SessionRowItem({
  s,
  selected,
  channelId,
  controls,
  onChangeWorkdir,
  onUseInComposer,
  refetch,
}: {
  s: SessionRow;
  selected: string;
  channelId: string;
  controls: SessionControls | undefined;
  onChangeWorkdir?: () => void;
  onUseInComposer?: () => void;
  refetch: () => void;
}) {
  const [open, setOpen] = useState(false);
  const [busy, setBusy] = useState(false);
  const [dirsDraft, setDirsDraft] = useState<string | null>(null);
  const surfaceRef = useRef<HTMLDivElement>(null);
  const contextSurface = useContextSurface({ surfaceRef, actions: sessionActions });

  const cwd = s.workspace?.cwd || null;
  const branch = s.workspace?.branch || s.workspace?.git_branch || null;
  const wdTitle = shortWorkspaceName(cwd);
  const dirs = s.workspace?.additional_dirs ?? [];
  const mode = s.session_config?.permission_mode ?? "";
  const cfgValues = s.session_config?.config_options ?? {};
  const canMode = !!controls?.can_set_mode && (controls?.allowed_modes.length ?? 0) > 0;
  const canEditRoots = !!controls?.can_set_config_option;
  const canCfg = canEditRoots && (controls?.config_options.length ?? 0) > 0;
  const [priorityDraft, setPriorityDraft] = useState<string | null>(null);
  const priorityRef = useFocusOnOpen<HTMLInputElement>(priorityDraft !== null);
  const [confirmClose, setConfirmClose] = useState(false);
  const priority = Number(priorityDraft ?? s.priority);
  const validPriority = priorityDraft !== "" && Number.isInteger(priority) && priority >= 0 && priority <= 2147483647;
  const canClose = !!controls?.can_close_session;
  const activity = sessionActivity(s.status, s.state);
  const canPromote = !!controls?.can_set_primary && !s.is_primary;

  async function run(fn: () => Promise<unknown>) {
    setBusy(true);
    try {
      await fn();
      bustBotControls(channelId, s.bot_id);
      refetch();
      toast.success("Applied");
    } catch (err) {
      notify.error(messageOf(err));
    } finally {
      setBusy(false);
    }
  }

  async function saveDirs() {
    const parsed = (dirsDraft ?? "")
      .split("\n")
      .map((x) => x.trim())
      .filter(Boolean);
    await run(async () => {
      await setSessionAdditionalDirs(channelId, s.bot_id, s.session_id, parsed);
      setDirsDraft(null);
    });
  }

  function sessionActions() {
    const actions: ContextAction[] = [];
    if (onUseInComposer) {
      actions.push({
        id: "use-in-composer",
        label: "Use in composer",
        icon: <Layers className="size-3.5" aria-hidden="true" />,
        group: "primary",
        run: () => {
          onUseInComposer();
          toast.success("Selected in composer");
        },
      });
    }
    if (canPromote) {
      actions.push({
        id: "make-primary",
        label: "Make primary",
        icon: <ArrowUp className="size-3.5" aria-hidden="true" />,
        group: "secondary",
        disabled: busy,
        run: () => {
          void run(() => setPrimaryChannelBotSession(channelId, s.bot_id, s.session_id));
        },
      });
    }
    actions.push({
      id: "toggle-details",
      label: open ? "Hide session details" : "Show session details",
      icon: <Info className="size-3.5" aria-hidden="true" />,
      group: "secondary",
      run: () => setOpen((v) => !v),
    });
    if (canClose) {
      actions.push({
        id: "close-session",
        label: "Close session",
        icon: <X className="size-3.5" aria-hidden="true" />,
        group: "danger",
        disabled: busy,
        run: () => {
          setConfirmClose(true);
        },
      });
    }
    return actions;
  }

  return (
    <div ref={surfaceRef} role="group" aria-label={wdTitle} tabIndex={-1} {...contextSurface}>
      <OperationsItem
        selected={selected === s.session_id}
        leading={
          cwd ? (
            <Folder className="size-4 text-content-muted" aria-hidden="true" />
          ) : (
            <Layers className="size-4 text-content-muted" aria-hidden="true" />
          )
        }
        title={<span title={cwd || "Default workspace"}>{wdTitle}</span>}
        subtitle={
          branch
            ? `${branch} · ${activity.label} · ${fmtTime(s.created_at)}`
            : `${activity.label} · ${fmtTime(s.created_at)}`
        }
        actions={
          <div className="flex items-center gap-1">
            {s.is_primary && <Badge tone="accent">Primary</Badge>}
            {canPromote && (
              <IconButton
                label="Make primary"
                controlSize="compact"
                disabled={busy}
                onClick={() => {
                  void run(() => setPrimaryChannelBotSession(channelId, s.bot_id, s.session_id));
                }}
              >
                <ArrowUp className="size-3.5" />
              </IconButton>
            )}
            <IconButton
              label={open ? "Hide session details" : "Show session details"}
              controlSize="compact"
              selected={open}
              onClick={() => {
                setOpen((v) => !v);
              }}
            >
              <Info className="size-3.5" />
            </IconButton>
            {canClose && (
              <IconButton
                label="Close session"
                tone="danger"
                controlSize="compact"
                disabled={busy}
                onClick={() => {
                  setConfirmClose(true);
                }}
              >
                <X className="size-3.5" />
              </IconButton>
            )}
          </div>
        }
      />

      {canClose && confirmClose && (
        <div className="space-y-2 px-3 py-2 text-compact text-content-secondary">
          <p>Close this session in all channels? This cannot be undone.</p>
          <div className="flex gap-2">
            <UiButton action="cancel" variant="secondary" controlSize="compact" disabled={busy}
              onClick={() => setConfirmClose(false)}>Cancel</UiButton>
            <UiButton action="close" variant="destructive" controlSize="compact" disabled={busy}
              onClick={() => void run(() => closeChannelBotSession(channelId, s.bot_id, s.session_id))}>
              Confirm close
            </UiButton>
          </div>
        </div>
      )}
      {open && (
        <div className="space-y-2 rounded-sm bg-panel/40 px-3 py-2 text-minimal text-content-muted">
          <div className="flex items-center gap-2">
            <span className="w-16 shrink-0">Session</span>
            <span className="font-code text-content-secondary" title={s.session_id}>
              {s.session_id.slice(0, 8)}
            </span>
            <span>· last used {fmtTime(s.last_used_at)}</span>
          </div>

          {s.priority != null && (
            <div className="space-y-1">
              <div className="flex flex-wrap items-center gap-2">
                <span className="w-16 shrink-0">Priority</span>
                {controls?.can_set_primary && priorityDraft !== null ? (
                  <div className="min-w-0 flex-1 basis-28">
                    <Input type="number" aria-label="Binding priority" ref={priorityRef} min={0} step={1} max={2147483647}
                      controlSize="compact" disabled={busy} error={!validPriority}
                      value={priorityDraft} onChange={(e) => setPriorityDraft(e.target.value)}
                      onKeyDown={(e) => {
                        if (e.key === "Escape") setPriorityDraft(null);
                      }} />
                  </div>
                ) : <span>{s.priority}</span>}
                {controls?.can_set_primary && (
                  <InlineEditActions
                    label="priority"
                    editing={priorityDraft !== null}
                    saving={busy && priorityDraft !== null}
                    disabled={busy || (priorityDraft !== null && (!validPriority || priority === s.priority))}
                    onEdit={() => setPriorityDraft(String(s.priority))}
                    onCancel={() => setPriorityDraft(null)}
                    onSave={() => void run(async () => {
                      await setBindingPriority(channelId, s.bot_id, s.session_id, priority);
                      setPriorityDraft(null);
                    })}
                  />
                )}
              </div>
              <p>{validPriority ? "Lower numbers go first. Ties favor older bindings." : "Enter a whole number from 0 to 2147483647."}</p>
            </div>
          )}
          {canClose && s.priority != null && (
            <div className="flex flex-wrap items-center gap-2">
              <UiButton action="unlink" variant="secondary" controlSize="compact" disabled={busy}
                onClick={() => void run(() => setSessionBound(channelId, s.bot_id, s.session_id, false))}>Unbind</UiButton>
              <span>Remove from this channel and keep the session open.</span>
            </div>
          )}
          {(canMode || canCfg) && (
            <div className="flex flex-wrap items-center gap-2">
              {canMode && (
                <UiSelect
                  aria-label="Session mode"
                  controlSize="compact"
                  value={controls!.allowed_modes.includes(mode) ? mode : ""}
                  disabled={busy}
                  onChange={(e) =>
                    e.target.value &&
                    void run(() => setSessionMode(channelId, s.bot_id, s.session_id, e.target.value))
                  }
                >
                  {!controls!.allowed_modes.includes(mode) && (
                    <option value="">{mode || "mode"}</option>
                  )}
                  {controls!.allowed_modes.map((m) => (
                    <option key={m} value={m}>
                      {m}
                    </option>
                  ))}
                </UiSelect>
              )}
              {canCfg &&
                controls!.config_options.map((opt) => {
                  const cur = cfgValues[opt.id] ?? opt.currentValue ?? "";
                  return (
                    <UiSelect
                      key={opt.id}
                      aria-label={opt.name}
                      controlSize="compact"
                      value={opt.options.some((o) => o.value === cur) ? cur : ""}
                      disabled={busy}
                      onChange={(e) =>
                        e.target.value &&
                        void run(() =>
                          setSessionConfigOption(channelId, s.bot_id, s.session_id, opt.id, e.target.value),
                        )
                      }
                    >
                      {!opt.options.some((o) => o.value === cur) && (
                        <option value="">{cur || opt.name}</option>
                      )}
                      {opt.options.map((v) => (
                        <option key={v.value} value={v.value}>
                          {v.name}
                        </option>
                      ))}
                    </UiSelect>
                  );
                })}
            </div>
          )}

          <div className="flex items-center gap-2">
            <span className="w-16 shrink-0">Workdir</span>
            <span className="font-code text-content-secondary truncate" title={cwd || "Default workspace"}>
              {cwd || "Default workspace"}
            </span>
            {onChangeWorkdir && (
              <UiButton
                action="add"
                variant="ghost"
                controlSize="compact"
                disabled={busy}
                label="New workdir"
                onClick={onChangeWorkdir}
              />
            )}
          </div>

          {dirsDraft === null ? (
            <div className="flex items-start gap-2">
              <span className="w-16 shrink-0">Roots</span>
              <span className="flex-1 break-all font-code">
                {dirs.length ? dirs.join(", ") : "—"}
              </span>
              {canEditRoots && (
                <UiButton
                  action="join"
                  variant="ghost"
                  controlSize="compact"
                  disabled={busy}
                  label="Edit"
                  onClick={() => setDirsDraft(dirs.join("\n"))}
                />
              )}
            </div>
          ) : (
            <div className="space-y-2">
              <UiTextarea
                value={dirsDraft}
                disabled={busy}
                onChange={(e) => setDirsDraft(e.target.value)}
                placeholder="One absolute path per line"
                rows={Math.max(2, dirsDraft.split("\n").length)}
                controlSize="regular"
              />
              <div className="flex items-center gap-2">
                <IconButton
                  label="Save additional roots"
                  disabled={busy}
                  onClick={() => void saveDirs()}
                  controlSize="compact"
                  tone="success"
                >
                  <Save className="size-3.5" />
                </IconButton>
                <IconButton
                  label="Cancel"
                  disabled={busy}
                  onClick={() => setDirsDraft(null)}
                  controlSize="compact"
                >
                  <X className="size-3.5" />
                </IconButton>
              </div>
            </div>
          )}
        </div>
      )}
    </div>
  );
}

function SessionsBody({
  data,
  ctx,
  refetch,
}: {
  data: SessionsRead;
  ctx: PanelContext;
  refetch: () => void;
}) {
  const sessions = useMemo(() => data.sessions ?? [], [data.sessions]);
  const selected = ctx.scopeSessionId || "";
  const [memberBots, setMemberBots] = useState<{ id: string; label: string; avatarUrl: string | null }[]>([]);
  const [controls, setControls] = useState<Record<string, SessionControls>>({});
  const [dialogBotId, setDialogBotId] = useState<string | null>(null);
  const [hostPickerOpen, setHostPickerOpen] = useState(false);
  const [dialogCwd, setDialogCwd] = useState<string | undefined>(undefined);

  useEffect(() => {
    let cancelled = false;
    listChannelMembers(ctx.channelId)
      .then((ms) => {
        if (cancelled) return;
        setMemberBots(
          ms
            .filter((m) => m.member_type === "bot")
            .map((m) => ({
              id: m.member_id,
              label: m.display_name || m.username || m.member_id.slice(0, 8),
              avatarUrl: m.avatar_url ?? null,
            })),
        );
      })
      .catch(() => setMemberBots([]));
    return () => {
      cancelled = true;
    };
  }, [ctx.channelId]);

  const botIds = useMemo(() => {
    const ids = new Set<string>();
    for (const s of sessions) ids.add(s.bot_id);
    for (const b of memberBots) ids.add(b.id);
    return [...ids];
  }, [sessions, memberBots]);
  const botKey = botIds.join(",");
  const routeKey = sessions.map(s => s.session_id).join(",");
  const [restoring, setRestoring] = useState<string | null>(null);

  async function restore(botId: string, sessionId: string) {
    setRestoring(sessionId);
    try {
      await setSessionBound(ctx.channelId, botId, sessionId, true);
      bustBotControls(ctx.channelId, botId);
      refetch();
    } catch (error) {
      notify.error(messageOf(error));
    } finally {
      setRestoring(null);
    }
  }

  useEffect(() => {
    let cancelled = false;
    Promise.all(
      botIds.map(async (bid) => {
        try {
          return [bid, await getSessionControls(ctx.channelId, bid)] as const;
        } catch {
          return [bid, null] as const;
        }
      }),
    ).then((pairs) => {
      if (cancelled) return;
      const next: Record<string, SessionControls> = {};
      for (const [bid, c] of pairs) if (c) next[bid] = c;
      setControls(next);
    });
    return () => {
      cancelled = true;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [ctx.channelId, botKey, routeKey]);

  const creatableBots = useMemo(() => {
    const label = new Map<string, string>();
    for (const b of memberBots) label.set(b.id, b.label);
    for (const s of sessions) if (s.bot_name) label.set(s.bot_id, s.bot_name);
    return botIds
      .filter((id) => controls[id]?.can_create_session)
      .map((id) => ({ id, label: label.get(id) || id.slice(0, 8) }));
  }, [botIds, controls, memberBots, sessions]);

  const detached = creatableBots.flatMap(({ id, label }) =>
    (controls[id]?.detached_session_ids ?? []).map(sessionId => ({ id, label, sessionId }))
  );

  const groups = useMemo(() => {
    const byBot = new Map<string, SessionRow[]>();
    for (const s of sessions) {
      const arr = byBot.get(s.bot_id);
      if (arr) arr.push(s);
      else byBot.set(s.bot_id, [s]);
    }
    const labelOf = (id: string) =>
      sessions.find((x) => x.bot_id === id && x.bot_name)?.bot_name ||
      memberBots.find((b) => b.id === id)?.label ||
      id.slice(0, 8);
    const avatarOf = (id: string) =>
      memberBots.find((b) => b.id === id)?.avatarUrl ?? null;
    return [...byBot.entries()]
      .map(([botId, ss]) => ({
        botId,
        label: labelOf(botId),
        avatarUrl: avatarOf(botId),
        sessions: ss,
      }))
      .sort((a, b) => a.label.localeCompare(b.label));
  }, [sessions, memberBots]);

  return (
    <div className="p-3 space-y-4">
      <div className="flex justify-end">
        <UiButton action="attach" content="iconText" variant="secondary" controlSize="regular"
          label="Import" aria-label="Attach session from host" onClick={() => setHostPickerOpen(true)}>
          <Plus aria-hidden="true" />
        </UiButton>
      </div>
      {detached.length > 0 && (
        <ItemSection label="Unbound sessions" presentationLevel="medium" controlSize="compact">
          {detached.map(({ id, label, sessionId }) => (
            <OperationsItem
              key={sessionId}
              title={<span title={sessionId}>{label} · {sessionId.slice(0, 8)}</span>}
              actions={
                <UiButton action="link" variant="secondary" controlSize="compact"
                  disabled={!!restoring} loading={restoring === sessionId}
                  onClick={() => void restore(id, sessionId)}>Rebind</UiButton>
              }
            />
          ))}
        </ItemSection>
      )}
      {sessions.length === 0 ? (
        <EmptyState
          icon={Layers}
          title="No sessions yet"
          hint="Create a session to start work in this channel."
          action={
            creatableBots.length > 0 ? (
              <UiButton
                action="add"
                content="iconText"
                variant="secondary"
                label="New session"
                onClick={() => {
                  setDialogBotId(creatableBots[0].id);
                  setDialogCwd(undefined);
                }}
              >
                <Plus aria-hidden="true" />
              </UiButton>
            ) : undefined
          }
        />
      ) : (
        groups.map((g) => (
          <ItemSection
            key={g.botId}
            label={
              <span className="inline-flex items-center gap-2 min-w-0">
                <Avatar name={g.label} src={g.avatarUrl} id={g.botId} size="small" />
                <span className="truncate">{g.label} · {g.sessions.length}</span>
              </span>
            }
            presentationLevel="medium"
            controlSize="regular"
            action={
              controls[g.botId]?.can_create_session ? (
                <UiButton
                  action="add"
                  content="iconText"
                  controlWidth="content"
                  variant="ghost"
                  controlSize="compact"
                  label="New session"
                  onClick={() => {
                    setDialogBotId(g.botId);
                    setDialogCwd(undefined);
                  }}
                >
                  <Plus aria-hidden="true" />
                </UiButton>
              ) : undefined
            }
          >
            {g.sessions.map((s) => (
              <SessionRowItem
                key={s.session_id}
                s={s}
                selected={selected}
                channelId={ctx.channelId}
                controls={controls[g.botId]}
                onChangeWorkdir={
                  controls[g.botId]?.can_create_session
                    ? () => {
                        setDialogBotId(s.bot_id);
                        setDialogCwd(s.workspace?.cwd ?? undefined);
                      }
                    : undefined
                }
                onUseInComposer={
                  ctx.onSelectComposerSession
                    ? () => ctx.onSelectComposerSession!(s.session_id, s.bot_id)
                    : undefined
                }
                refetch={refetch}
              />
            ))}
          </ItemSection>
        ))
      )}

      {dialogBotId && (
        <NewSessionDialog
          channelId={ctx.channelId}
          bots={creatableBots}
          initialBotId={dialogBotId}
          initialCwd={dialogCwd}
          onClose={() => {
            setDialogBotId(null);
            setDialogCwd(undefined);
          }}
          onCreated={refetch}
        />
      )}
      {hostPickerOpen && <HostSessionPicker mode="attach" onClose={() => setHostPickerOpen(false)}
        onSelect={async (selected: PickedHostSession) => {
          const members = await listChannelMembers(ctx.channelId);
          if (!members.some((member) => member.member_type === "bot" && member.member_id === selected.botId)) {
            const added = await addChannelMember(ctx.channelId, { member_type: "bot", member_id: selected.botId });
            if (added.status !== "active") throw new Error("Bot invitation is pending; attach after it joins the channel");
          }
          await attachSessionReference(ctx.channelId, selected.botId, selected.session.session_id);
          bustBotControls(ctx.channelId, selected.botId);
          refetch();
          toast.success("Session attached. Importing history…");
        }} />}
    </div>
  );
}

registerDataPanel<SessionsRead>({
  id: "sessions",
  title: "Sessions",
  icon: Layers,
  source: { kind: "resource", verb: "channel.sessions.read" },
  render: (data, ctx, refetch) => <SessionsBody data={data} ctx={ctx} refetch={refetch} />,
});
