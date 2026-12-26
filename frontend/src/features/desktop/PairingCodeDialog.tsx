import { useCallback, useEffect, useRef, useState } from "react";
import { Dialog } from "@/components/ui/dialog";
import { Field } from "@/components/ui/field";
import { Input } from "@/components/ui/input";
import { Button } from "@/components/ui/button";
import { ActionButton } from "@/components/icons/actions/action-button";
import { messageOf } from "@/lib/notify";
import { connectPairedHost, type PairingProgress } from "./localHostConnection";
import { validPairingCode } from "./pairingCode";

function Camera({ onResult }: { onResult: (result: string | null) => void }) {
  const video = useRef<HTMLVideoElement>(null);
  useEffect(() => {
    const preview = video.current!;
    let stopped = false;
    let timer: ReturnType<typeof setTimeout>;
    let stream: MediaStream | undefined;
    async function start() {
      stream = await navigator.mediaDevices.getUserMedia({ video: true, audio: false });
      if (stopped) {
        stream.getTracks().forEach(track => track.stop());
        return;
      }
      preview.srcObject = stream;
      await preview.play();
      const { readPairingFrame } = await import("./pairingQr");
      function scan() {
        if (stopped) return;
        try {
          const code = preview.readyState >= 2 && readPairingFrame(preview, preview.videoWidth, preview.videoHeight);
          if (code) return onResult(code);
          timer = setTimeout(scan, 350);
        } catch { onResult(null); }
      }
      scan();
    }
    void start().catch(() => { if (!stopped) onResult(null); });
    return () => {
      stopped = true;
      clearTimeout(timer);
      stream?.getTracks().forEach(track => track.stop());
      preview.srcObject = null;
    };
  }, [onResult]);
  return <video muted playsInline ref={video} aria-label="Pairing code scanner" className="w-full max-h-64" />;
}

export function PairingCodeDialog({ close, onStarted }: {
  close: () => void;
  onStarted: () => void;
}) {
  const [text, setText] = useState("");
  const [mode, setMode] = useState<"edit" | "camera" | "image" | "redeem">("edit");
  const [error, setError] = useState("");
  const progress = useRef<PairingProgress | null>(null);
  const [stage, setStage] = useState<PairingProgress["stage"] | null>(null);
  const file = useRef<HTMLInputElement>(null);
  const busy = mode === "redeem" || mode === "image";
  const valid = validPairingCode(text);

  const accept = useCallback((code: string | null) => {
    setMode("edit");
    setText(code ?? "");
    setError(code ? "" : "Couldn’t scan a Cheers code. Try another QR image or paste the code.");
  }, []);

  async function importImage(image: File) {
    setMode("image");
    setText("");
    setError("");
    try {
      if (!["image/png", "image/jpeg", "image/webp"].includes(image.type) || image.size > 12 * 1024 * 1024) {
        throw new Error("Choose a PNG, JPEG or WebP under 12 MB.");
      }
      const { readPairingFrame } = await import("./pairingQr");
      const bitmap = await createImageBitmap(image);
      try { accept(readPairingFrame(bitmap, bitmap.width, bitmap.height)); }
      finally { bitmap.close(); }
    } catch (cause) {
      setMode("edit");
      setError(messageOf(cause));
    }
  }

  async function confirm() {
    if (mode !== "edit" || (!valid && !progress.current)) return;
    setMode("redeem");
    setError("");
    try {
      await connectPairedHost(progress.current ?? text.trim(), step => {
        progress.current = step;
        setStage(step.stage);
        setText("");
      });
      onStarted();
      close();
    } catch (cause) {
      setError(messageOf(cause));
      setMode("edit");
    }
  }

  if (stage) {
    return <PairingProgressDialog stage={stage} busy={busy} error={error} retry={confirm} close={close} />;
  }

  return <Dialog title="Use pairing code" onClose={close} busy={busy} maxWidth="max-w-lg">
    <div className="space-y-3">
      <Field label="Pairing code" htmlFor="connector-pairing-code" hint="Paste the code or scan it from your phone. Images stay on this Mac."
        error={text.trim() && !valid ? "Paste the complete code starting with agbpair_." : undefined}>
        <Input id="connector-pairing-code" value={text} disabled={mode !== "edit"}
          onChange={event => { setText(event.target.value); setError(""); }}
          placeholder="agbpair_…" spellCheck={false} autoComplete="off" className="font-code" />
      </Field>
      {mode === "camera" && <Camera onResult={accept} />}
      <div className="flex flex-wrap gap-2">
        <Button action={mode === "camera" ? "stop" : "start"} variant="secondary" disabled={busy}
          onClick={() => { setText(""); setError(""); setMode(mode === "camera" ? "edit" : "camera"); }}>
          {mode === "camera" ? "Stop camera" : "Scan QR code"}
        </Button>
        <Input ref={file} type="file" accept="image/png,image/jpeg,image/webp" className="hidden"
          aria-label="Choose QR image" onChange={event => {
            const image = event.target.files?.[0];
            event.target.value = "";
            if (image) void importImage(image);
          }} />
        <Button action="choose" variant="secondary" disabled={mode !== "edit"} loading={mode === "image"}
          onClick={() => file.current?.click()}>Open QR image</Button>
      </div>
      {error && <p role="alert" className="text-compact text-danger-400">{error}</p>}
      <p className="text-compact text-content-secondary">
        Only use codes you trust. Connecting will run the agent on this Mac and move the previous device to standby.
      </p>
      <div className="flex justify-end gap-2">
        <Button action="cancel" variant="secondary" onClick={close} disabled={busy} />
        <Button action="connect" onClick={confirm} loading={mode === "redeem"} disabled={mode !== "edit" || !valid} />
      </div>
    </div>
  </Dialog>;
}

function PairingProgressDialog({ stage, busy, error, retry, close }: {
  stage: PairingProgress["stage"];
  busy: boolean;
  error: string;
  retry: () => void;
  close: () => void;
}) {
  const saving = stage === "save";
  const progress = saving ? "Preparing the agent and saving the configuration…" : "Starting the connector on this Mac…";
  const recovery = saving
    ? "Code accepted. Retry here to finish setup. Closing now requires a new code."
    : "Configuration saved. Retry to start the connector without another code.";
  return <Dialog title="Finish connecting this Mac" onClose={close} busy={busy} dirty={saving} maxWidth="max-w-lg">
    <p role="status" className="text-regular text-content-secondary">{busy ? progress : recovery}</p>
    {error && <p role="alert" className="text-compact text-danger-400">{error}</p>}
    {!busy && <div className="flex justify-end"><ActionButton action="retry" context="recovery" onClick={retry} /></div>}
  </Dialog>;
}
