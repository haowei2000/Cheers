import { useAgentCatalog } from "./useHostPairing";
import { useEffect, useState } from "react";
import { notify } from "@/lib/notify";
import { useQuery } from "@tanstack/react-query";
import { queryClient } from "@/lib/queryClient";
import { serverOrigin } from "@/lib/serverConfig";
import { getPairingGuidance, type HostPairing } from "@/api/bots";
import { Copy, Check, Clock, AlertTriangle } from "@/components/icons/actions/action-icons";
import { Button } from "@/components/ui/button";
import { PageSubTabs } from "@/components/ui/page-layout";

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

type PairingMethod = "manual" | "terminal" | "agent";

function manualSetupCommand(code: string, base: string, hostId: string): string {
  const name = `host-${hostId.slice(0, 8)}`;
  return [
    "set -e",
    "umask 077",
    'HOST_NAME=$(hostname 2>/dev/null || true)',
    `REDEEMED=$(curl -fsS -X POST '${base}/api/v1/hosts/redeem' -H 'Content-Type: application/json' -d "$(jq -nc --arg code '${code}' --arg device "$HOST_NAME" '{pairing_code:$code,device_name:$device}')")`,
    'CONFIG_DIR="$HOME/.cheers"',
    'TOKEN_FILE=$(printf \'%s\' "$REDEEMED" | jq -r .credential_file)',
    'mkdir -p "$CONFIG_DIR/$(dirname "$TOKEN_FILE")"',
    'printf \'%s\' "$REDEEMED" | jq -r .credential > "$CONFIG_DIR/$TOKEN_FILE"',
    'chmod 600 "$CONFIG_DIR/$TOKEN_FILE"',
    `printf '%s' "$REDEEMED" | jq -r .config_toml > "$CONFIG_DIR/${name}.toml"`,
    `cce-acp-connector start --config "$CONFIG_DIR/${name}.toml" --name ${name}`,
  ].join("\n");
}

export function PairingInstructions({ pairing, agent, secondsLeft }: {
  pairing: HostPairing;
  agent: string;
  secondsLeft: number;
}) {
  const [method, setMethod] = useState<PairingMethod>("agent");
  const [terminalPlatform, setTerminalPlatform] = useState<"unix" | "windows">("unix");
  const catalog = useAgentCatalog();
  const apiKeyVar = catalog.data?.find(item => item.id === agent)?.api_key_env;
  const guidance = useQuery({
    queryKey: ["hosts", "guidance"],
    queryFn: getPairingGuidance,
    gcTime: 0,
  }, queryClient);
  const base = pairing.reachability.configured ? pairing.reachability.public_base : serverOrigin();
  const agentPrompt = guidance.data?.prompt_template.replace(guidance.data.pairing_code_placeholder, pairing.pairing_code);
  const installCommand = "CHEERS_PAIRING_CODE='" + pairing.pairing_code + "' bash <(curl -fsSL " + base + "/api/v1/install.sh)";
  const windowsCommand = "$env:CHEERS_PAIRING_CODE = '" + pairing.pairing_code
    + "'; Invoke-RestMethod -Uri '" + base + "/api/v1/install.ps1' | Invoke-Expression";
  const content = method === "manual" ? manualSetupCommand(pairing.pairing_code, base, pairing.host_id)
    : method === "terminal" ? terminalPlatform === "windows" ? windowsCommand : installCommand : agentPrompt;

  return <div className="space-y-4">
    <ReachabilityNote reachability={pairing.reachability} />
    <div className="flex items-center gap-2 text-compact text-content-secondary">
      <Clock className="w-4 h-4 shrink-0" />
      <span>Single-use code expires in {formatCountdown(secondsLeft)}</span>
    </div>
    <PageSubTabs ariaLabel="Connection method" selected={method} onSelect={setMethod}
      items={[
        { id: "manual", label: "Manual setup" },
        { id: "terminal", label: "Run in terminal" },
        { id: "agent", label: "Ask your agent" },
      ]} />
    {method === "terminal" && <PageSubTabs ariaLabel="Host operating system" selected={terminalPlatform} onSelect={setTerminalPlatform}
      items={[{ id: "unix", label: "macOS / Linux" }, { id: "windows", label: "Windows" }]} />}
    {content ? <div className="space-y-2">
      <div className="flex justify-end">
        <CopyBtn primary value={content} title={method === "agent" ? "Copy prompt" : "Copy command"} />
      </div>
      <Command value={content} />
    </div> : <p role="status" className="text-compact text-content-secondary">
      {guidance.error ? "Couldn’t load the agent prompt. Choose another method." : "Loading agent prompt…"}
    </p>}
    <p className="text-compact text-content-secondary">
      {method === "manual"
        ? "On the other computer, install cce-acp-connector and jq, then run this script. It writes the generated config and credential and starts the connector."
        : method === "terminal"
          ? "On the host computer, run this command in " + (terminalPlatform === "windows" ? "PowerShell" : "Bash")
            + ". It installs the connector in the background." + (apiKeyVar ? " Set " + apiKeyVar + " there first if the agent needs an API key." : "")
          : "On the other computer, paste this prompt into your own agent. Pairing moves this bot’s current device to standby."}
    </p>
  </div>;
}

function Command({ value }: { value: string }) {
  return <pre className="rounded-sm bg-control p-3 max-h-64 overflow-auto text-compact leading-reading text-content-secondary whitespace-pre-wrap break-all font-code select-all">
    {value}
  </pre>;
}
