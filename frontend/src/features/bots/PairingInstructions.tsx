import { isPointerFocus, markPointerInteraction, whenPointerRests } from "@/lib/hoverIntent";
import { useEffect, useId, useRef, useState, type ReactNode } from "react";
import { notify } from "@/lib/notify";
import { useQuery } from "@tanstack/react-query";
import { queryClient } from "@/lib/queryClient";
import { serverOrigin } from "@/lib/serverConfig";
import { getPairingGuidance, type PairingGuidance, type HostPairing } from "@/api/bots";
import { Terminal, Sparkles, Copy, Check, Clock, AlertTriangle } from "@/components/icons/actions/action-icons";
import { Button } from "@/components/ui/button";
import { PopoverPanel, usePopoverDismiss } from "@/components/ui/popover";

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

function QuestionPopover({
  trigger,
  children,
}: {
  trigger: ReactNode;
  children: ReactNode;
}) {
  const [open, setOpen] = useState(false);
  const rootRef = useRef<HTMLDivElement>(null);
  const panelRef = useRef<HTMLDivElement>(null);
  const helpId = useId();
  const cancelRest = useRef<(() => void) | null>(null);
  useEffect(() => () => cancelRest.current?.(), []);
  usePopoverDismiss(open, () => setOpen(false), rootRef);

  return (
    <div ref={rootRef} className="relative inline-flex min-w-0 items-center">
      <span
        tabIndex={0}
        role="button"
        className="block min-w-0 truncate cursor-help max-md:min-h-11 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-content-strong/60"
        aria-expanded={open}
        aria-controls={open ? helpId : undefined}
        onMouseEnter={(event) => {
          cancelRest.current?.();
          cancelRest.current = whenPointerRests(event.currentTarget, () => setOpen(true));
        }}
        onMouseLeave={() => cancelRest.current?.()}
        onPointerDownCapture={markPointerInteraction}
        onFocus={(event) => { if (!isPointerFocus(event.nativeEvent)) setOpen(true); }}
        onBlur={() => requestAnimationFrame(() => { if (!rootRef.current?.contains(document.activeElement) && !panelRef.current?.contains(document.activeElement)) setOpen(false); })}
        onClick={() => setOpen((value) => !value)}
        onKeyDown={(event) => {
          if (event.key === "Enter" || event.key === " ") {
            event.preventDefault();
            setOpen((value) => !value);
          }
        }}
      >{trigger}</span>
      {open && (
        <PopoverPanel
          placement="down"
          align="end"
          className="w-80 p-3 space-y-2 text-compact text-content-secondary shadow-lg"
        >
          <div ref={panelRef} id={helpId} className="space-y-2">{children}</div>
        </PopoverPanel>
      )}
    </div>
  );
}

/** Warns that this server has no address a *different* machine could dial.
 *
 *  The operator's fix (a public base URL, or a port-forward for a local
 *  cluster) belongs in the server's own docs, not in a dialog aimed at whoever
 *  is setting up a bot — most people reading this can't change the server. Say
 *  what will go wrong and who can fix it; the deployment guide has the how. */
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

export function PairingInstructions({ pairing, initialGuidance, apiKeyVar, secondsLeft }: {
  pairing: HostPairing;
  initialGuidance: PairingGuidance | null;
  apiKeyVar?: string | null;
  secondsLeft: number;
}) {
  const guidance = useQuery({
    queryKey: ["hosts", "guidance"],
    queryFn: getPairingGuidance,
    initialData: initialGuidance ?? undefined,
    gcTime: 0,
  }, queryClient);
  const installUrl = `${serverOrigin()}/api/v1/install.sh`;
  const terminalCommand = `CHEERS_PAIRING_CODE='${pairing.pairing_code}' bash <(curl -fsSL ${installUrl})`;
  const commandWithKey = `${apiKeyVar}='…' ${terminalCommand}`;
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
        <div className="flex items-center justify-between gap-2">
          <div className="flex items-center gap-2 min-w-0">
            <Sparkles className="w-4 h-4 text-accent-300 shrink-0" />
            <QuestionPopover trigger={<span className="text-compact font-semibold text-content-secondary truncate">
              Ask your agent
            </span>}>
              <p className="font-medium text-content-strong">Ask an agent to set it up</p>
              <p>
                Copy and send this prompt to an AI agent (Claude Code, Cursor, OpenCode, etc.)
                with terminal execution access on the other computer. The agent will run the guided installer
                and configure persistent background execution.
              </p>
            </QuestionPopover>
            <span className="rounded-sm bg-zinc-900 px-2 py-1 text-minimal text-content-muted shrink-0">
              Recommended
            </span>
          </div>

        </div>

        <p className="text-compact text-content-secondary">Paste these instructions into your agent on the other computer.</p>
        {agentPrompt && <CopyBtn primary value={agentPrompt} title="Copy prompt" />}
        <div className="rounded-sm bg-zinc-950 p-3 max-h-36 overflow-y-auto">
          <pre className="text-compact leading-reading text-content-secondary whitespace-pre-wrap wrap-break-word font-code select-all">
            {agentPrompt || (guidance.error ? "Couldn’t load the prompt. Use the terminal command below." : "Loading prompt…")}
          </pre>
        </div>
      </div>

      <div className="space-y-2">
        <div className="flex items-center justify-between gap-2">
          <div className="flex items-center gap-2 min-w-0">
            <Terminal className="w-4 h-4 text-accent-300 shrink-0" />
            <QuestionPopover trigger={<span className="text-compact font-semibold text-content-secondary truncate">
              Run in terminal
            </span>}>
              <p className="font-medium text-content-strong">Terminal installation</p>
              <p>
                Run this single command on the host to download the standalone connector,
                pair it with this bot, and keep it running in the background as a system
                service (launchd/systemd) that restarts on reboot.
              </p>
              {apiKeyVar && (
                <div className="rounded-sm bg-amber-500/10 p-2 space-y-2">
                  <p className="text-minimal font-medium text-warning-200">
                    Headless API-key auth
                  </p>
                  <p className="text-minimal text-warning-300/90">
                    Export <code className="text-warning-100">{apiKeyVar}</code> in the same command
                    so install.sh wires it into systemd/launchd:
                  </p>
                  <div className="relative">
                    <pre className="text-minimal text-success-300/90 whitespace-pre-wrap break-all p-2 pr-9 bg-zinc-950 rounded-sm font-code">
                      {commandWithKey}
                    </pre>
                    <div className="absolute top-2 right-2">
                      <CopyBtn value={commandWithKey} title="Copy with API key" />
                    </div>
                  </div>
                </div>
              )}
              <p className="text-minimal text-content-muted">
                Tip: prepend a space so the code stays out of shell history
                (<code className="text-content-muted">HISTCONTROL=ignorespace</code>).
              </p>
            </QuestionPopover>
          </div>
          <div className="flex items-center gap-2 shrink-0">
            {terminalCommand && (
              <CopyBtn value={terminalCommand} title="Copy command" />
            )}

          </div>
        </div>

        <div className="rounded-sm bg-zinc-950 p-3">
          <pre className="text-compact leading-reading text-success-300 whitespace-pre-wrap break-all font-code select-all">
            {terminalCommand}
          </pre>
        </div>
      </div>

    </>
  );
}
