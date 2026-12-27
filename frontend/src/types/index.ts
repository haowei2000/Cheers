import type { InteractionCardData } from "@/features/bot-execution/interactions";
import type { TurnPolicy } from "@/api/bots";

export interface User {
  user_id: string;
  username?: string;
  display_name: string | null;
  email?: string | null;
  role?: string;
  avatar_url?: string | null;
  /** Longer self-description ("information"). */
  bio?: string | null;
  /** Short presence line (Slack-style custom status). */
  status_text?: string | null;
  status_emoji?: string | null;
  status_updated_at?: string | null;
  has_password?: boolean;
}

export interface Workspace {
  workspace_id: string;
  name: string;
  kind?: "team" | "personal";
  avatar_url?: string | null;
  default_bot_id?: string | null;
}

export interface Channel {
  channel_id: string;
  name: string;
  avatar_url?: string | null;
  type: string;
  /** Deprecated compatibility projection. New clients should read features. */
  kind?: "text" | "voice";
  /** Optional capabilities that compose with the channel profile and access type. */
  features?: string[];
  /** Message presentation, independent from access and channel features. */
  conversation_mode?: "chat" | "discuss";
  workspace_id?: string;
  purpose?: string | null;
  auto_assist?: boolean;
  unread_count?: number;
  /** Of the unread messages, how many @mention me — drives the distinct
   * "mentioned here" sidebar badge (from GET /channels). */
  mention_count?: number;
  /** For type='dm': the other participant's name (from GET /channels/dm). */
  peer_name?: string;
  my_role?: string | null;
  can_manage?: boolean;
  /** False for public channels the caller sees as a workspace member but hasn't
   * joined yet (Slack model) — render a join prompt instead of the composer. */
  is_member?: boolean;
}

export interface VoicePresenceParticipant {
  user_id: string;
  display_name: string;
  avatar_url?: string | null;
  mic_published: boolean;
}

export interface VoicePresenceSnapshot {
  channel_id: string;
  voice_session_id?: string | null;
  status?: string | null;
  participants: VoicePresenceParticipant[];
}

/// Durable, persisted final transcript segment (gateway → PG → WS fanout).
export interface VoiceTranscriptSegment {
  segment_id: string;
  voice_session_id: string;
  channel_id: string;
  participant_session_id: string;
  user_id: string;
  provider_segment_id: string;
  provider_event_id: string;
  track_id: string;
  channel_seq: number;
  text: string;
  started_at_ms: number;
  ended_at_ms: number;
  language?: string | null;
  confidence?: number | null;
  supersedes_segment_id?: string | null;
  finalized_at: string;
  created_at: string;
}

/// Ephemeral UI-only interim caption. Never persisted, never consumes
/// channel_seq, never triggers claims. Keyed by segment_id + revision; revisions
/// replace in place for the same spoken turn.
export interface VoiceInterimSegment {
  segment_id: string;
  participant_identity: string;
  track_id: string;
  text: string;
  revision: number;
  started_at_ms: number;
  ended_at_ms: number;
  language?: string | null;
}

export interface DM {
  channel_id: string;
  workspace_id: string;
  counterparty: {
    member_id: string;
    member_type: "user" | "bot" | "system";
    username?: string | null;
    display_name?: string | null;
    avatar_url?: string | null;
  };
  title?: string | null;
  unread_count?: number | null;
}

export interface FileInfo {
  file_id: string;
  original_filename?: string;
  content_type?: string;
  size_bytes?: number;
  preview_url?: string | null;
  download_url?: string | null;
  /** "uploaded" = available; "expired" = unavailable or past retention. */
  status?: string;
  /** Short derived text when a server pipeline produced one — today the audio
   *  transcript snippet; shown under the inline audio player. */
  summary?: string | null;
  /** Audio transcription state: "done" | "pending" | "failed" | null (never requested).
   *  Kept live by the `file_transcribed` realtime frame. */
  transcript_status?: string | null;
}

export interface MessageMention {
  member_id: string;
  member_type: string;
  username?: string | null;
  display_name?: string | null;
}

/** One ACP permission option, as forwarded by the connector (kind passthrough). */
export interface PermissionOption {
  option_id?: string;
  optionId?: string;
  kind?: string; // allow_once | allow_always | reject_once | reject_always
  name?: string;
  description?: string;
}

