import { useState } from "react";
import { useNavigate } from "react-router-dom";
import { messageOf } from "@/lib/notify";
import { isTauri } from "@/lib/serverConfig";
import { LocalHostSetup } from "@/features/desktop/LocalHostSetup";
import { createDm } from "@/api/channels";
import { useChatStore } from "@/stores/chatStore";
import { preferredAgent, type AcpAgentInfo } from "@/api/bots";
import { Dialog } from "@/components/ui/dialog";
import { Field } from "@/components/ui/field";
import { DropdownSelect } from "@/components/ui/dropdown-select";
import { Stepper } from "@/components/ui/stepper";
import { Button } from "@/components/ui/button";
import { ActionButton } from "@/components/icons/actions/action-button";
import type { BotItem } from "@/types";
import { useAgentCatalog, useHostPairing } from "./useHostPairing";
import { PairingInstructions, useSecondsLeft } from "./PairingInstructions";

function botLabel(bot: BotItem) {
  return `${bot.display_name || bot.username} (@${bot.username})`;
}

interface WizardProps {
  bots: BotItem[];
  initialBotId?: string;
  onClose: () => void;
  onDone: () => void;
}

type Choice = { botId: string; agent: string };
type Flow = ReturnType<typeof useHostPairing>;

export function CreateHostWizard({ bots, initialBotId, onClose, onDone }: WizardProps) {
  const [step, setStep] = useState<"local" | "select" | "connect">(isTauri() ? "local" : "select");
  const [choice, setChoice] = useState<Choice>(() => {
    const bot = initialBotId ? bots.find(item => item.bot_id === initialBotId) : bots[0];
    return { botId: initialBotId ?? bot?.bot_id ?? "", agent: preferredAgent(bot) };
  });
  const flow = useHostPairing();

  function finish() {
    onDone();
    onClose();
  }

  if (step === "local") {
    return <Dialog title="Connect bot and project" onClose={onClose} maxWidth="max-w-2xl">
      <LocalHostSetup bots={bots} initialBotId={choice.botId} initialAgent={choice.agent} onDone={finish}
        onRemote={(botId, agent) => { setChoice({ botId, agent }); setStep("select"); }} />
    </Dialog>;
  }

  function mint() {
    setStep("connect");
    void flow.change(choice);
  }

  const bot = bots.find(item => item.bot_id === choice.botId);
  return (
    <Dialog title="Connect a device" onClose={finish} busy={flow.busy} maxWidth="max-w-2xl">
      <Stepper currentStep={step === "select" ? 0 : 1} steps={["Bot & agent", "Install & connect"]} />
      {step === "select"
        ? <Selection bots={bots} bot={bot} choice={choice} onChange={setChoice} mint={mint}
            local={() => setStep("local")} />
        : <ConnectionStep bot={bot} flow={flow} agent={choice.agent} mint={mint} finish={finish}
            back={async () => { if (await flow.change()) setStep("select"); }} />}
    </Dialog>
  );
}

function Selection({ bots, bot, choice, onChange, mint, local }: {
  bots: BotItem[];
  bot?: BotItem;
  choice: Choice;
  onChange: (choice: Choice) => void;
  mint: () => void;
  local: () => void;
}) {
  const catalog = useAgentCatalog();
  const agents = catalog.data ?? [];
  const selected = agents.find(item => item.id === choice.agent);
  function selectBot(botId: string) {
    if (botId === choice.botId) return;
    onChange({ botId, agent: preferredAgent(bots.find(item => item.bot_id === botId)) });
  }
  return <div className="space-y-3">
    <Field label="Bot" error={!bots.length ? "Create a bot before connecting a device." : undefined}>
      <DropdownSelect ariaLabel="Bot" controlWidth="fill" label={bot ? botLabel(bot) : "Select bot"}
        value={choice.botId} options={bots.map(b => ({ value: b.bot_id, label: botLabel(b) }))}
        onSelect={selectBot} />
    </Field>
    <AgentField catalog={catalog} selected={selected} onChange={agent => onChange({ ...choice, agent })} />
    <div className="flex flex-wrap justify-end items-center gap-2">
      {isTauri() && <Button action="installHere" variant="secondary" onClick={local} />}
      <Button action="continue" onClick={mint} disabled={!bot || !selected} />
    </div>
  </div>;
}

