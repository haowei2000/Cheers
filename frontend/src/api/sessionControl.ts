import type { ActivityState, RuntimeSessionStatus, SessionRole } from "@/features/bot-execution/sessionActivity";
import { apiJson } from "./client";
import type { ConfigOption } from "./bots";

// Per-channel session management + delegated session-scoped mode/config changes
// (docs/arch/SESSION_MODEL.md). Visible to channel members; mutations are gated
// server-side by acp_policy INITIATE grants (fail-closed).

export interface SessionInfo {
  session_id: string;
  role: SessionRole;
  is_primary: boolean;
  status: RuntimeSessionStatus;
  state?: ActivityState;
  priority?: number;
  created_at?: string;
  workspace?: {
    cwd?: string | null;
    additional_dirs?: string[];
    branch?: string;
    git_branch?: string;
  };
  last_used_at: string;
  /** Per-session mode/config overrides (set via set_mode / set_config_option). */
  session_config?: {
    permission_mode?: string;
    config_options?: Record<string, string>;
  };
}

/** The channel-wide WS view also identifies the owner of each session. */
export interface ChannelSessionInfo extends SessionInfo {
  bot_id: string;
  bot_name?: string | null;
}

export async function listChannelBotSessions(
  channelId: string,
  botId: string
): Promise<{ sessions: SessionInfo[] }> {
  return apiJson(`/channels/${channelId}/bots/${botId}/sessions`);
}

/** The per-session ACP root set: primary working dir + extra accessible roots. */
export interface SessionWorkspace {
  /** Absolute working directory (ACP `cwd`). Omit to use the connector default. */
  cwd?: string;
  /** Absolute extra roots (ACP `additionalDirectories`). */
  additional_dirs?: string[];
}

export async function createChannelBotSession(
  channelId: string,
  botId: string,
  workspace?: SessionWorkspace
): Promise<{
  session_id: string;
  provider_session_key: string;
  role: SessionRole;
  cwd: string | null;
  additional_dirs: string[];
}> {
  const hasWorkspace =
    workspace && (workspace.cwd || (workspace.additional_dirs?.length ?? 0) > 0);
  return apiJson(`/channels/${channelId}/bots/${botId}/sessions`, {
    method: "POST",
    ...(hasWorkspace ? { body: JSON.stringify(workspace) } : {}),
  });
}

/** Where a pasted session reference was found (docs/arch/SESSION_MODEL.md, attach). */
export interface SessionReferenceMatch {
  bot_id: string;
  username: string;
  display_name: string | null;
  host_id: string | null;
  device_name: string | null;
  session: {
    session_id: string;
    cwd: string;
    title: string | null;
    updated_at: string | null;
    /** False when the host's local policy would refuse to load in this folder. */
    cwd_allowed: boolean;
    cwd_error: string | null;
  };
}

export interface HostSession {
  session_id: string;
  title: string | null;
  cwd: string;
  updated_at: string | null;
  cwd_allowed: boolean;
  cwd_error: string | null;
  already_attached: boolean;
}

export interface HostSessionPage {
  source: "codex" | "claude_code";
  sessions: HostSession[];
  next_cursor: string | null;
}

export async function listHostSessions(botId: string, cursor?: string): Promise<HostSessionPage> {
  const query = cursor ? `?cursor=${encodeURIComponent(cursor)}` : "";
  return apiJson(`/bots/${botId}/sessions/discover${query}`);
}

/** Look a pasted reference (e.g. `codex://threads/<id>`) up on the caller's bots. */
export async function resolveSessionReference(
  channelId: string,
  reference: string
): Promise<{ matches: SessionReferenceMatch[] }> {
  return apiJson(`/channels/${channelId}/sessions/resolve`, {
    method: "POST",
    body: JSON.stringify({ ref: reference }),
  });
}

/** Bind the referenced Agent session to a new "other" session in this channel. */
export async function attachSessionReference(
  channelId: string,
  botId: string,
  reference: string
): Promise<{ session_id: string; title: string | null; cwd: string }> {
  return apiJson(`/channels/${channelId}/bots/${botId}/sessions/attach`, {
    method: "POST",
    body: JSON.stringify({ ref: reference }),
  });
}

/**
 * Promote a session to the channel's PRIMARY for its bot — the session
 * Auto/mention messages route to. The demoted session stays addressable as an
 * "other" session. Gated by the session_set_primary grant (owner-default).
 */
export async function setPrimaryChannelBotSession(
  channelId: string,
  botId: string,
  sessionId: string
): Promise<void> {
  await apiJson(`/channels/${channelId}/bots/${botId}/sessions/${sessionId}/primary`, {
    method: "POST",
  });
}

export async function setBindingPriority(channelId: string, botId: string, sessionId: string, priority: number) {
  await apiJson(`/channels/${channelId}/bots/${botId}/sessions/${sessionId}/priority`, {
    method: "PUT", body: JSON.stringify({ priority }),
  });
}

export async function setSessionBound(channelId: string, botId: string, sessionId: string, bound: boolean) {
  await apiJson(`/channels/${channelId}/bots/${botId}/sessions/${sessionId}/binding`, {
    method: bound ? "PUT" : "DELETE",
  });
}

/** Close the session across all its bindings. */
export async function closeChannelBotSession(
  channelId: string,
  botId: string,
  sessionId: string
): Promise<void> {
  await apiJson(`/channels/${channelId}/bots/${botId}/sessions/${sessionId}`, { method: "DELETE" });
}

/** The CALLER's resolved grants + the agent's advertised vocabulary (no rules leak). */
export interface SessionControls {
  detached_session_ids?: string[];
  can_set_mode: boolean;
  can_set_config_option: boolean;
  can_create_session: boolean;
  can_close_session: boolean;
  /** May promote a session to the channel's primary for this bot. */
  can_set_primary: boolean;
  allowed_modes: string[];
  /** The agent's preset mode — the effective mode when no per-session override is set. */
  current_mode?: string;
  config_options: ConfigOption[];
}

export async function getSessionControls(
  channelId: string,
  botId: string
): Promise<SessionControls> {
  return apiJson(`/channels/${channelId}/bots/${botId}/session-controls`);
}

export async function setSessionMode(
  channelId: string,
  botId: string,
  sessionId: string,
  mode: string
): Promise<void> {
  await apiJson(`/channels/${channelId}/bots/${botId}/sessions/${sessionId}/mode`, {
    method: "POST",
    body: JSON.stringify({ mode }),
  });
}

export async function setSessionConfigOption(
  channelId: string,
  botId: string,
  sessionId: string,
  config_id: string,
  value: string
): Promise<void> {
  await apiJson(`/channels/${channelId}/bots/${botId}/sessions/${sessionId}/config-option`, {
    method: "POST",
    body: JSON.stringify({ config_id, value }),
  });
}

/**
 * Replace a session's ACP `additionalDirectories` (the mutable root-set lever).
 * `cwd` is immutable and cannot be changed here; the new set takes effect on the
 * session's next interaction. Gated like set_config_option.
 */
export async function setSessionAdditionalDirs(
  channelId: string,
  botId: string,
  sessionId: string,
  additionalDirs: string[]
): Promise<{ ok: boolean; additional_dirs: string[] }> {
  return apiJson(`/channels/${channelId}/bots/${botId}/sessions/${sessionId}/workspace`, {
    method: "PUT",
    body: JSON.stringify({ additional_dirs: additionalDirs }),
  });
}
