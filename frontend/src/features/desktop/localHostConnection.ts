import { BotHostBindingStatus, HostLifecycle, isActiveBinding } from "@/api/hosts";
import { cancelHostPairing, createHost, listConnectorHosts, redeemHostPairing, revokeConnectorHost, type AgentType, type RedeemedHostPairing } from "@/api/bots";
import { invokeDesktop } from "@/lib/desktop";
import type { DetectedAgent } from "./AgentPicker";

export interface PreparedHost {
  botId: string;
  hostId: string;
  name: string;
  configPath: string;
}

async function ensureAgent(agentType: AgentType, source: "local" | "paired") {
  const agents = await invokeDesktop<DetectedAgent[]>("detect_agents");
  const agent = agents.find((item) => item.key === agentType);
  // A remote pairing can carry a custom adapter absent from the local picker.
  if (!agent && source === "paired") return;
  if (!agent) throw new Error("Choose an available agent on this Mac");
  if (!agent.installed) {
    if (!agent.installable) throw new Error(`Install ${agent.label} before connecting this bot`);
    await invokeDesktop("install_agent", { key: agentType });
  }
}

async function saveHost(redeemed: RedeemedHostPairing, workspacePath: string | null): Promise<PreparedHost> {
  const name = `${redeemed.account_id}-${redeemed.host_id}`;
  const configPath = await invokeDesktop<string>("connector_write_onboarded", {
    accountId: redeemed.account_id,
    configToml: redeemed.config_toml,
    token: redeemed.credential,
    tokenFile: redeemed.credential_file,
    workspacePath,
    instanceName: name,
  });
  return { botId: redeemed.bot_id, hostId: redeemed.host_id, name, configPath };
}

/** Finish preflight before creating credentials; return the saved host for retries. */
export async function prepareLocalHost(botId: string, agentType: AgentType, workspacePath: string | null): Promise<PreparedHost> {
  await ensureAgent(agentType, "local");
  const pairing = await createHost(botId, agentType, "Cheers Desktop");
  const redeemed = await redeemHostPairing(pairing.pairing_code, "Cheers Desktop").catch(async error => {
    // A lost response can race a successful redemption. Cancel only an unused code.
    await cancelHostPairing(botId, pairing.host_id).catch(() => undefined);
    throw error;
  });
  try {
    return await saveHost(redeemed, workspacePath);
  } catch (error) {
    // This host never became usable. Revoke the allocated credential before a
    // fresh attempt; do not leave an invisible active host behind.
    await revokeConnectorHost(botId, redeemed.host_id);
    throw error;
  }
}

async function startConnector(host: PreparedHost) {
  const instances = await invokeDesktop<{ name: string; running: boolean }[]>("connector_list");
  if (!instances.some((item) => item.name === host.name && item.running)) {
    await invokeDesktop("connector_start", { name: host.name, configPath: host.configPath });
  }
}

// Keep the redeemed credential in this dialog's memory only until the native
// writer saves it. A failed launch retries the saved config, never the code.
// The person pairing another user's bot may not have permission to list hosts.
export type PairingProgress =
  | { stage: "save"; redeemed: RedeemedHostPairing }
  | { stage: "start"; host: PreparedHost };

export async function connectPairedHost(
  input: string | PairingProgress,
  checkpoint: (step: PairingProgress) => void,
) {
  if (typeof input === "string") {
    input = { stage: "save", redeemed: await redeemHostPairing(input, "Cheers Desktop") };
    checkpoint(input);
  }
  if (input.stage === "save") {
    await ensureAgent(input.redeemed.agent_type, "paired");
    input = { stage: "start", host: await saveHost(input.redeemed, null) };
    checkpoint(input);
  }
  await startConnector(input.host);
}

export async function startLocalHost(host: PreparedHost): Promise<"active" | "standby"> {
  await startConnector(host);
  for (let attempt = 0; attempt < 10; attempt++) {
    const hosts = await listConnectorHosts(host.botId);
    const target = hosts.find(item => item.host_id === host.hostId && !item.revoked_at);
    // Standby is a binding role. Only the active host can have a live bridge.
    if (target?.lifecycle === HostLifecycle.Disabled || target?.status === BotHostBindingStatus.Disabled) {
      throw new Error("The device or its bot binding is disabled. Manage it in Hosts.");
    }
    if (target?.status === BotHostBindingStatus.Standby) return "standby";
    if (target && isActiveBinding(target) && target.online === true) return "active";
    await new Promise((resolve) => setTimeout(resolve, 1000));
  }
  throw new Error("The host is saved but has not connected yet. Retry to check it again, or inspect it in Hosts.");
}
