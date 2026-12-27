import type { BindingState, PairingState } from "./hosts";
import { apiJson } from "./client";
import type { BotItem } from "@/types";

export enum TurnState {
  Queued = "queued",
  Accepted = "accepted",
  Running = "running",
  Completed = "completed",
  Failed = "failed",
  Cancelled = "cancelled",
}

export enum TurnOrigin {
  User = "user",
  Bot = "bot",
  Scheduled = "scheduled",
  Autonomous = "autonomous",
  System = "system",
}

export enum TurnProfile {
  Default = "default",
  ReadOnly = "read_only",
  Edit = "edit",
  Custom = "custom",
}

export type TurnPermissions = Partial<Record<BotPermission, PermissionEffect>>;

export type TurnPolicy =
  | { turn_profile?: TurnProfile.Default | TurnProfile.ReadOnly | TurnProfile.Edit; turn_permissions?: never }
  | { turn_profile: TurnProfile.Custom; turn_permissions: TurnPermissions };

export interface BotTurn {
  turn_id: string;
  task_id: string;
  bot_id: string;
  channel_id: string;
  session_id: string | null;
  execution_id: string | null;
  host_id: string | null;
  chain_id: string | null;
  trigger_msg_id: string;
  placeholder_msg_id: string;
  initiator_user_id: string | null;
  origin: TurnOrigin;
  profile: TurnProfile;
  permissions: TurnPermissions;
  state: TurnState;
  accepted_at: string | null;
  started_at: string | null;
  terminal_committed_at: string | null;
  stop_reason: string | null;
}

export function getBotTurn(botId: string, turnId: string): Promise<BotTurn> {
  return apiJson<BotTurn>(`/bots/${encodeURIComponent(botId)}/turns/${encodeURIComponent(turnId)}`);
}

export async function listBots(): Promise<BotItem[]> {
  return apiJson<BotItem[]>("/bots");
}

/** ACP agent id for host presets: legacy short names (`claude`/`codex`/
 *  `opencode`/`generic`) or an ACP registry id (`gemini`, `cline`, …). */
export type AgentType = string;

export function preferredAgent(bot?: BotItem) {
  const id = bot?.bridge_provider;
  return id && id !== "generic" && id !== "acp" ? id : "codex";
}

export interface AcpAgentInfo {
  id: string;
  name: string;
  version?: string;
  package?: string;
  command?: string;
  args?: string[];
  /** Env var for headless API-key auth, when the agent supports one. */
  api_key_env?: string | null;
  source: string;
  installable: boolean;
}

/** Catalog of agents Cheers can quick-configure (builtins + registry npx). */
export async function listAcpAgents(): Promise<AcpAgentInfo[]> {
  const res = await apiJson<{ agents: AcpAgentInfo[] }>("/acp/agents");
  return res.agents ?? [];
}

export interface CreateBotInput {
  username: string;
  display_name?: string;
}

export async function createBot(input: CreateBotInput): Promise<BotItem> {
  return apiJson<BotItem>("/bots", {
    method: "POST",
    body: JSON.stringify(input),
  });
}

export interface IssuedToken {
  bot_id: string;
  token: string;
  token_prefix: string;
  note?: string;
}

/** Transitional remote-MCP bootstrap token. Not valid for Agent Bridge. */
/** Admin/owner kill-switch: disable the bot + kick its live connector. */
export async function disableBot(botId: string): Promise<void> {
  await apiJson(`/bots/${botId}/disable`, { method: "POST" });
}

/** Re-enable a disabled bot (admin/owner). */
export async function enableBot(botId: string): Promise<void> {
  await apiJson(`/bots/${botId}/enable`, { method: "POST" });
}

/** Admin/owner: permanently delete a bot (kicks its connector, cascades its data). */
export async function deleteBot(botId: string): Promise<void> {
  await apiJson(`/bots/${botId}`, { method: "DELETE" });
}

/** Manager-editable bot identity + status + scheduled-self-update config. Omit a key
 *  to leave it unchanged; send "" to clear a text field. */
export interface UpdateBotProfileInput {
  display_name?: string | null;
  description?: string | null;
  intro?: string | null;
  status_text?: string | null;
  status_emoji?: string | null;
  status_auto_update?: boolean;
  status_update_prompt?: string | null;
  status_update_interval_minutes?: number | null;
  external_processor?: boolean;
  processor_name?: string | null;
  processor_privacy_url?: string | null;
  processor_data_use?: string | null;
  processor_policy_version?: string | null;
}