/** content_data payload of a `msg_type: "permission"` message. */
export interface PermissionContentData extends InteractionCardData {
  kind?: "agent_bridge_permission_request" | "mcp_approval";
  approver_user_id?: string;
  request_id?: string;
  /** Bot-turn placeholder id this approval belongs to (ActiveRun.msg_id). When
   *  set, the channel hides the standalone permission row and renders the card
   *  inside that turn's Agent steps panel instead. */
  source_msg_id?: string;
  title?: string;
  body?: string;
  tool?: {
    title?: string | null;
    name?: string;
    kind?: string | null;
    raw_input?: unknown;
    locations?: unknown;
    /** `git diff`-style patch for a file-edit approval, distilled by the connector
     *  from the agent's full old/new text (which is far too big to forward) and
     *  capped. Renders with `DiffView`. */
    diff?: string | null;
    // Normalized by the connector from the agent's _meta (e.g. codex's
    // `_meta.codex.params.command`/`cwd`) — cleaner than raw_input.command.
    // Gateway also fills gaps from raw_input / locations (see tool_request.rs).
    command?: string | null;
    cwd?: string | null;
    status?: string | null;
    tool_call_id?: string | null;
    /** Server-filled one-line "what is being approved" for all agents (#332). */
    summary?: string | null;
  } | null;
  options?: PermissionOption[];
  bot_owner_id?: string;
  resolved?: boolean;
  resolved_by?: string;
  resolved_at?: string;
  resolved_kind?: string; // "expired" when finalized by timeout/cancel
  resolved_reason?: string;
  chosen_option_id?: string;
  chosen_kind?: string;
}

/** content_data payload of a `msg_type: "auth_required"` message. */
export interface AuthRequiredContentData extends InteractionCardData {
  kind?: "agent_bridge_auth_required";
  request_id?: string;
  method_id?: string;
  methods?: AuthMethodPresentation[];
  name?: string;
  description?: string;
  link?: string | null;
  auth_type?: string | null;
  bot_owner_id?: string;
  resolved?: boolean;
  resolved_by?: string;
  resolved_at?: string;
  resolved_kind?: string;
  chosen_action?: "retry" | "cancel" | string;
  chosen_method_id?: string;
  agent_profile?: {
    id: string;
    display_name: string;
    login_hint: string;
    verified_version_range?: string | null;
  };
}

/** Vendor-neutral presentation of an ACP Agent-advertised auth method. */
export interface AuthMethodPresentation {
  method_id: string;
  name?: string | null;
  description?: string | null;
  link?: string | null;
  auth_type?: string | null;
  recommended?: boolean;
}

/** ACP v1 form or URL elicitation rendered as an interactive channel card. */
export interface ElicitationContentData extends InteractionCardData {
  kind?: "agent_bridge_elicitation";
  /** Product presentation hint derived by Gateway; ACP params remain authoritative. */
  interaction_kind?: "general" | "mcp_oauth" | string;
  request_id?: string;
  /** Original ACP request ID, retained for diagnostics but never used as authorization. */
  acp_request_id?: string | number;
  initiating_user_id?: string | null;
  mode?: "form" | "url" | string;
  message?: string;
  requested_schema?: {
    type?: string;
    properties?: Record<string, {
      type?: "string" | "number" | "integer" | "boolean" | "array";
      title?: string;
      description?: string;
      enum?: Array<string | number>;
      items?: { enum?: Array<string | number> };
      oneOf?: Array<{ const?: string | number; title?: string; description?: string } | string | number>;
      default?: unknown;
    }>;
    required?: string[];
  } | null;
  url?: string | null;
  elicitation_id?: string | null;
  resolved?: boolean;
  status?: string;
  resolved_by?: string;
  resolved_at?: string;
}

/** Canonical agent lifecycle event shared by REST trace reads and live bot_trace frames. */
export interface TraceEvent {
  v: number;
  id: string;
  event_id?: string | null;
  msg_id: string;
  channel_id?: string | null;
  turn_id?: string | null;
  session_id?: string | null;
  execution_id?: string | null;
  task_id?: string | null;
  run_id?: string | null;
  trace_seq: number | null;
  producer_seq?: number | null;
  kind: string;
  phase: string;
  status?: string | null;
  title?: string | null;
  message?: string | null;
  data?: unknown;
  request_id?: string | null;
  tool_call_id?: string | null;
  operation_kind?: string | null;
  operation_id?: string | null;
  is_terminal: boolean;
  approval_kind?: string | null;
  decision?: string | null;
  option_id?: string | null;
  actor_id?: string | null;
  created_at: string;
}

