import { useEffect, useRef, useState } from "react";
import { Button } from "@/components/ui/button";
import { Dialog } from "@/components/ui/dialog";
import { Field } from "@/components/ui/field";
import { Input } from "@/components/ui/input";
import { getServerBase, normalizeBase, setServerBase } from "@/lib/serverConfig";
import { useAuthStore } from "@/stores/authStore";

/** First-run screen of the desktop shell: pick the Cheers server this app
 * talks to. Stored as a bare origin (serverConfig); every REST/WS/asset URL
 * derives from it. Reachability is checked against GET /health before saving
 * so a typo fails here, not as a broken login page. */
export function ServerPicker({ onCancel }: { onCancel?: () => void }) {
  const [value, setValue] = useState(() => getServerBase() ?? "https://www.tocheers.com");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const pending = useRef<AbortController | null>(null);
  useEffect(() => () => pending.current?.abort(), []);

  async function connect() {
    const base = normalizeBase(value);
    if (!base) {
      setError(
        "Enter an HTTPS server address. HTTP is only allowed for localhost development.",
      );
      return;
    }
    if (pending.current) return;
    const controller = new AbortController();
    pending.current = controller;
    const timeout = window.setTimeout(() => controller.abort("timeout"), 8000);
    setBusy(true);
    setError(null);
    try {
      const res = await fetch(`${base}/health`, { signal: controller.signal });
      if (controller.signal.aborted) return;
      if (!res.ok) throw new Error(`health check failed (HTTP ${res.status})`);
      const switching = Boolean(onCancel) && base !== getServerBase();
      if (switching) useAuthStore.getState().logout();
      setServerBase(base);
      // A different gateway needs a fresh app shell without the previous
      // gateway's redirect, account-link, or verification transaction.
      if (switching) window.location.replace("/app.html?desktop=1");
      else if (onCancel) onCancel();
      else window.location.reload();
    } catch (e) {
      if (controller.signal.aborted && controller.signal.reason !== "timeout") return;
      setError(
        controller.signal.reason === "timeout"
          ? "Server didn't respond — check the address and your network."
          : `Couldn't reach that server${e instanceof Error ? ` (${e.message})` : ""}.`
      );
    } finally {
      window.clearTimeout(timeout);
      pending.current = null;
      setBusy(false);
    }
  }

  const form = (
    <form className="space-y-4" onSubmit={(event) => { event.preventDefault(); void connect(); }}>
      <Field label="Server address" htmlFor="server-address" error={error}>
        <Input
          id="server-address"
          value={value}
          readOnly={busy}
          onChange={(e) => { setValue(e.target.value); setError(null); }}
          placeholder="https://www.tocheers.com"
        />
      </Field>
      <div className="flex gap-2">
        <Button action="connect" type="submit" loading={busy}>{busy ? "Checking…" : "Connect"}</Button>
        {onCancel && <Button action="cancel" type="button" variant="secondary" onClick={onCancel} />}
      </div>
    </form>
  );
  if (onCancel) return <Dialog title="Switch server" onClose={onCancel}>{form}</Dialog>;
  return (
    <div className="h-full bg-zinc-950 flex items-center justify-center p-6">
      <div className="w-full max-w-sm bg-zinc-900 rounded-sm p-6 space-y-4">
        <h1 className="text-regular font-medium text-content-primary">Connect to a Cheers server</h1>
        {form}
      </div>
    </div>
  );
}
