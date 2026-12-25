import { useEffect,useRef,useState } from "react";
import { Terminal } from "@xterm/xterm";
import { FitAddon } from "@xterm/addon-fit";
import "@xterm/xterm/css/xterm.css";
import { controlRemoteExecution,startRemoteExecution,listRemoteExecutions,type ExecutionReceipt } from "@/api/remoteExecutions";
import { getWorkspaceMeta,listWorkspaceBots,type WorkspaceBot,type WorkspaceMeta } from "@/api/workspace";
import { Button } from "@/components/ui/button";
import { ActionButton } from "@/components/icons";
import { Input } from "@/components/ui/input";
import { FloatingPanel } from "@/components/ui/floating-panel";
import { Terminal as TerminalIcon } from "@/components/icons/actions/action-icons";

export function ExecutionTerminal({executionId}:{executionId:string}) {
  const container=useRef<HTMLDivElement>(null);
  const [receipt,setReceipt]=useState<ExecutionReceipt>();
  const [error,setError]=useState("");
  useEffect(()=>{
    if(!container.current)return;
    const terminal=new Terminal({fontSize:Number.parseFloat(getComputedStyle(container.current).fontSize),scrollback:2000,convertEol:false,allowProposedApi:false,screenReaderMode:true,disableStdin:true});
    const fit=new FitAddon();terminal.loadAddon(fit);terminal.open(container.current);fit.fit();
    let closed=false;let offset=0;let polling=false;
    // Serialize keyboard writes; a network failure stops sending subsequent input.
    let inputQueue=Promise.resolve();let inputStopped=false;
    const input=terminal.onData(data=>{inputQueue=inputQueue.then(async()=>{if(closed||inputStopped)return;try{await controlRemoteExecution(executionId,"terminal.input",{input:data});}catch(error){inputStopped=true;setError(String(error));}});});
    const observer=new ResizeObserver(()=>{fit.fit();void controlRemoteExecution(executionId,"terminal.resize",{cols:terminal.cols,rows:terminal.rows}).catch(e=>{if(!closed)setError(String(e));});});observer.observe(container.current);
    const poll=async()=>{
      if(closed||polling)return;polling=true;
      try {
        const next=await controlRemoteExecution(executionId,"terminal.status",{offset});if(closed)return;
        if(next.result?.truncated)terminal.writeln("\r\nEarlier output was truncated on the host.\r\n");
        if(next.result?.output_b64)terminal.write(Uint8Array.from(atob(next.result.output_b64),c=>c.charCodeAt(0)));
        offset=Math.max(offset,next.result?.next_offset??offset);terminal.options.disableStdin=next.status!=="running";setReceipt(next);setError(next.result?.error??"");
        if(["succeeded","failed","cancelled","unknown"].includes(next.status)){clearInterval(timer);inputStopped=true;}
      }catch(error){if(!closed){terminal.options.disableStdin=true;setError(String(error));}}finally{polling=false;}
    };
    const timer=setInterval(()=>void poll(),750);void poll();
    return()=>{closed=true;clearInterval(timer);observer.disconnect();input.dispose();terminal.dispose();};
  },[executionId]);
  return <section className="space-y-2" aria-label="Remote terminal execution">
    <div ref={container} className="h-64 min-w-0 overflow-hidden text-regular" />
    <p role="status" className="text-body-secondary">{receipt?.status??"Connecting…"}{typeof receipt?.result?.exit_code==="number"?` · Exit ${receipt.result.exit_code}`:""}</p>
    {error&&<p role="alert" className="text-body-error">{error}</p>}
    {receipt&&(receipt.status==="running"||receipt.status==="accepted")&&<Button action="stop" controlSize="compact" onClick={()=>{void controlRemoteExecution(executionId,"terminal.cancel").then(setReceipt).catch(e=>setError(String(e)));}} />}
  </section>;
}

/** A compact reply opens the same terminal outside the clipped Canvas viewport. */
export function ExecutionLink({executionId}:{executionId:string}) {
  const [open,setOpen]=useState(false);
  return <><ActionButton action="open" context="resourceCard" controlSize="compact" onClick={()=>setOpen(true)} accessibleLabel="Open execution terminal" />
    {open&&<FloatingPanel title="Execution terminal" icon={TerminalIcon} storageKey="cheers.float.execution" viewport onClose={()=>setOpen(false)}><ExecutionTerminal executionId={executionId}/></FloatingPanel>}
  </>;
}

