import { QuickPanel } from "../../src/features/desktop/QuickPanel";
import { StrictMode, useEffect, useRef, useState } from "react";
import { createRoot } from "react-dom/client";
import "../../src/index.css";
import { useAuthStore } from "../../src/stores/authStore";
import { useSubmissionRecovery } from "../../src/lib/submissions/useSubmissionRecovery";
import { SubmissionRecoveryPanel } from "../../src/features/chat/SubmissionRecoveryPanel";
import { MessageComposer } from "../../src/features/chat/MessageComposer";
import { ForwardDialog } from "../../src/features/chat/ForwardDialog";
import { acknowledgeSubmissionContext } from "../../src/features/chat/submissionDraft";
import { toBundle, useContextPickStore, type ContextItem } from "../../src/features/chat/context/contextPick";
import { useTurnPolicy } from "../../src/features/chat/ComposerTurnPolicy";
import { TurnProfile } from "../../src/api/bots";
import { sendResourceInteraction } from "../../src/api/messages";
import { deleteAccount } from "../../src/api/auth";
import { applicationOutbox, submitComposer } from "../../src/lib/submissions/applicationSubmissions";
import { Button } from "../../src/components/ui/button";
import { ControlSizeProvider } from "../../src/components/ui/control-size";
import type { Message } from "../../src/types";

useAuthStore.getState().setAuth({ user_id: "viewer", username: "viewer", display_name: "Viewer", role: "member" }, "access-1");
const channel = "channel";
function Fixture() {
  const recovery = useSubmissionRecovery(channel);
  const turn = useTurnPolicy(channel, recovery.confirmation?.pending.policyOwner);
  const [messages, setMessages] = useState<Message[]>([]);
  const [forward, setForward] = useState(false);
  const applied = useRef(new Set<string>());
  const submittedContext = useRef<ContextItem[]>([]);
  useEffect(() => {
    const result = recovery.confirmation;
    if (!result || applied.current.has(result.pending.id)) return;
    applied.current.add(result.pending.id);
    setMessages((current) => [...current.filter((message) => message.msg_id !== result.message.msg_id), result.message]);
    acknowledgeSubmissionContext(result.pending, submittedContext.current);
    submittedContext.current = [];
  }, [recovery.confirmation]);
  return <ControlSizeProvider size="regular"><main className="w-full space-y-4">
    <div aria-label="Confirmed messages">{messages.map((message) => <p key={message.msg_id}>{message.content}</p>)}</div>
    <SubmissionRecoveryPanel recovery={recovery} />
    <button onClick={() => turn.change({ turn_profile: TurnProfile.Edit })}>Select edit policy</button>
    <output aria-label="Next policy">{turn.policy.turn_profile ?? "default"}</output>
    <MessageComposer channelId={channel} channelName="Test" sendDisabled={recovery.blocked}
      confirmation={recovery.confirmation} editRejected={recovery.editingID ? recovery.pending : undefined}
      onSend={async (content, ids, files, names, original, textOwner) => {
        submittedContext.current = useContextPickStore.getState().byChannel[channel] ?? [];
        const bundle = toBundle(submittedContext.current, channel);
        const result = await submitComposer(channel, content, { ...turn.policy, mention_ids: ids, mention_names: names, file_ids: files, ...(bundle ? { context_bundle: bundle } : {}) }, original, { textOwner, policyOwner: turn.owner });
        return result.pending;
      }} />
    <Button action="forward" onClick={() => setForward(true)} />
    {forward && <ForwardDialog source={{ source_channel_id: "source", items: [{ msg_id: "00000000-0000-4000-8000-000000000001" }] }} onClose={() => setForward(false)} />}
  </main></ControlSizeProvider>;
}
window.submissionUI = {
  addContext: (item: ContextItem) => useContextPickStore.getState().add(channel, item),
  context: () => useContextPickStore.getState().byChannel[channel] ?? [],
  pending: () => applicationOutbox().pending({ server: `${location.origin}/cheers/api/v1/`, account: "viewer", channel }),
  interact: () => sendResourceInteraction(channel, { v: 1, sourceUri: "cheers:desk/plan.md", sourceVersion: 1, surfaceId: "form", componentId: "submit", actionId: "apply", botId: "00000000-0000-4000-8000-000000000002", invocationId: "00000000-0000-4000-8000-000000000003", input: { value: "Exact input" } }),
  login: (account: string) => useAuthStore.getState().setAuth({ user_id: account, username: account, display_name: account, role: "member" }, "new-login-token"),
  user: () => useAuthStore.getState().user?.user_id,
  failErasure: () => { applicationOutbox().store.eraseAccount = async () => { throw new Error("Storage refused"); }; },
  delete: async () => { const result = await deleteAccount({ confirmation: "DELETE" }); if (!result.identityChanged) useAuthStore.getState().logout(); return result; },
};
export type SubmissionUIHarness = typeof window.submissionUI;
declare global { interface Window { submissionUI: {
  addContext(item: ContextItem): void;
  context(): ContextItem[];
  pending(): ReturnType<ReturnType<typeof applicationOutbox>["pending"]>;
  interact(): Promise<Message>;
  login(account: string): void;
  user(): string | undefined;
  failErasure(): void;
  delete(): ReturnType<typeof deleteAccount>;
} } }
createRoot(document.getElementById("root")!).render(<StrictMode>{location.search.includes("quick=1") ? <QuickPanel /> : <Fixture />}</StrictMode>);
