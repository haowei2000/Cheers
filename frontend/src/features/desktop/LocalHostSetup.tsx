import { useState } from "react";
import { useNavigate } from "react-router-dom";
import { createChannelBotSession, setPrimaryChannelBotSession } from "@/api/sessionControl";
import { bustBotControls } from "@/features/chat/sessionControlsCache";
import { addRecentWorkspace } from "@/lib/recentWorkspaces";
import { createDm } from "@/api/channels";
import { preferredAgent, type AgentType } from "@/api/bots";
import { Button } from "@/components/ui/button";
import { DropdownSelect } from "@/components/ui/dropdown-select";
import { Field } from "@/components/ui/field";
import { HelpLabel } from "@/components/ui/help-text";
import { Input } from "@/components/ui/input";
import { pickFolder } from "@/lib/desktop";
import { messageOf } from "@/lib/notify";
import { useChatStore } from "@/stores/chatStore";
import type { BotItem } from "@/types";
import { AgentPicker } from "./AgentPicker";
import { prepareLocalHost, startLocalHost, type PreparedHost } from "./localHostConnection";

interface SetupProps {
  bots: BotItem[];
  initialBotId?: string;
  initialAgent?: AgentType;
  onRemote?: (botId: string, agent: AgentType) => void;
  onDone: () => void;
}

type Connection =
  | { phase: "idle" | "preparing"; host?: never }
  | { phase: "starting" | "saved" | "active" | "standby"; host: PreparedHost };

const statusText = {
  idle: "",
  preparing: "Checking the agent and saving your host…",
  starting: "Starting the host and checking its connection…",
  saved: "Configuration saved. Retry to start the connector.",
  active: "Host connected. Open chat to sign in to the agent if requested.",
  standby: "Another device runs this bot. Activate this Mac in Hosts before using its project.",
};

function useLocalSetup({ bots, initialBotId, initialAgent, onDone }: SetupProps) {
  const navigate = useNavigate();
  const [selection, setSelection] = useState({ botId: initialBotId, agent: initialAgent });
  const botId = selection.botId || bots[0]?.bot_id || "";
  const bot = bots.find(item => item.bot_id === botId);
  const agent = selection.agent ?? preferredAgent(bot);
  const [project, setProject] = useState<string | null>(null);
  const [connection, setConnection] = useState<Connection>({ phase: "idle" });
  const [busy, setBusy] = useState(false);
  const [chatSession, setChatSession] = useState<{ channelId: string; sessionId: string } | null>(null);
  const [error, setError] = useState<string | null>(null);

  function choose(botId: string, agent?: string) {
    if (busy || connection.host) return;
    setSelection({ botId, agent });
    setError(null);
  }

  async function perform(action: () => Promise<void>) {
    if (busy) return;
    setBusy(true);
    setError(null);
    try { await action(); }
    catch (cause) { setError(messageOf(cause)); }
    finally { setBusy(false); }
  }

  async function connect() {
    if (!bot) return;
    let host = connection.host;
    try {
      if (!host) {
        setSelection({ botId, agent });
        setConnection({ phase: "preparing" });
        host = await prepareLocalHost(bot.bot_id, agent, project);
      }
      setConnection({ phase: "starting", host });
      const phase = await startLocalHost(host);
      setConnection({ phase, host });
    } catch (cause) {
      setConnection(host ? { phase: "saved", host } : { phase: "idle" });
      throw cause;
    }
    if (project) addRecentWorkspace(project, bot.bot_id);
  }

  async function openChat() {
    if (!bot) return;
    const dm = await createDm({ target_bot_id: bot.bot_id });
    const target = chatSession ?? {
      channelId: dm.channel_id,
      sessionId: (await createChannelBotSession(dm.channel_id, bot.bot_id, project ? { cwd: project } : undefined)).session_id,
    };
    setChatSession(target);
    await setPrimaryChannelBotSession(target.channelId, bot.bot_id, target.sessionId);
    bustBotControls(target.channelId, bot.bot_id);
    useChatStore.getState().upsertChannel({ ...dm, peer_name: bot.display_name || bot.username });
    useChatStore.getState().selectChannel(dm.channel_id);
    finish("/chat");
  }

  function finish(path: string) {
    onDone();
    navigate(path);
  }

  return {
    botId, bot, agent, project, busy, error, choose, finish,
    phase: connection.phase, saved: !!connection.host,
    chooseProject: () => perform(async () => {
      const folder = await pickFolder();
      if (folder) setProject(folder);
    }),
    connect: () => perform(connect),
    openChat: () => perform(openChat),
  };
}

type Setup = ReturnType<typeof useLocalSetup>;

function SetupAction({ setup }: { setup: Setup }) {
  const { phase, busy, bot } = setup;
  if (phase === "standby") return <Button action="open" onClick={() => setup.finish("/fleet/hosts")} aria-label="Manage standby host" />;
  if (phase === "active") return <Button action="open" onClick={setup.openChat} loading={busy} disabled={!bot} aria-label="Open chat with this bot" />;
  return <Button action={setup.saved ? "retry" : "setup"} onClick={setup.connect} loading={busy}
    disabled={!bot || busy} aria-label="Connect bot and project on this Mac" />;
}

function LocalBotField({ setup, bots }: { setup: Setup; bots: BotItem[] }) {
  const { bot, busy, saved, botId, choose } = setup;
  return <Field label="Bot" hint="Connecting this Mac moves the current device to standby.">
    <DropdownSelect ariaLabel="Bot" controlWidth="fill" disabled={busy || saved}
      label={bot ? (bot.display_name || bot.username) : "Choose a bot"}
      value={botId} options={bots.map(item => ({ value: item.bot_id, label: item.display_name || item.username }))}
      onSelect={next => { if (next !== botId) choose(next); }} />
    {!bots.length && <Button action="create" variant="secondary" onClick={() => setup.finish("/fleet/bots")} aria-label="Create a bot in Fleet" />}
  </Field>;
}

/** Shared first-run flow for Bot creation and Fleet → Hosts. */
export function LocalHostSetup(props: SetupProps) {
  const setup = useLocalSetup(props);
  const { botId, agent, busy, saved, project, error } = setup;
  const { onRemote } = props;
  const status = statusText[setup.phase];
  return <div className="space-y-4">
    <LocalBotField setup={setup} bots={props.bots} />
    {saved ? <p className="text-body-secondary"><HelpLabel help="The agent selected for this host.">{agent}</HelpLabel></p> :
      <fieldset disabled={busy}><Field label="Agent">
        <AgentPicker allowCustom={false} value={agent} onPick={key => setup.choose(botId, key)} />
      </Field></fieldset>}
    <Field label="Project folder" hint="The selected folder becomes the default working directory and the scope of file access. You can also start with a new empty workspace.">
      <div className="flex min-w-0 items-center gap-2">
        <Input readOnly value={project ?? "New empty workspace"} aria-label="Project folder" />
        <Button action="choose" variant="secondary" disabled={busy || saved} onClick={setup.chooseProject} aria-label="Choose project folder" />
      </div>
    </Field>
    {status && <p className="text-body-secondary" role="status">{status}</p>}
    {error && <p className="text-body-error" role="alert">{error}</p>}
    <div className="flex flex-wrap items-center justify-between gap-2 pt-2">
      <div>{onRemote && !saved && (
        <Button action="switch" variant="ghost" disabled={busy} onClick={() => onRemote(botId, agent)}
          aria-label="Set up on another computer">Another computer</Button>
      )}</div>
      <SetupAction setup={setup} />
    </div>
  </div>;
}
