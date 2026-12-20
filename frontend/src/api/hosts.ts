import { apiJson } from "./client";

/** Machine lifecycle on `hosts` table (never mixed with binding status). */
export type HostStatus = "pending" | "active" | "disabled";

/** Bot-to-Host binding lifecycle on `bot_host_bindings` table. */
export type BotHostBindingStatus = "active" | "standby" | "disabled";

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
  status: HostStatus;
  connector_version: string | null;
  capabilities: Record<string, unknown> | null;
  allowed_roots: unknown[];
  last_seen_at: string | null;
  connected_at: string | null;
  created_at: string;
  updated_at: string;
  bindings: BotHostBinding[];
}

/** GET /api/v1/me/hosts — list the signed-in user's hosts and bound bots. */
export async function listMyHosts(): Promise<Host[]> {
  const result = await apiJson<{ hosts: Host[] }>("/me/hosts");
  return result.hosts ?? [];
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