/** PATCH /bots/:id/profile — owner/admin edits identity, status, and the schedule. */
export async function updateBotProfile(
  botId: string,
  input: UpdateBotProfileInput
): Promise<void> {
  await apiJson(`/bots/${botId}/profile`, {
    method: "PATCH",
    body: JSON.stringify(input),
  });
}

export async function issueBotToken(botId: string): Promise<IssuedToken> {
  return apiJson<IssuedToken>(`/bots/${botId}/token`, { method: "POST" }, { recentAuth: "auto", actionClass: "bot_token_issue" });
}

/** POST /bots/:id/status/refresh — owner/admin triggers the agent to update its own
 *  status now (runs the bot's status_update_prompt via the normal prompt path). */
export async function refreshBotStatus(
  botId: string
): Promise<{ ok: boolean; channel_id: string; msg_id: string }> {
  return apiJson(`/bots/${botId}/status/refresh`, { method: "POST" });
}

export interface BotStatus {
  bot_id: string;
  /** Admin kill-switch flag (distinct from live connectivity). */
  is_disabled: boolean;
  is_online: boolean;
  connection_status?: string;
  /** Live truth from the connection registry: a connector is bound right now. */
  bridge_connected?: boolean;
  /** Control bridge timeline anchors from bot_connection_events (RFC 3339). */
  last_connected_at?: string | null;
  last_disconnected_at?: string | null;
  /** Owner/admin-only count of pending hosts; null otherwise. */
  pending_host_count?: number | null;
  /** Current status line (mirrors the profile) — lets a poller detect a fresh write. */
  status_text?: string | null;
  status_emoji?: string | null;
  /** When the status was last written (RFC 3339); newer than a captured "before"
   *  value means the agent has responded to a manual refresh. */
  status_updated_at?: string | null;
}

export async function getBotStatus(botId: string): Promise<BotStatus> {
  return apiJson<BotStatus>(`/bots/${botId}/status`);
}

export type McpDeliveryMode = "acp" | "direct" | "gateway";

export interface McpDeliveryReport {
  modes: McpDeliveryMode[];
  mode: McpDeliveryMode;
  reason: string;
}

export interface ConnectorHost extends BindingState {
  host_id: string;
  binding_id?: string;
  device_name: string;
  agent_type: string;
  credential_prefix: string;
  online: boolean;
  connector_version?: string | null;
  capabilities?: Record<string, unknown> | null;
  last_seen_at?: string | null;
  connected_at?: string | null;
  credential_rotated_at: string;
  created_at: string;
  revoked_at?: string | null;
  mcp_connection_state: "unconfigured" | "action_required" | "authorizing" | "connected" | "refresh_failed" | "revoked";
  mcp_state_updated_at?: string | null;
  mcp_connected_at?: string | null;
  mcp_last_seen_at?: string | null;
  /** How the Agent reaches Cheers MCP, as the connector last reported it. Absent
   *  for connectors older than 0.1.58. */
  mcp_delivery?: McpDeliveryReport | null;
  /** The Gateway's verdict on whether this Agent build picks up renewed tokens
   *  in `direct` delivery; null until it has been tested. */
  mcp_header_refresh?: boolean | null;
  mcp_header_refresh_agent?: string | null;
  mcp_header_refresh_at?: string | null;
  agent_profile?: {
    id: string;
    display_name: string;
    login_hint: string;
    verified_version_range?: string | null;
  };
}

export async function observeHostPairing(pairing: HostPairing) {
  const params = new URLSearchParams({ pairing_id: pairing.pairing_id });
  return apiJson<{ hosts: ConnectorHost[]; pairing_state: PairingState | null }>(
    `/bots/${pairing.bot_id}/hosts?${params}`
  );
}

export async function listConnectorHosts(botId: string): Promise<ConnectorHost[]> {
  const result = await apiJson<{ hosts: ConnectorHost[] }>(
    `/bots/${botId}/hosts`
  );
  return result.hosts ?? [];
}

export interface HostRepository {
  path: string;
  branch?: string | null;
}

