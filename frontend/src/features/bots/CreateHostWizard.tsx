import { useState } from "react";
import { useNavigate } from "react-router-dom";
import { useQuery } from "@tanstack/react-query";
import { queryClient } from "@/lib/queryClient";
import { messageOf } from "@/lib/notify";
import { isTauri } from "@/lib/serverConfig";
import { LocalHostSetup } from "@/features/desktop/LocalHostSetup";
import { createDm } from "@/api/channels";
import { useChatStore } from "@/stores/chatStore";
import { listAcpAgents, type HostPairing, type PairingGuidance } from "@/api/bots";
import { Dialog } from "@/components/ui/dialog";
import { Field } from "@/components/ui/field";
import { DropdownSelect } from "@/components/ui/dropdown-select";
import { Stepper } from "@/components/ui/stepper";
import { Button } from "@/components/ui/button";
import { Tip } from "@/components/ui/tip";
import type { BotItem } from "@/types";
import { useHostPairing } from "./useHostPairing";
import { PairingInstructions, useSecondsLeft } from "./PairingInstructions";

function botLabel(bot: BotItem) {
  return `${bot.display_name || bot.username} (@${bot.username})`;
}

export function CreateHostWizard({
  bots = [],
  initialBotId,
  initialStep = 0,
  initialPairing = null,
  initialGuidance = null,
  onClose = () => undefined,
  onDone,
}: {
  bots?: BotItem[];
  initialBotId?: string;
  initialStep?: 0 | 1;
  initialPairing?: HostPairing | null;
  initialGuidance?: PairingGuidance | null;
  onClose?: () => void;
  onDone: () => void;
}) {
  const desktop = isTauri();
  const [step, setStep] = useState<"local" | "select" | "connect">(
    initialStep === 1 ? "connect" : desktop ? "local" : "select",
  );
  const [botId, setBotId] = useState(initialBotId ?? bots[0]?.bot_id ?? "");
  const [agent, setAgent] = useState(initialPairing?.agent_type ?? "codex");
  const bot = bots.find(item => item.bot_id === botId);
  const catalog = useQuery({
    queryKey: ["acp", "agents"],
    queryFn: listAcpAgents,
    enabled: step !== "local",
  }, queryClient);
  const agents = catalog.data ?? [];
  const selected = agents.find(item => item.id === agent);
  const flow = useHostPairing(step === "connect" && initialPairing?.bot_id === botId ? initialPairing : null);

  function finish() {
    onDone();
    onClose();
  }

  if (step === "local") {
    return <Dialog title="Connect bot and project" onClose={onClose} maxWidth="max-w-2xl">
      <LocalHostSetup
        bots={bots}
        initialBotId={botId}
        initialAgent={agent}
        onDone={finish}
        footerLeading={
          <Tip content="To run the agent on another computer, use a pairing code.">
            <Button action="switch" variant="ghost" onClick={() => setStep("select")} aria-label="Set up on another computer">Another computer</Button>
          </Tip>
        }
      />
    </Dialog>;
  }

  function mint() {
    if (!bot) return;
    setStep("connect");
    void flow.change({ botId, agent });
  }

  return (
    <Dialog title="Connect a device" onClose={finish} busy={flow.busy} maxWidth="max-w-2xl">
      <Stepper currentStep={step === "select" ? 0 : 1}
        steps={[initialBotId ? "Agent" : "Bot & agent", "Install & connect"]} />
      {step === "select" && (
        <div className="space-y-3">
          <Field label="Bot" error={!bots.length ? "Create a bot before connecting a device." : undefined}>
            {initialBotId ? <p>{bot ? botLabel(bot) : "Bot unavailable"}</p> : (
              <DropdownSelect ariaLabel="Bot" controlWidth="fill"
                label={bot ? botLabel(bot) : "Select bot"}
                value={botId} options={bots.map(b => ({ value: b.bot_id, label: botLabel(b) }))}
                onSelect={setBotId} />
            )}
          </Field>
          <Field label="Agent" hint="Choose the agent that will run on the other computer."
            error={catalog.error && `Couldn’t load agents. ${messageOf(catalog.error)}`}>
            <DropdownSelect ariaLabel="Agent" controlWidth="fill"
              label={selected?.name ?? (catalog.isLoading ? "Loading agents…" : "Select agent")}
              value={agent} options={agents.map(item => ({ value: item.id, label: item.name }))}
              onSelect={setAgent} />
          </Field>
          <div className="flex flex-wrap justify-end items-center gap-2">
            {desktop && <Button action="installHere" variant="secondary" onClick={() => setStep("local")} />}
            {catalog.error && <Button action="retry" onClick={() => void catalog.refetch()} loading={catalog.isFetching} />}
            <Button action="continue" onClick={mint} disabled={!bot || !selected} />
          </div>
        </div>
      )}
      {step === "connect" && (
        <ConnectionStep bot={bot} flow={flow} initialGuidance={initialGuidance} apiKeyVar={selected?.api_key_env}
          mint={mint} finish={finish}
          back={async () => { if (await flow.change()) setStep("select"); }} />
      )}
    </Dialog>
  );
}

