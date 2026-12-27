import { BotHostBindingStatus, HostLifecycle, disableHostBinding, type BindingState } from "@/api/hosts";
import { HelpLabel } from "@/components/ui/help-text";
import { ButtonGroup } from "@/components/ui/button-group";
import { useRef, useState, type ReactNode } from "react";
import { Ban, PauseCircle, KeyRound, Power, RefreshCw, Trash2 } from "@/components/icons/actions/action-icons";

import {
  activateConnectorHost,
  deleteHostRecord,
  reconnectConnectorHost,
  revokeConnectorHost,
  rotateTerminalCredential,
} from "@/api/bots";
import { Button } from "@/components/ui/button";
import { ConfirmDialog } from "@/components/ui/confirm-dialog";
import { Dialog } from "@/components/ui/dialog";
import { ActionButton } from "@/components/icons";
import { IconButton } from "@/components/ui/icon-button";
import { messageOf, notify } from "@/lib/notify";
import { MenuOption } from "@/components/ui/menu-option";
import { PopoverPanel, usePopoverDismiss } from "@/components/ui/popover";

/** The fields every host surface has in common. `FleetHost`
 *  satisfies this as-is; the per-bot list needs its bot id spread in, since it
 *  is addressed by a route the row itself doesn't carry. */
export interface HostLifecycleItem extends BindingState {
  bot_id: string;
  host_id: string;
  device_name: string;
  online: boolean;
}

/** Status as a sentence, not a column value. `status` alone is ambiguous — an
 *  host can be the designated active one while nothing is connected —
 *  so liveness and role are stated together (DESIGN.md bans raw enum names in
 *  UI copy). */
export function hostStatusLabel(item: HostLifecycleItem): string {
  if (item.revoked_at || item.lifecycle === HostLifecycle.Revoked) return "Revoked";
  if (item.lifecycle === HostLifecycle.Disabled) return "Device disabled";
  if (item.status === BotHostBindingStatus.Disabled) return "Binding disabled";
  if (item.status === BotHostBindingStatus.Standby) return "Standby";
  if (item.online) return "Online";
  return "Active, not connected";
}

/** Native MCP sign-in state in the words an operator would use. */
export function mcpStateLabel(state: string): string {
  switch (state) {
    case "connected":
      return "Signed in";
    case "action_required":
      return "Sign-in needed";
    case "authorizing":
      return "Signing in";
    case "refresh_failed":
      return "Sign-in expired";
    case "revoked":
      return "Revoked";
    default:
      return "Not signed in yet";
  }
}

export function mcpStateTone(state: string): "success" | "warning" | "muted" {
  if (state === "connected") return "success";
  if (state === "action_required" || state === "refresh_failed") return "warning";
  return "muted";
}

type Pending = "disable" | "revoke" | "delete" | null;

/**
 * Every lifecycle operation a host has, in one place.
 *
 * Both surfaces that manage hosts — a bot's own Hosts tab and
 * Fleet → Hosts — used to implement these separately, which is why they
 * drifted: two different icons for the same operation, the same `Trash2` for
 * revoke and delete, and a revoked row that could only be cleared from Fleet.
 * They now render this.
 *
 * The one recovery action is shown directly. Credential rotation and destructive
 * lifecycle operations live in More, so a dense host row has one clear next step.
 */