export interface Message {
  msg_id: string;
  channel_seq?: number;
  sender_id: string;
  sender_type: string;
  sender_name?: string;
  content: string;
  created_at?: string;
  msg_type?:
    | "normal"
    | "reply"
    | "announcement"
    | "routing"
    | "permission"
    | "elicitation"
    | "auth_required"
    | "task_claim_confirmation"
    | "forward"
    | "notification"
    | "imported";
  /** The message this one replies to. Wire name is `reply_to_msg_id` on every
   *  server path (REST DTO + WS frames) — the DB column `in_reply_to_msg_id`
   *  never crosses the API boundary. */
  reply_to_msg_id?: string | null;
  /** Top-level discussion root for replies; absent/null on root messages and
   *  older gateway frames. */
  thread_root_msg_id?: string | null;
  files?: FileInfo[];
  file_ids?: string[];
  mentions?: MessageMention[];
  is_deleted?: boolean;
  is_partial?: boolean;
  error?: string | null;
  /** Structured payload for system messages (ACP approval / auth cards, etc.). */
  content_data?:
    | PermissionContentData
    | AuthRequiredContentData
    | ElicitationContentData
    | Record<string, unknown>
    | null;
  /** Resource-context bundle the sender attached (docs/design/RESOURCE_CONTEXT.md).
   *  Rendered as context chips under the message. */
  context_bundle?: {
    origin?: string;
    from?: { type?: string; id?: string } | null;
    items?: Array<{
      verb: string;
      label: string;
      kind: string;
      params?: unknown;
    }>;
  } | null;
  /** Persisted agent-step summary used to decide whether Details exists without
   *  eagerly loading the full trace timeline. Older/live frames may omit it. */
  trace_count?: number;
  trace_has_failure?: boolean;
  _streaming?: boolean;
  /** Canonical live lifecycle events retained until durable REST replay arrives. */
  _trace_events?: TraceEvent[];
  /** Client-only: lifecycle of an outgoing message the server hasn't confirmed.
   *  "sending" = a retry is in flight; "failed" = the send failed and is retryable.
   *  Absent on normal (server-confirmed) messages. Never sent to the server. */
  _status?: "sending" | "failed";
  /** Client-only: the original send arguments, kept on a failed message so it can
   *  be re-sent verbatim (mentions, attachments, reply target, session route). */
  _sendParams?: TurnPolicy & {
    content: string;
    mention_ids?: string[];
    mention_names?: string[];
    file_ids?: string[];
    reply_to_msg_id?: string;
    session_id?: string;
    context_bundle?: unknown;
  };
}

export interface MemberItem {
  member_id: string;
  member_type: string;
  /** 'active' (joined) or 'pending' (invited, not yet accepted). */
  status?: string;
  role?: string;
  username?: string;
  display_name?: string;
  avatar_url?: string | null;
  /** Longer self-description for the profile hovercard (users: bio; bots: description). */
  bio?: string | null;
  /** Short presence line (Slack-style custom status). */
  status_text?: string | null;
  status_emoji?: string | null;
  /** When the status was last written (RFC 3339). Powers "updated 3m ago"; carried
   *  in channel.members and the member_updated frame. */
  status_updated_at?: string | null;
  /** Users: live browser connection subscribed to this channel; bots: connector liveness. */
  is_online?: boolean | null;
  /** Bots only: connector-reported "agent accepts audio prompts" (policy AND
   *  promptCapabilities.audio). null = unknown (never connected) — treat as false. */
  can_receive_audio?: boolean | null;
  /** Pending bot-owner approval context. */
  requested_cwd?: string | null;
  requested_additional_dirs?: string[];
}

export interface BotItem {
  bot_id: string;
  username: string;
  display_name?: string;
  intro?: string;
  avatar_url?: string;
  scope?: "private" | "friend" | "everyone";
  binding_type?: string;
  /** Which ACP agent this bot was registered for (legacy short name or ACP
   *  registry id). Set at creation and returned by GET /bots — the desktop
   *  connector setup must read it rather than re-defaulting, or it renders a
   *  config for the wrong agent. */
  bridge_provider?: string;
  /** Live: a connector bridge is bound right now (from the registry). */
  is_online?: boolean;
  /** Admin kill-switch: the bot is disabled and cannot connect. */
  is_disabled?: boolean;
  /** Whether the caller (admin or owner) may manage this bot. */
  can_manage?: boolean;
  /** Longer self-description ("information"). */
  description?: string | null;
  /** Short presence line, set by a manager or the bot itself. */
  status_text?: string | null;
  status_emoji?: string | null;
  status_updated_at?: string | null;
  /** Scheduled self-refresh config (manager-only; prompt redacted for others). */
  status_auto_update?: boolean;
  status_update_prompt?: string | null;
  status_update_interval_minutes?: number | null;
  external_processor?: boolean;
  processor_name?: string | null;
  processor_privacy_url?: string | null;
  processor_data_use?: string | null;
  processor_policy_version?: string;
  created_by?: string | null;
  visibility?: "public" | "friends" | "private";
  friend_policy?: "open" | "require_approval" | "disabled";
  invite_policy?: "open" | "require_approval";
}