const messages = {
  pending: "Waiting for this device to pair…",
  connecting: "Paired. Waiting for the connector to start on this device. If it stays offline, check the installation on that computer.",
  standby: "Paired as standby. Activate this device in Hosts to use it.",
  online: "This device is online.",
  offline: "This device went offline. Check the connector on that computer to reconnect.",
  unknown: "Unrecognized device status. Checking again…",
  revoked: "This pairing was revoked. Create a new code to try again.",
  missing: "This device is no longer listed. Checking again…",
};

function ConnectionStep({ bot, flow, mint, finish, back, initialGuidance, apiKeyVar }: {
  bot?: BotItem;
  flow: ReturnType<typeof useHostPairing>;
  mint: () => void;
  finish: () => void;
  back: () => void;
  initialGuidance: PairingGuidance | null;
  apiKeyVar?: string | null;
}) {
  const { pairing, phase, busy, error, checkFailed } = flow;
  const secondsLeft = useSecondsLeft(phase === "pending" ? pairing?.expires_at : undefined);
  const expired = phase === "pending" && secondsLeft <= 0;
  const canIssue = !phase || phase === "missing" || phase === "revoked" || phase === "pending";
  return <div className="space-y-3">
    <p className="text-regular font-medium">{bot ? botLabel(bot) : "Bot unavailable"}</p>
    {error && <p role="alert" className="text-compact text-danger-400">{error}</p>}
    <p role="status" className="text-regular text-content-secondary">
      {busy ? "Updating pairing code…" : checkFailed ? "Couldn’t check this device. Retrying automatically…"
        : expired ? "Code expired. Request a new code to continue." : phase ? messages[phase] : "No active code."}
    </p>
    {phase === "pending" && pairing && !expired && !busy && bot && (
      <PairingInstructions key={pairing.host_id} pairing={pairing} secondsLeft={secondsLeft}
        initialGuidance={initialGuidance} apiKeyVar={apiKeyVar} />
    )}
    <div className="flex flex-wrap gap-2 justify-end">
      <Button action="back" variant="ghost" onClick={back} disabled={busy}
        title={phase === "pending" ? "Go back and cancel this code" : "Back"} />
      {phase === "pending" && !expired && (
        <Button action="revoke" variant="secondary" onClick={() => void flow.change()} disabled={busy} />
      )}
      {canIssue && <Button action={pairing ? "replace" : "create"} onClick={mint} loading={busy} disabled={!bot}
        variant={phase === "pending" && !expired ? "secondary" : "primary"}
        aria-label={pairing ? "Replace pairing code" : "Create pairing code"}>New code</Button>}
      {phase === "online" && !checkFailed && bot && <OpenChat bot={bot} finish={finish} />}
      {!canIssue && <Button action="done" variant="secondary" onClick={finish} />}
    </div>
  </div>;
}

function OpenChat({ bot, finish }: { bot: BotItem; finish: () => void }) {
  const navigate = useNavigate();
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  async function open() {
    setBusy(true);
    try {
      const dm = await createDm({ target_bot_id: bot.bot_id });
      const chat = useChatStore.getState();
      chat.upsertChannel({ ...dm, peer_name: bot.display_name || bot.username });
      chat.selectChannel(dm.channel_id);
      finish();
      navigate("/chat");
    } catch (cause) {
      setError(messageOf(cause));
      setBusy(false);
    }
  }
  return <>
    {error && <p role="alert" className="text-compact text-danger-400">{error}</p>}
    <Button action="open" loading={busy} onClick={open} aria-label="Open chat with this bot">Open chat</Button>
  </>;
}