export function HostActions({
  item,
  presentation = "compact",
  onChanged,
}: {
  item: HostLifecycleItem;
  presentation?: "compact" | "primary";
  /** Refetch the owning list once an operation lands. */
  onChanged: () => void | Promise<void>;
}) {
  const [busy, setBusy] = useState(false);
  const [pending, setPending] = useState<Pending>(null);
  const [credential, setCredential] = useState<string | null>(null);
  const [moreOpen, setMoreOpen] = useState(false);
  const moreRef = useRef<HTMLDivElement>(null);
  usePopoverDismiss(moreOpen, () => setMoreOpen(false), moreRef);

  async function run(operation: () => Promise<unknown>, done: string) {
    setBusy(true);
    try {
      await operation();
      notify.success(done);
      // Only on success: a failed operation leaves its confirm dialog open, so
      // retrying is one click rather than a hunt back through the row.
      setPending(null);
      await onChanged();
    } catch (e) {
      notify.error(messageOf(e));
    } finally {
      setBusy(false);
    }
  }

  async function rotate() {
    setBusy(true);
    try {
      const result = await rotateTerminalCredential(item.bot_id, item.host_id);
      setCredential(result.credential);
      await onChanged();
    } catch (e) {
      notify.error(messageOf(e));
    } finally {
      setBusy(false);
    }
  }

  const revoked = Boolean(item.revoked_at) || item.lifecycle === HostLifecycle.Revoked;
  const available = !revoked && item.lifecycle !== HostLifecycle.Disabled;
  const primary = available && item.status !== BotHostBindingStatus.Active ? (
    <Action
      presentation={presentation}
      action="activate"
      accessibleLabel="Make this the active host"
      icon={<Power className="h-3.5 w-3.5" />}
      disabled={busy}
      onClick={() => void run(
        () => activateConnectorHost(item.bot_id, item.host_id),
        `${item.device_name} is now the active host`
      )}
    />
  ) : available && item.status === BotHostBindingStatus.Active ? (
    <Action
      presentation={presentation}
      action="restart"
      accessibleLabel="Reconnect host"
      icon={<RefreshCw className="h-3.5 w-3.5" />}
      disabled={busy}
      onClick={() => void run(
        () => reconnectConnectorHost(item.bot_id, item.host_id),
        "Reconnect requested"
      )}
    />
  ) : null;

  return (
    <>
      <ButtonGroup label={`Actions for ${item.device_name}`}>
        {primary}
        <div ref={moreRef} className="relative">
          <ActionButton
            action="more"
            context="windowChrome"
            accessibleLabel={`More actions for ${item.device_name}`}
            controlSize="compact"
            aria-expanded={moreOpen}
            onClick={() => setMoreOpen((open) => !open)}
          />
          {moreOpen && (
            <PopoverPanel placement="down" align="end" className="w-52 p-1">
              <div role="menu" aria-label={`Host actions for ${item.device_name}`}>
                {!revoked && item.status !== BotHostBindingStatus.Disabled && (
                  <MenuOption label="Disable this bot binding" leading={<PauseCircle className="h-4 w-4" />}
                    disabled={busy} onClick={() => { setMoreOpen(false); setPending("disable"); }} />
                )}
                {available && item.status !== BotHostBindingStatus.Disabled && (
                  <MenuOption
                    label="Rotate credential"
                    leading={<KeyRound className="h-4 w-4" />}
                    disabled={busy}
                    onClick={() => { setMoreOpen(false); void rotate(); }}
                  />
                )}
                <MenuOption
                  label={revoked ? "Delete host record" : "Revoke host"}
                  leading={revoked ? <Trash2 className="h-4 w-4" /> : <Ban className="h-4 w-4" />}
                  disabled={busy}
                  className="text-danger-400 hover:text-danger-300"
                  onClick={() => { setMoreOpen(false); setPending(revoked ? "delete" : "revoke"); }}
                />
              </div>
            </PopoverPanel>
          )}
        </div>
      </ButtonGroup>

      {pending === "disable" && (
        <ConfirmDialog title="Disable this bot binding?" confirmAction="disable" confirmLabel="Disable"
          busy={busy} onClose={() => setPending(null)}
          onConfirm={() => void run(() => disableHostBinding(item.bot_id, item.host_id), "Bot binding disabled")}>
          This bot will disconnect from {item.device_name}. Other bots can keep using the device.
        </ConfirmDialog>
      )}

      {pending === "revoke" && (
        <ConfirmDialog
          title="Revoke this host for all bots?"
          confirmAction="revoke"
          confirmLabel="Revoke"
          busy={busy}
          onClose={() => setPending(null)}
          onConfirm={() => void run(
            () => revokeConnectorHost(item.bot_id, item.host_id),
            `${item.device_name} revoked`
          )}
        >
          <p>All bots using <strong className="text-content-primary">{item.device_name}</strong> will disconnect.
            The device credential will stop working. Pair the device again to reconnect it.</p>
        </ConfirmDialog>
      )}

      {pending === "delete" && (
        <ConfirmDialog
          title="Delete this record?"
          confirmAction="delete"
          busy={busy}
          onClose={() => setPending(null)}
          onConfirm={() => void run(
            () => deleteHostRecord(item.bot_id, item.host_id),
            `${item.device_name} record deleted`
          )}
        >
          <p><HelpLabel help={<>The audit log keeps its history either way.</>}>
            Removes <strong className="text-content-primary">{item.device_name}</strong> from this
            list for good. It is already revoked, so nothing that is running changes.
          </HelpLabel></p>

        </ConfirmDialog>
      )}

      {credential !== null && (
        <CredentialDialog
          deviceName={item.device_name}
          credential={credential}
          onClose={() => setCredential(null)}
        />
      )}
    </>
  );
}

