import { useAgentCatalog } from "./useHostPairing";
import { useEffect, useState } from "react";
import { notify } from "@/lib/notify";
import { useQuery } from "@tanstack/react-query";
import { queryClient } from "@/lib/queryClient";
import { serverOrigin } from "@/lib/serverConfig";
import { getPairingGuidance, type HostPairing } from "@/api/bots";
import { Terminal, Sparkles, Copy, Check, Clock, AlertTriangle } from "@/components/icons/actions/action-icons";
import { Button } from "@/components/ui/button";
import { Disclosure } from "@/components/ui/disclosure";

function CopyBtn({
  value,
  title = "Copy",
  primary = false,
}: {
  value: string;
  title?: string;
  primary?: boolean;
}) {
  const [done, setDone] = useState(false);
  const label = done ? "Copied" : title;
  return (
    <Button
      action="copy"
      variant={primary ? "primary" : "ghost"}
      content={primary ? "text" : "icon"}
      controlSize={primary ? "regular" : "compact"}
      type="button"
      title={label}
      aria-label={label}
      onClick={async () => {
        try {
          await navigator.clipboard.writeText(value);
          setDone(true);
          setTimeout(() => setDone(false), 1500);
        } catch {
          notify.error("Clipboard unavailable. Select and copy the text manually.");
        }
      }}
    >
      {primary ? label : done ? (
        <Check className="w-3.5 h-3.5 text-success-400" />
      ) : (
        <Copy className="w-3.5 h-3.5" />
      )}
    </Button>
  );
}

/** Whole seconds until `iso`, floored at 0. */
export function secondsUntil(iso: string | undefined, now: number = Date.now()): number {
  if (!iso) return 0;
  const at = Date.parse(iso);
  if (!Number.isFinite(at)) return 0;
  return Math.max(0, Math.ceil((at - now) / 1000));
}

/** m:ss countdown format. */
export function formatCountdown(seconds: number): string {
  const safe = Math.max(0, Math.floor(seconds));
  return `${Math.floor(safe / 60)}:${String(safe % 60).padStart(2, "0")}`;
}

export function useSecondsLeft(expiresAt: string | undefined): number {
  const [, setTick] = useState(0);
  useEffect(() => {
    if (!expiresAt) return;
    const timer = setInterval(() => {
      setTick((n) => n + 1);
      if (secondsUntil(expiresAt) <= 0) clearInterval(timer);
    }, 1000);
    return () => clearInterval(timer);
  }, [expiresAt]);
  return secondsUntil(expiresAt);
}

function ReachabilityNote({ reachability }: { reachability: { configured: boolean } }) {
  if (reachability.configured) return null;
  return (
    <p className="flex items-start gap-2 text-compact text-warning-400">
      <AlertTriangle className="w-3.5 h-3.5 shrink-0 mt-1" />
      <span>
        This server hasn't been given an address that other machines can reach,
        so a host running anywhere else may not be able to sign in. Setting
        up on this same machine will still work. Whoever runs the server can fix
        this by configuring its public address.
      </span>
    </p>
  );
}

export function PairingInstructions({ pairing, agent, secondsLeft }: {
  pairing: HostPairing;
  agent: string;
  secondsLeft: number;
}) {
  const catalog = useAgentCatalog();
  const apiKeyVar = catalog.data?.find(item => item.id === agent)?.api_key_env;
  const guidance = useQuery({
    queryKey: ["hosts", "guidance"],
    queryFn: getPairingGuidance,
    gcTime: 0,
  }, queryClient);
  const agentPrompt = guidance.data?.prompt_template.replace(guidance.data.pairing_code_placeholder, pairing.pairing_code);
  return (
    <>
      <ReachabilityNote reachability={pairing.reachability} />
      <p className="text-compact text-content-secondary">
        On the other computer, choose one method. Pairing moves this bot’s current device to standby.
      </p>
      <div className="flex flex-wrap gap-2 items-center text-compact">
        <Clock className="w-4 h-4" />
        <span>Single-use code expires in {formatCountdown(secondsLeft)}</span>
        <code className="font-code select-all break-all">{pairing.pairing_code}</code>
        <CopyBtn value={pairing.pairing_code} title="Copy pairing code" />
      </div>
      <div className="space-y-2">
        <div className="flex items-center gap-2 text-compact">
          <Sparkles className="w-4 h-4 text-accent-300" />
          <span className="font-semibold">Ask your agent</span>
          <span className="text-content-secondary">Recommended</span>
        </div>
        {agentPrompt ? <>
          <p className="text-compact text-content-secondary">Paste these instructions into your own agent on the other computer.</p>
          <CopyBtn primary value={agentPrompt} title="Copy prompt" />
          <Disclosure label="Review instructions"><Command value={agentPrompt} /></Disclosure>
        </> : <p role="status">{guidance.error ? "Couldn’t load the prompt. Use the terminal command below." : "Loading prompt…"}</p>}
      </div>
      <TerminalSetup code={pairing.pairing_code} apiKeyVar={apiKeyVar} />
    </>
  );
}

function Command({ value }: { value: string }) {
  return <pre className="rounded-sm bg-panel p-3 max-h-36 overflow-y-auto text-compact leading-reading text-content-secondary whitespace-pre-wrap break-all font-code select-all">
    {value}
  </pre>;
}

function TerminalSetup({ code, apiKeyVar }: { code: string; apiKeyVar?: string | null }) {
  const command = `CHEERS_PAIRING_CODE='${code}' bash <(curl -fsSL ${serverOrigin()}/api/v1/install.sh)`;
  const withKey = `${apiKeyVar}='…' ${command}`;
  return <div className="space-y-2">
    <div className="flex items-center gap-2">
      <Terminal className="w-4 h-4 text-accent-300" />
      <span className="text-compact font-semibold">Run in terminal</span>
      <CopyBtn value={command} title="Copy command" />
    </div>
    <p className="text-compact text-content-secondary">Installs the connector as a background service that restarts on reboot.</p>
    <Command value={command} />
    {apiKeyVar && <Disclosure label="Headless API-key setup">
      <p className="text-compact">Replace the ellipsis with your key on the target computer. Keep this command out of shell history.</p>
      <Command value={withKey} />
      <CopyBtn value={withKey} title="Copy with API key" />
    </Disclosure>}
  </div>;
}