export function RemoteTerminal({channelId,botId,path="",root}:{channelId:string;botId:string;path?:string;root?:string|null}) {
  const [bot,setBot]=useState<WorkspaceBot>();const [meta,setMeta]=useState<WorkspaceMeta>();
  const [command,setCommand]=useState("");const [id,setId]=useState("");const [error,setError]=useState("");const [busy,setBusy]=useState(false);
  const invocation=useRef(crypto.randomUUID());
  const [history,setHistory]=useState<Awaited<ReturnType<typeof listRemoteExecutions>>["executions"]>([]);
  useEffect(()=>{let active=true;listRemoteExecutions(channelId,botId).then(value=>{if(active)setHistory(value.executions);}).catch(e=>{if(active)setError(String(e));});return()=>{active=false;};},[channelId,botId]);
  useEffect(()=>{let active=true;Promise.all([listWorkspaceBots(channelId),getWorkspaceMeta(channelId,botId)]).then(([bots,meta])=>{if(active){setBot(bots.find(b=>b.bot_id===botId));setMeta(meta);}}).catch(e=>{if(active)setError(String(e));});return()=>{active=false;};},[channelId,botId]);
  if(id)return <ExecutionTerminal executionId={id}/>;
  const directory = root ?? meta?.default_cwd ?? "registered root";
  const terminalReady = Boolean(bot?.host_id && bot.can_execute && meta?.remote_terminal);
  return <section className="flex min-h-0 flex-1 flex-col overflow-hidden bg-canvas font-code" aria-label="Remote terminal">
    <div className="flex h-9 shrink-0 items-center gap-2 border-b border-control/80 px-3 text-minimal text-content-muted">
      <TerminalIcon className="h-3.5 w-3.5 shrink-0" aria-hidden="true" />
      <span className="truncate">{bot?.host_name ?? "Connecting to host…"}</span>
      <span className="text-content-muted/60">·</span>
      <span className="truncate" title={`${directory}/${path}`}>{directory}{path ? `/${path}` : ""}</span>
    </div>
    <div className="flex min-h-0 flex-1 flex-col gap-3 overflow-auto p-3">
      <div className="flex min-h-9 items-center gap-2 rounded-sm bg-control/50 px-3 ring-1 ring-inset ring-control/60 focus-within:ring-content-strong/40">
        <span className="shrink-0 text-success-400" aria-hidden="true">$</span>
        <Input
          controlSize="compact"
          id="remote-terminal-command"
          aria-label="Terminal command"
          value={command}
          onChange={event=>{setCommand(event.target.value);invocation.current=crypto.randomUUID();}}
          placeholder="Start an interactive shell or run a command"
          className="min-w-0 flex-1 border-0 bg-transparent font-code shadow-none focus-visible:ring-0"
          disabled={!terminalReady || busy}
          onKeyDown={event=>{
            if (event.key !== "Enter" || event.nativeEvent.isComposing) return;
            event.preventDefault();
            if (!terminalReady || busy || !bot?.host_id) return;
            setBusy(true);
            void startRemoteExecution(channelId,{bot_id:botId,host_id:bot.host_id,invocation_id:invocation.current,action:"terminal.start",path,root:root??null,command:command||null})
              .then(receipt=>setId(receipt.execution_id))
              .catch(e=>setError(String(e)))
              .finally(()=>setBusy(false));
          }}
        />
        <ActionButton
          action="request"
          context="resourceCard"
          controlSize="compact"
          accessibleLabel="Run terminal command"
          disabled={!terminalReady || busy}
          onClick={async(event)=>{
            if(!event.nativeEvent.isTrusted||!bot?.host_id)return;setBusy(true);
            try{const receipt=await startRemoteExecution(channelId,{bot_id:botId,host_id:bot.host_id,invocation_id:invocation.current,action:"terminal.start",path,root:root??null,command:command||null});setId(receipt.execution_id);}catch(e){setError(String(e));}finally{setBusy(false);}
          }}
        />
      </div>
      {!terminalReady && (
        <div className="rounded-sm bg-panel/40 px-3 py-2 text-minimal text-content-muted ring-1 ring-inset ring-control/60">
          {meta && !meta.remote_terminal ? "Remote terminal is disabled for this connector." : "Waiting for a terminal-capable host."}
        </div>
      )}
      {history.length>0&&<div className="space-y-1"><p className="px-1 text-minimal uppercase tracking-label text-content-muted">Recent</p>{history.map(item=><div key={item.execution_id} className="flex min-h-9 items-center gap-2 rounded-sm px-2 hover:bg-control/50"><Button action="open" controlSize="compact" onClick={()=>setId(item.execution_id)} aria-label={`Open ${item.command??"interactive shell"}`} /><span className="min-w-0 flex-1 truncate text-compact text-content-secondary">{item.command??"Interactive shell"}</span><span className="shrink-0 text-minimal text-content-muted">{item.status}</span></div>)}</div>}
      {error&&<p role="alert" className="text-minimal text-body-error">{error}</p>}
    </div>
  </section>;
}