export async function listHostRepositories(
  botId: string,
  hostId: string,
): Promise<{ repositories: HostRepository[]; default_cwd?: string | null; git_ops?: string | null }> {
  return apiJson(`/bots/${botId}/hosts/${hostId}/repositories`);
}

export type McpCheckStatus = "pass" | "warn" | "fail" | "skip";

export interface McpCheck {
  id: string;
  label: string;
  status: McpCheckStatus;
  summary: string;
  detail?: string;
  hint?: string;
  /** When the evidence behind this verdict was recorded (RFC 3339). */
  observed_at?: string;
}

export interface McpCheckLayer {
  id: "gateway" | "host" | "agent";
  title: string;
  status: McpCheckStatus;
  checks: McpCheck[];
}

export interface McpCheckReport {
  status: McpCheckStatus;
  checked_at: string;
  layers: McpCheckLayer[];
}

/** The three-layer Cheers MCP check for one host: the address agents are given,
 *  whether the host can run sessions, and what the agent's MCP client actually did.
 *  Read-only, so it is safe to repeat. */
export async function checkHostMcp(botId: string, hostId: string): Promise<McpCheckReport> {
  return apiJson(`/bots/${botId}/hosts/${hostId}/mcp-check`);
}

export async function activateConnectorHost(botId: string, hostId: string): Promise<void> {
  await apiJson(`/bots/${botId}/hosts/${hostId}/activate`, { method: "POST" }, { recentAuth: "auto", actionClass: "host_activation" });
}

export async function rotateTerminalCredential(
  botId: string,
  hostId: string
): Promise<{ credential: string; credential_prefix: string }> {
  return apiJson(`/bots/${botId}/hosts/${hostId}/credential`, { method: "POST" }, { recentAuth: "auto", actionClass: "host_credential_rotation" });
}

export async function reconnectConnectorHost(botId: string, hostId: string): Promise<void> {
  await apiJson(`/bots/${botId}/hosts/${hostId}/reconnect`, { method: "POST" });
}

/** Cancel only an unused code. A concurrent redemption must never revoke a live host. */
export async function cancelHostPairing(botId: string, hostId: string): Promise<void> {
  await apiJson(`/bots/${botId}/hosts/${hostId}/pairing`, { method: "DELETE" });
}

export async function revokeConnectorHost(botId: string, hostId: string): Promise<void> {
  await apiJson(`/bots/${botId}/hosts/${hostId}`, { method: "DELETE" });
}

export async function deleteHostRecord(botId: string, hostId: string): Promise<void> {
  await apiJson(`/bots/${botId}/hosts/${hostId}/record`, { method: "DELETE" });
}
// ── Host pairing + connector config ──────────────────────────────────

export interface Reachability {
  public_base: string;
  configured: boolean;
}

export interface HostPairing {
  pairing_code: string;
  pairing_id: string;
  bot_id: string;
  host_id: string;
  binding_id?: string;
  device_name: string;
  agent_type: string;
  status: PairingState.Pending;
  expires_at: string;
  ttl_secs: number;
  redeem_path: string;
  control_url: string;
  reachability: Reachability;
  live_pairings: number;
  note?: string;
}

/** Create a pending host and return its one-time pairing code. */
export async function createHost(
  botId: string,
  agentType: AgentType,
  deviceName?: string
): Promise<HostPairing> {
  return apiJson<HostPairing>(`/bots/${botId}/hosts`, {
    method: "POST",
    body: JSON.stringify({ agent_type: agentType, device_name: deviceName }),
  }, { recentAuth: "auto", actionClass: "host_pairing_issue" });
}

/** Result of redeeming a pairing code: a ready-to-run config plus the
 * one-time host credential and its relative credential file. */
export interface RedeemedHostPairing {
  bot_id: string;
  host_id: string;
  binding_id?: string;
  device_name: string;
  account_id: string;
  agent_type: string;
  credential: string;
  credential_prefix: string;
  credential_file: string;
  control_url: string;
  data_url: string;
  config_toml: string;
  reachability: Reachability;
  note?: string;
}

/** Redeem a pairing code (single-use; authenticated by the code itself, so
 * no bearer needed). Returns the generated config + host credential. */
