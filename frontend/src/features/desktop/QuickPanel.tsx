import { useSubmissionRecovery } from "@/lib/submissions/useSubmissionRecovery";
import { SubmissionRecoveryPanel } from "@/features/chat/SubmissionRecoveryPanel";
import { authSessionGeneration } from "@/stores/authStore";
import { serverConfigRevision } from "@/lib/serverConfig";
import { clientSessionGeneration } from "@/lib/clientSession";
import { fromJsonString } from "@bufbuild/protobuf";
import { SendMessageRequestSchema } from "@cheers/contracts/chat/v2";
import { HelpLabel } from "@/components/ui/help-text";
import { useCallback, useEffect, useRef, useState } from "react";
import { Send, Zap } from "@/components/icons/actions/action-icons";
import toast from "react-hot-toast";
import { Button } from "@/components/ui/button";
import { Select } from "@/components/ui/select";
import { Textarea } from "@/components/ui/textarea";
import { Spinner } from "@/components/ui/spinner";
import { listDms } from "@/api/channels";
import { submitComposer } from "@/lib/submissions/applicationSubmissions";
import { uuidV7 } from "@/lib/submissions/types";
import { useAuthStore } from "@/stores/authStore";
import type { Channel } from "@/types";

/** Hide the Spotlight-style quick-panel window (Esc / after send). Blur also
 * hides it (handled in Rust on_window_event); this is the explicit path. No-op
 * outside the desktop shell. */
async function hidePanel(): Promise<void> {
  try {
    const { getCurrentWindow } = await import("@tauri-apps/api/window");
    await getCurrentWindow().hide();
  } catch {
    // Not in the desktop shell (or the window's already gone) — nothing to do.
  }
}

const peerName = (c: Channel) => c.peer_name || c.name || "Direct message";

/** Compact composer rendered in its own always-on-top window (index.html?
 * quickpanel=1, summoned by ⌥⌘K). Pick a bot/DM, type a task, send it through
 * the SAME gateway post-message API the main composer uses — the control plane
 * still owns delivery and every permission decision. Shares localStorage with
 * the main window, so it authenticates with no extra wiring. */
export function QuickPanel() {
  const user = useAuthStore((s) => s.user);
  const [dms, setDms] = useState<Channel[] | null>(null);
  const [target, setTarget] = useState<string>("");
  const [{ text, owner }, setDraft] = useState(() => ({ text: "", owner: uuidV7() }));
  const confirmDraft = useCallback((submitted?: string) => {
    setDraft((draft) => draft.owner === submitted ? { ...draft, text: "" } : draft);
  }, []);
  const [sending, setSending] = useState(false);
  const textareaRef = useRef<HTMLTextAreaElement>(null);
  const recovery = useSubmissionRecovery(target || undefined);
  const current = useRef({ target, owner }); current.current = { target, owner };
  useEffect(() => {
    const result = recovery.confirmation;
    if (!result || result.pending.scope.channel !== target) return;
    const request = fromJsonString(SendMessageRequestSchema, result.pending.request);
    if (request.body.case === "text" && !request.interaction) confirmDraft(result.pending.textOwner);
  }, [recovery.confirmation, target, confirmDraft]);
  useEffect(() => {
    if (recovery.editingID && recovery.pending) {
      const replacement = { text: recovery.pending.draft, owner: uuidV7() };
      setDraft((draft) => draft.text ? draft : replacement);
    }
  }, [recovery.editingID, recovery.pending]);

  useEffect(() => {
    if (!user) return;
    let alive = true;
    listDms()
      .then((list) => {
        if (!alive) return;
        setDms(list);
        setTarget((prev) => prev || list[0]?.channel_id || "");
      })
      .catch(() => alive && setDms([]));
    return () => {
      alive = false;
    };
  }, [user]);

  // Focus the message field on summon so the user can type immediately.
  useEffect(() => {
    textareaRef.current?.focus();
  }, [dms]);

  const send = useCallback(async () => {
    const body = text.trim();
    if (!target || !body || sending || recovery.blocked) return;
    setSending(true);
    const original = text; const destination = target;
    const identity = authSessionGeneration(); const server = serverConfigRevision(); const session = clientSessionGeneration();
    try {
      const { pending } = await submitComposer(target, body, {}, original, { textOwner: owner });
      if (identity !== authSessionGeneration() || server !== serverConfigRevision() || session !== clientSessionGeneration()) return;
      if (current.current.target === destination && current.current.owner === pending.textOwner) {
        confirmDraft(pending.textOwner);
        await hidePanel();
      }
    } catch (e) {
      toast.error(e instanceof Error ? e.message : "Couldn't send — try again");
    } finally {
      setSending(false);
    }
  }, [target, text, owner, confirmDraft, sending, recovery.blocked]);

  // Esc dismisses the panel from anywhere inside it.
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") void hidePanel();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);

  return (
    <div className="h-screen h-dvh w-screen bg-panel text-content-primary flex flex-col overflow-hidden">
      {/* Frameless window: this strip is the drag handle. */}
      <div
        data-tauri-drag-region
        className="flex h-9 shrink-0 select-none items-center gap-2 border-b border-control/80 px-4"
      >
        <Zap className="w-4 h-4 text-accent-400" />
        <span className="text-compact font-medium text-content-secondary"><HelpLabel help={<>Press Escape to dismiss.</>}>Quick send</HelpLabel></span>

      </div>

      {!user ? (
        <div className="flex-1 flex items-center justify-center p-6 text-center">
          <p className="text-regular text-content-muted">
            Sign in from the main Cheers window first, then reopen this panel.
          </p>
        </div>
      ) : dms === null ? (
        <div className="flex-1 flex items-center justify-center">
          <Spinner contentSize="large" className="text-content-muted" />
        </div>
      ) : dms.length === 0 ? (
        <div className="flex-1 flex items-center justify-center p-6 text-center">
          <p className="text-regular text-content-muted"><HelpLabel help={<>Start a DM with a bot in the main window, then quick-send here.</>}>No direct messages yet.</HelpLabel>
          </p>
        </div>
      ) : (
        <div className="flex-1 flex flex-col gap-3 p-4 min-h-0">
          <Select
            value={target}
            onChange={(e) => setTarget(e.target.value)}
            aria-label="Send to"
          >
            {dms.map((c) => (
              <option key={c.channel_id} value={c.channel_id}>
                {peerName(c)}
              </option>
            ))}
          </Select>
          <SubmissionRecoveryPanel recovery={recovery} />
          {/* design-system-exempt: composer-editor */}
          <Textarea
            ref={textareaRef}
            value={text}
            onChange={(e) => setDraft({ text: e.target.value, owner: uuidV7() })}
            onKeyDown={(e) => {
              // Enter sends; Shift+Enter (or IME composition) inserts a newline.
              if (e.key === "Enter" && !e.shiftKey && !e.nativeEvent.isComposing) {
                e.preventDefault();
                void send();
              }
            }}
            placeholder="Type a message or task…"
            className="flex-1 resize-none min-h-0"
          />
          <div className="flex items-center justify-end">
            <Button action="send" content="iconText"
              onClick={() => void send()}
              disabled={!target || !text.trim() || recovery.blocked}
              loading={sending}
            >
              <Send className="w-4 h-4" />
            </Button>
          </div>
        </div>
      )}
    </div>
  );
}

export default QuickPanel;
