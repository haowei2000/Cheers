import { BotHostBindingStatus, HostLifecycle, PairingState } from "@/api/hosts";
import { useQuery } from "@tanstack/react-query";
import { queryClient } from "@/lib/queryClient";
import { useEffect, useReducer, useRef } from "react";
import {
  cancelHostPairing, createHost, listAcpAgents, observeHostPairing,
  type ConnectorHost, type HostPairing,
} from "@/api/bots";
import { messageOf } from "@/lib/notify";

export function useAgentCatalog() {
  return useQuery({ queryKey: ["acp", "agents"], queryFn: listAcpAgents }, queryClient);
}

type Observation = Pick<ConnectorHost, "host_id" | "revoked_at" | "online" | "status" | "lifecycle">;
type Phase = "disabled" | "expired" | "pending" | "connecting" | "standby" | "online" | "offline" | "unknown" | "revoked" | "missing";
type State = {
  pairing: HostPairing | null;
  phase: Phase | null;
  busy: boolean;
  error: string | null;
  checkFailed: boolean;
};
type Event =
  | { type: "begin" }
  | { type: "reset"; pairing: HostPairing | null }
  | { type: "error"; message: string }
  | { type: "observe"; hostId: string; hosts: Observation[] | null; pairingState?: PairingState | null };

export function initialPairingState(pairing: HostPairing | null): State {
  return { pairing, phase: pairing ? "pending" : null, busy: false, error: null, checkFailed: false };
}

function observe(host: Observation | undefined, previous: Phase | null, pairing?: PairingState | null): Phase {
  if (!host) {
    switch (pairing) {
      case PairingState.Pending: return "pending";
      case PairingState.Revoked: return "revoked";
      case PairingState.Expired: return "expired";
      default: return "missing";
    }
  }
  if (host.revoked_at || host.lifecycle === HostLifecycle.Revoked) return "revoked";
  if (host.lifecycle === HostLifecycle.Disabled) return "disabled";
  switch (host.status) {
    case BotHostBindingStatus.Disabled: return "disabled";
    case BotHostBindingStatus.Standby: return "standby";
    case BotHostBindingStatus.Active:
      if (host.online === true) return "online";
      if (host.online !== false) return "unknown";
      // connected_at can be set while only the control channel is up.
      return previous === "online" || previous === "offline" ? "offline" : "connecting";
    default:
      return "unknown";
  }
}

export function pairingReducer(state: State, event: Event): State {
  switch (event.type) {
    case "begin":
      return { ...state, busy: true, error: null };
    case "reset":
      return initialPairingState(event.pairing);
    case "error":
      return { ...state, busy: false, error: event.message };
    case "observe": {
      if (state.busy || state.pairing?.host_id !== event.hostId) return state;
      if (!event.hosts) return { ...state, checkFailed: true };
      const phase = observe(event.hosts.find(host => host.host_id === event.hostId), state.phase, event.pairingState);
      return { ...state, phase, checkFailed: false, error: phase === "pending" ? state.error : null };
    }
  }
}

export function useHostPairing() {
  const [state, dispatch] = useReducer(pairingReducer, null, initialPairingState);
  const locked = useRef(false);
  const { pairing, busy, phase } = state;
  const watch = !busy && phase !== "revoked" && phase !== "expired";
  useEffect(() => {
    if (!pairing || !watch) return;
    let cancelled = false;
    let timer: ReturnType<typeof setTimeout>;
    async function check(target: HostPairing) {
      const result = await observeHostPairing(target).catch(() => null);
      if (cancelled) return;
      dispatch({ type: "observe", hostId: target.host_id, hosts: result?.hosts ?? null, pairingState: result?.pairing_state });
      timer = setTimeout(() => void check(target), 3000);
    }
    void check(pairing);
    return () => { cancelled = true; clearTimeout(timer); };
  }, [pairing, watch]);

  // Serialize mutations. Mint from an explicit click, never an effect replay.
  async function change(next?: { botId: string; agent: string }) {
    if (locked.current) return false;
    locked.current = true;
    dispatch({ type: "begin" });
    try {
      if (pairing && phase === "pending") {
        await cancelHostPairing(pairing.bot_id, pairing.host_id);
      }
      dispatch({ type: "reset", pairing: null });
      if (next) {
        dispatch({ type: "begin" });
        const created = await createHost(next.botId, next.agent);
        if (created.bot_id !== next.botId || created.agent_type !== next.agent) {
          throw new Error("The returned code doesn’t match this bot and agent. Request a new code.");
        }
        dispatch({ type: "reset", pairing: created });
      }
      return true;
    } catch (error) {
      dispatch({ type: "error", message: messageOf(error) });
      return false;
    } finally {
      locked.current = false;
    }
  }

  return { ...state, change };
}