export async function redeemHostPairing(
  pairingCode: string,
  deviceName?: string
): Promise<RedeemedHostPairing> {
  return apiJson<RedeemedHostPairing>("/hosts/redeem", {
    method: "POST",
    body: JSON.stringify({ pairing_code: pairingCode, device_name: deviceName }),
  });
}

export interface ConnectorDiscovery {
  public_base: string;
  configured: boolean;
  control_url: string;
  data_url: string;
  hint: string;
}

/** Where should a connector dial, and is an explicit public base configured? */
export async function getConnectorDiscovery(): Promise<ConnectorDiscovery> {
  return apiJson<ConnectorDiscovery>(`/ops/connector-discovery`);
}

export interface PairingGuidance {
  install_url: string;
  prompt_template: string;
  pairing_code_placeholder: string;
  note?: string;
}

/** Mode-1 prompt template (install URL baked in); client fills the code. */
export async function getPairingGuidance(): Promise<PairingGuidance> {
  return apiJson<PairingGuidance>(`/hosts/guidance`);
}

// ── Bot posture (the agent's session mode) ────────────────────────────────────
// docs/arch/ACP_EVENT_TAXONOMY.md.

/** Posture: the agent's session mode + the L0-allowed choices. */
export interface Posture {
  agent_type: string;
  /** Current desired mode (persisted override, else the preset default). */
  permission_mode: string | null;
  /** L0 allowed_modes; empty = the agent advertises its own (no envelope). */
  allowed_modes: string[];
}

/** One selectable value of an ACP session config option. */
export interface ConfigOptionValue {
  value: string;
  name: string;
  description?: string;
}

/** An ACP session config option the agent advertised (model / reasoning / mode…). */
export interface ConfigOption {
  id: string;
  name: string;
  description?: string;
  category?: string;
  type: string;
  currentValue: string;
  options: ConfigOptionValue[];
}

export interface BotPermissions {
  posture: Posture;
  /** Session config options: what the agent advertised + the owner's overrides. */
  config_options: {
    advertised: ConfigOption[];
    desired: Record<string, string>;
  };
}

/** Owner/admin: read the bot's posture + config options. */
export async function getBotPermissions(botId: string): Promise<BotPermissions> {
  return apiJson<BotPermissions>(`/bots/${botId}/permissions`);
}

/** Owner/admin: set the agent's posture mode (clamped by L0 allowed_modes). */
export async function setBotPosture(botId: string, permission_mode: string): Promise<void> {
  await apiJson(`/bots/${botId}/permissions/posture`, {
    method: "PUT",
    body: JSON.stringify({ permission_mode }),
  });
}

/** Owner/admin: set an ACP session config option (bot-level desired override,
 * applied per-session by the connector, clamped by L0 allowed_config_options). */
export async function setBotConfigOption(
  botId: string,
  config_id: string,
  value: string
): Promise<void> {
  await apiJson(`/bots/${botId}/permissions/config-option`, {
    method: "PUT",
    body: JSON.stringify({ config_id, value }),
  });
}

// ── Event-access matrix (INITIATE / SEE / RESPOND) ────────────────────────────
// docs/arch/ACP_EVENT_TAXONOMY.md — per (subject × event-class × capability)
// authorization, subject = channel role (with per-user overrides).

export type Capability = "initiate" | "see" | "respond";
export type SubjectKind = "role" | "user" | "group";

/** A selectable dynamic-group subject (friends / channel:<id> / workspace:<id>). */
export interface GroupRef {
  ref: string;
  label: string;
}

export interface EventRule {
  channel_id: string; // "" = bot-wide
  subject_kind: SubjectKind;
  subject_id: string; // role name | user_id | "*"
  event_class: string;
  capability: Capability;
  decision: "allow" | "deny";
  updated_by?: string | null;
  updated_at?: string;
  /** RFC3339 expiry; null/absent = permanent. */
  expires_at?: string | null;
  /** True when past expires_at: no longer enforced, listed until deleted/renewed. */
  expired?: boolean;
}

/** Effective decision for one (event × role) cell of the baseline matrix. */
export interface EffectiveDecision {
  allow: boolean;
  /** "rule" = a stored bot-wide grant decided it; "default" = membership default;
   *  "owner" = the bot owner's built-in privilege (not revocable by rules). */
  source: "default" | "rule" | "owner";
}

/** One row of the read-only effective-defaults matrix: an event with its per-role
 *  decision at bot-wide scope (before any channel / user / group override). */
