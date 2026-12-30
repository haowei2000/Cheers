import { useEffect, useMemo, useSyncExternalStore } from "react";
import { useAuthStore, authSessionGeneration } from "@/stores/authStore";
import { serverConfigRevision, subscribeServerConfig } from "@/lib/serverConfig";
import { ChannelRecovery } from "./channelRecovery";

export function useSubmissionRecovery(channel?: string) {
  const identity = useAuthStore((state) => `${state.user?.user_id ?? ""}:${authSessionGeneration()}:${Boolean(state.token)}:${state.sessionExpired}`);
  const server = useSyncExternalStore(subscribeServerConfig, serverConfigRevision, () => 0);
  const controller = useMemo(() => new ChannelRecovery(channel, { identity, server }), [channel, identity, server]);
  useEffect(() => controller.start(), [controller]);
  const state = useSyncExternalStore(controller.subscribe, controller.snapshot, controller.snapshot);
  const blocked = state.busy || state.active || Boolean(state.pending && state.editingID !== state.pending.id);
  return { ...state, blocked, controller };
}
export type SubmissionRecovery = ReturnType<typeof useSubmissionRecovery>;