function AgentField({ catalog, selected, onChange }: {
  catalog: ReturnType<typeof useAgentCatalog>;
  selected?: AcpAgentInfo;
  onChange: (agent: string) => void;
}) {
  const agents = catalog.data ?? [];
  if (catalog.isLoading) return <p role="status">Loading agents…</p>;
  const unavailable = !agents.length;
  const error = catalog.error ? messageOf(catalog.error) : "No agents are available.";
  return <Field label="Agent" hint="Choose the agent that will run on the other computer."
    error={unavailable && error}>
    <DropdownSelect ariaLabel="Agent" controlWidth="fill"
      label={selected ? selected.name : "Select agent"}
      value={selected?.id ?? ""} options={agents.map(item => ({ value: item.id, label: item.name }))}
      onSelect={onChange} />
    {unavailable && <ActionButton action="retry" context="recovery" onClick={() => void catalog.refetch()} loading={catalog.isFetching} />}
  </Field>;
}

const messages = {
  disabled: "This device or its bot binding is disabled. Manage it in Hosts.",
  expired: "Code expired. Request a new code to continue.",
  pending: "Waiting for this device to pair…",
  connecting: "Paired. Waiting for the connector to start on this device. If it stays offline, check the installation on that computer.",
  standby: "Paired as standby. Activate this device in Hosts to use it.",
  online: "This device is online.",
  offline: "This device went offline. Check the connector on that computer to reconnect.",
  unknown: "Unrecognized device status. Checking again…",
  revoked: "This pairing was revoked. Create a new code to try again.",
  missing: "This device is no longer listed. Checking again…",
};

function pendingCode({ bot, flow, agent }: ConnectionProps) {
  const { pairing } = flow;
  if (flow.phase !== "pending" || !pairing || flow.busy) return null;
  if (pairing.bot_id !== bot?.bot_id || pairing.agent_type !== agent) return null;
  return pairing;
}

function connectionStatus(flow: Flow, seconds: number) {
  if (flow.busy) return "Updating pairing code…";
  if (flow.checkFailed) return "Couldn’t check this device. Retrying automatically…";
  if (flow.phase === "pending" && !seconds) return "Code expired. Request a new code to continue.";
  return flow.phase ? messages[flow.phase] : "No active code.";
}

interface ConnectionProps {
  bot?: BotItem;
  flow: Flow;
  agent: string;
  mint: () => void;
  finish: () => void;
  back: () => void;
}

export function ConnectionStep(props: ConnectionProps) {
  const { bot, flow, agent, back } = props;
  const { busy, error } = flow;
  const pairing = pendingCode(props);
  const seconds = useSecondsLeft(pairing?.expires_at);
  const pending = seconds > 0;
  return <div className="space-y-3">
    <p className="text-regular font-medium">{bot ? botLabel(bot) : "Bot unavailable"}</p>
    {error && <p role="alert" className="text-compact text-danger-400">{error}</p>}
    <p role="status" className="text-regular text-content-secondary">{connectionStatus(flow, seconds)}</p>
    {pending && !flow.checkFailed && pairing &&
      <PairingInstructions key={pairing.host_id} pairing={pairing} secondsLeft={seconds} agent={agent} />}
    <div className="flex flex-wrap gap-2 justify-end">
      <Button action="back" variant="ghost" onClick={back} disabled={busy}
        title={pending ? "Go back and cancel this code" : "Back"} />
      <ConnectionActions {...props} pending={pending} />
    </div>
  </div>;
}

function ConnectionActions({ flow, pending, bot, mint, finish }: ConnectionProps & { pending: boolean }) {
  if ([null, "pending", "missing", "revoked", "expired"].includes(flow.phase)) {
    return <>
      {pending && <Button action="revoke" variant="secondary" onClick={() => void flow.change()} disabled={flow.busy} />}
      <Button action={flow.pairing ? "replace" : "create"} onClick={mint} loading={flow.busy} disabled={!bot}
        variant={pending ? "secondary" : "primary"}
        aria-label={flow.pairing ? "Replace pairing code" : "Create pairing code"}>New code</Button>
    </>;
  }
  return <>
    {flow.phase === "online" && !flow.checkFailed && bot && <OpenChat bot={bot} finish={finish} />}
    <Button action="done" variant="secondary" onClick={finish} />
  </>;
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