export interface EffectiveCell {
  capability: Capability;
  event_class: string;
  roles: Record<string, EffectiveDecision>;
  /** The bot OWNER's own effective decision — Do/Answer are always allowed
   *  (owner privilege); View follows the same rules as everyone else. */
  bot_owner?: EffectiveDecision;
}

export interface EventAccess {
  rules: EventRule[];
  /** Read-only baseline: effective decision per (capability × event × role), bot-wide. */
  effective: EffectiveCell[];
  initiate_events: string[];
  see_events: string[];
  respond_events: string[];
  /** Selectable group subjects (friends / channel / workspace) for overrides. */
  groups: GroupRef[];
}

/** Owner/admin: read the event-access rules + the event vocabulary. */
export async function getEventAccess(botId: string): Promise<EventAccess> {
  return apiJson<EventAccess>(`/bots/${botId}/event-access`);
}

/** Owner/admin: upsert one (subject × event-class × capability) rule. */
export async function upsertEventRule(
  botId: string,
  rule: {
    channel_id?: string;
    subject_kind: SubjectKind;
    subject_id: string;
    event_class: string;
    capability: Capability;
    decision: "allow" | "deny";
    /** RFC3339 expiry in the future; omit for a permanent rule. */
    expires_at?: string;
  }
): Promise<void> {
  await apiJson(`/bots/${botId}/event-access`, {
    method: "PUT",
    body: JSON.stringify(rule),
  }, { recentAuth: "auto", actionClass: "policy_mutation" });
}

/** One row of the complete ACP event timeline (acp_event_log). */
export interface AcpEventRow {
  name: string;
  home: string;
  channel_id?: string | null;
  session_id?: string | null;
  payload?: unknown;
  created_at: string;
}

/** Owner/admin: read the bot's recent ACP events (everything it emitted). */
export async function getBotAcpEvents(
  botId: string,
  limit = 100
): Promise<{ events: AcpEventRow[] }> {
  return apiJson(`/bots/${botId}/acp-events?limit=${limit}`);
}

/** Owner/admin: delete one event-access rule (back to the membership default). */
export async function deleteEventRule(
  botId: string,
  q: {
    channel_id?: string;
    subject_kind: SubjectKind;
    subject_id: string;
    event_class: string;
    capability: Capability;
  }
): Promise<void> {
  const params = new URLSearchParams({
    subject_kind: q.subject_kind,
    subject_id: q.subject_id,
    event_class: q.event_class,
    capability: q.capability,
  });
  if (q.channel_id) params.set("channel_id", q.channel_id);
  await apiJson(`/bots/${botId}/event-access?${params.toString()}`, {
    method: "DELETE",
  }, { recentAuth: "auto", actionClass: "policy_mutation" });
}

// ── Bot-to-bot grants (dispatch / workspace_read; bot-subject rules) ───────────
// The dedicated management path for grants keyed on ANOTHER bot as subject, which the
// human role/user/group event-access matrix intentionally excludes. Each grant kind
// maps server-side to a distinct (event_class, capability); the client speaks the
// stable kind. Both default member-allow with deny-override.

/** An owner-manageable bot-subject grant kind. */
export type BotGrantKind = "dispatch" | "workspace_read";

/** One bot-to-bot grant rule (a bot-subject row of bot_event_access, tagged with the
 *  owner-facing grant kind). `subject_id` is the granted bot's id, or "*" (any bot). */
export interface BotGrant {
  channel_id: string; // "" = bot-wide
  subject_id: string; // bot_id | "*"
  grant: BotGrantKind;
  decision: "allow" | "deny";
  updated_by?: string | null;
  updated_at?: string;
  expires_at?: string | null;
  expired?: boolean;
}

/** A grant kind with its human label and member-allow default (for the UI). */
export interface BotGrantKindInfo {
  kind: BotGrantKind;
  /** User-friendly name shown by default. */
  label: string;
  /** Raw (event_class · capability) key — shown only in hover tooltips. */
  tech: string;
  default: "allow" | "deny";
}

/** A bot that may be named as a grant subject (a co-member of some shared channel). */
export interface BotGrantSubject {
  bot_id: string;
  label: string;
}

export interface BotGrants {
  grants: BotGrant[];
  grant_kinds: BotGrantKindInfo[];
  subjects: BotGrantSubject[];
}