/** One direct recovery control. More actions are deliberately not peers here. */
function Action({
  presentation,
  action,
  accessibleLabel,
  icon,
  disabled,
  onClick,
}: {
  presentation: "compact" | "primary";
  /** Registered action identity. It also supplies the visible word in the
   *  labeled variant — the registry owns that wording, not the call site. */
  action: "activate" | "restart" | "rotate" | "revoke" | "delete";
  /** Accessible name for the icon-only variant, which shows no word. */
  accessibleLabel: string;
  icon: ReactNode;
  disabled?: boolean;
  onClick: () => void;
}) {
  if (presentation === "compact") {
    return (
      <IconButton label={accessibleLabel} disabled={disabled} onClick={onClick}>
        {icon}
      </IconButton>
    );
  }
  if (action === "restart") {
    return (
      <ActionButton
        action="restart"
        context="recovery"
        accessibleLabel={accessibleLabel}
        disabled={disabled}
        onClick={onClick}
      />
    );
  }
  return (
    <Button
      action={action}
      content="iconText"
      title={accessibleLabel}
      variant="secondary"
      controlSize="regular"
      disabled={disabled}
      onClick={onClick}
    >
      {icon}
    </Button>
  );
}

/** A rotated credential is shown once and never again, so it gets a modal the
 *  user has to dismiss rather than a line that can scroll away unnoticed. */
function CredentialDialog({
  deviceName,
  credential,
  onClose,
}: {
  deviceName: string;
  credential: string;
  onClose: () => void;
}) {
  return (
    <Dialog title={`New credential for ${deviceName}`} onClose={onClose} maxWidth="max-w-lg">
      <div className="space-y-3">
        <p className="text-compact text-warning-200">
          Shown once. Write it to the host's credential file before reconnecting — the
          previous credential no longer works.
        </p>
        <code className="block select-all break-all rounded-sm bg-zinc-950 p-3 text-compact text-content-secondary">
          {credential}
        </code>
        <div className="flex justify-end">
          <CopyCredential value={credential} />
        </div>
      </div>
    </Dialog>
  );
}

function CopyCredential({ value }: { value: string }) {
  const [copied, setCopied] = useState(false);
  return (
    <Button
      action="copy"
      variant="secondary"
      controlSize="compact"
      onClick={() => {
        void navigator.clipboard
          .writeText(value)
          .then(() => {
            setCopied(true);
            setTimeout(() => setCopied(false), 1500);
          })
          .catch(() => notify.error("Clipboard is blocked — select the text and copy manually."));
      }}
    >
      {copied ? "Copied" : "Copy credential"}
    </Button>
  );
}
