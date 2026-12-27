import { apiJson } from "./client";

export enum HostLifecycle {
  Active = "active",
  Disabled = "disabled",
  Revoked = "revoked",
}

export enum BotHostBindingStatus {
  Active = "active",
  Standby = "standby",
  Disabled = "disabled",
}

export enum PairingState {
  Pending = "pending",
  Redeemed = "redeemed",
  Expired = "expired",
  Revoked = "revoked",
}

export enum ConnectionState {
  Unknown = "unknown",
  Offline = "offline",
  Online = "online",
}

export interface BindingState {
  status: BotHostBindingStatus;
  lifecycle?: HostLifecycle;
  connection_state?: ConnectionState;
  disconnected_at?: string | null;
  revoked_at?: string | null;
}

export function isActiveBinding(item: BindingState) {
  return item.status === BotHostBindingStatus.Active && !item.revoked_at &&
    (item.lifecycle == null || item.lifecycle === HostLifecycle.Active);
}

export async function setHostDisabled(hostId: string, isDisabled: boolean) {
  await apiJson(`/me/hosts/${hostId}`, { method: "PATCH", body: JSON.stringify({ is_disabled: isDisabled }) });
}

export async function disableHostBinding(botId: string, hostId: string) {
  await apiJson(`/bots/${botId}/hosts/${hostId}/disable`, { method: "POST" });
}

/** Mirrors `server/src/api/hosts.rs::list_my_hosts` binding item. */
export interface BotHostBinding {
  binding_id: string;
  bot_id: string;
  bot_uri: string;
  username: string;
  display_name: string | null;
  avatar_url: string | null;
  agent_type: string;
  status: BotHostBindingStatus;
  root_scope: unknown | null;
}

/** Mirrors `server/src/api/hosts.rs::list_my_hosts` host item. */
export interface Host {
  host_id: string;
  uri: string;
  device_name: string;
  credential_prefix: string | null;
  status: HostLifecycle;
  connection_state?: ConnectionState;
  disconnected_at?: string | null;
  connector_version: string | null;
  capabilities: Record<string, unknown> | null;
  allowed_roots: unknown[];
  last_seen_at: string | null;
  connected_at: string | null;
  created_at: string;
  updated_at: string;
  revoked_at: string | null;
  bindings: BotHostBinding[];
}

/** GET /api/v1/me/hosts — list the signed-in user's hosts and bound bots. */
export async function listMyHosts(): Promise<Host[]> {
  const result = await apiJson<{ hosts: Host[] }>("/me/hosts");
  return result.hosts ?? [];
}

/** DELETE /api/v1/me/hosts/:host_id — revoke and remove an owned device. */
export async function deleteMyHost(hostId: string): Promise<void> {
  await apiJson(`/me/hosts/${hostId}`, { method: "DELETE" });
}

/** POST /api/v1/bots/:bot_id/hosts/:host_id/reconnect */
export async function reconnectHost(
  botId: string,
  hostId: string,
): Promise<void> {
  await apiJson(`/bots/${botId}/hosts/${hostId}/reconnect`, {
    method: "POST",
  });
}

export interface RebindHostBotPayload {
  bot_id: string;
  agent_type?: string;
  root_scope?: unknown | null;
}

/** POST /api/v1/me/hosts/:host_id/bindings — bind or activate a bot on a host. */
export async function rebindHostBot(
  hostId: string,
  payload: RebindHostBotPayload,
): Promise<{
  binding_id: string;
  bot_id: string;
  host_id: string;
  agent_type: string;
  status: BotHostBindingStatus;
  root_scope: unknown | null;
}> {
  return apiJson(`/me/hosts/${hostId}/bindings`, {
    method: "POST",
    body: JSON.stringify(payload),
  });
}