/** Owner/admin: read this bot's bot-to-bot grants + the manageable kinds + candidate
 *  subject bots. */
export async function getBotGrants(botId: string): Promise<BotGrants> {
  return apiJson<BotGrants>(`/bots/${botId}/bot-grants`);
}

/** Owner/admin: upsert one bot-to-bot grant (allow / deny a subject bot for a kind). */
export async function upsertBotGrant(
  botId: string,
  grant: {
    channel_id?: string;
    subject_id: string; // bot_id | "*"
    grant: BotGrantKind;
    decision: "allow" | "deny";
    expires_at?: string;
  }
): Promise<void> {
  await apiJson(`/bots/${botId}/bot-grants`, {
    method: "PUT",
    body: JSON.stringify(grant),
  }, { recentAuth: "auto", actionClass: "capability_grant" });
}

/** Owner/admin: remove one bot-to-bot grant (back to the member-allow default). */
export async function deleteBotGrant(
  botId: string,
  q: { channel_id?: string; subject_id: string; grant: BotGrantKind }
): Promise<void> {
  const params = new URLSearchParams({ subject_id: q.subject_id, grant: q.grant });
  if (q.channel_id) params.set("channel_id", q.channel_id);
  await apiJson(`/bots/${botId}/bot-grants?${params.toString()}`, {
    method: "DELETE",
  }, { recentAuth: "auto", actionClass: "policy_mutation" });
}

// ── Bridge connection history ─────────────────────────────────────────────────

export interface BotConnectionEvent {
  stream: "control" | "data";
  event: "connected" | "disconnected";
  /** Disconnects only: closed | superseded | idle_timeout | protocol_error | write_failed | unbound. */
  reason?: string | null;
  connection_id?: string | null;
  created_at: string;
}

/** Recent bridge connect/disconnect history, newest first (persisted timeline
 * behind the live presence dot — includes WHY a connector went away). */
export async function listBotConnectionEvents(
  botId: string,
  limit = 50
): Promise<BotConnectionEvent[]> {
  const res = await apiJson<{ events: BotConnectionEvent[] }>(
    `/bots/${botId}/connection-events?limit=${limit}`
  );
  return res.events;
}

// ── Social Permissions / Policy ──────────────────────────────────────────────

export interface BotSocialPolicy {
  bot_id: string;
  visibility: "public" | "friends" | "private";
  friend_policy: "open" | "require_approval" | "disabled";
  invite_policy: "open" | "require_approval";
}

export async function getBotSocialPolicy(botId: string): Promise<BotSocialPolicy> {
  return apiJson<BotSocialPolicy>(`/bots/${botId}/social-policy`);
}

export async function updateBotSocialPolicy(
  botId: string,
  policy: Partial<Omit<BotSocialPolicy, "bot_id">>
): Promise<BotSocialPolicy> {
  return apiJson<BotSocialPolicy>(`/bots/${botId}/social-policy`, {
    method: "PUT",
    body: JSON.stringify(policy),
  });
}

export enum BotPermission {
  ChannelRead = "channel.read",
  ChannelWrite = "channel.write",
  MessagesWrite = "messages.write",
  FilesRead = "files.read",
  FilesWrite = "files.write",
  FilesDelete = "files.delete",
  WorkspaceRead = "workspace.read",
  MembershipWrite = "membership.write",
  ProfileWrite = "profile.write",
}

export enum PermissionEffect {
  Allow = "allow",
  Ask = "ask",
  Deny = "deny",
}

export interface BotMcpPolicy {
  bot_id: string;
  permissions: Partial<Record<BotPermission, PermissionEffect>>;
  defaults: Record<BotPermission, PermissionEffect>;
  approvable: BotPermission[];
}

export async function getBotMcpPolicy(botId: string): Promise<BotMcpPolicy> {
  return apiJson<BotMcpPolicy>(`/bots/${botId}/mcp-policy`);
}

export async function updateBotMcpPolicy(
  botId: string,
  permission: BotPermission,
  effect: PermissionEffect,
): Promise<BotMcpPolicy> {
  return apiJson<BotMcpPolicy>(`/bots/${botId}/mcp-policy`, {
    method: "PUT",
    body: JSON.stringify({ permission, effect }),
  });
}
