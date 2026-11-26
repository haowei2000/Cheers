import { AlertTriangle, Hourglass, Laptop, PackageCheck, ShieldCheck } from "lucide-react";
import { ActionButton } from "@/components/ui/action-button";
import { Banner } from "@/components/ui/banner";
import { Button } from "@/components/ui/button";
import { ButtonGroup } from "@/components/ui/button-group";
import { CodeBlock } from "@/components/ui/code-block";
import { Dialog } from "@/components/ui/dialog";
import { HelpLabel } from "@/components/ui/help-text";
import { EntityItem, ItemList } from "@/components/ui/item";
import {
  expandedPermissions,
  installDisposition,
  permissionSummary,
  type ExtensionInstallCandidate,
  type InstalledExtensionIdentity,
} from "./extensionInstall";

export function ExtensionInstallDialog({
  candidate,
  installed,
  busy,
  onConfirm,
  onClose,
}: {
  candidate: ExtensionInstallCandidate;
  installed?: InstalledExtensionIdentity;
  busy: boolean;
  onConfirm: () => void;
  onClose: () => void;
}) {
  const { extension } = candidate;
  const manifest = extension.manifest;
  const disposition = installDisposition(extension, installed);
  const permissions = permissionSummary(manifest);
  const expanded = expandedPermissions(manifest.permissions ?? {}, installed?.permissions);
  const temporary = candidate.scope === "temporary";
  const action = temporary ? "Load" : disposition === "update" ? "Update" : disposition === "replace" ? "Replace" : "Install";
  const scope = temporary ? "This session only" : "This Mac";

  return <Dialog title={`${action} ${manifest.title}`} onClose={() => !busy && onClose()} maxWidth="max-w-lg">
    <ItemList presentationLevel="medium" controlSize="regular">
      <EntityItem
        leading={temporary ? <Hourglass className="h-4 w-4 text-warning-300" aria-hidden="true" /> : <Laptop className="h-4 w-4 text-success-300" aria-hidden="true" />}
        title={<HelpLabel help={manifest.description}>{manifest.title} · {manifest.version}</HelpLabel>}
        subtitle={`${scope} · ${candidate.sourceLabel}`}
      />
    </ItemList>

    {disposition === "already" && <Banner severity="success" icon={PackageCheck}>This exact package is already installed.</Banner>}
    {disposition === "replace" && <Banner severity="warning" icon={AlertTriangle}>The installed version is {installed?.version}. This package is not a newer SemVer release and will replace the existing bytes.</Banner>}
    {manifest.permissions?.network === "unrestricted" && <Banner severity="warning" icon={AlertTriangle}>This renderer may send rendered content to any HTTP(S) or WebSocket destination.</Banner>}
    {expanded.length > 0 && installed && <Banner severity="warning" icon={ShieldCheck}>New permissions: {expanded.join(", ")}</Banner>}

    <dl className="grid grid-cols-[auto_1fr] items-center gap-x-4 gap-y-2 rounded-sm bg-control/50 px-3 py-3 text-compact">
      <dt className="text-content-muted">Contributes</dt><dd className="text-content-secondary">{manifest.contributes.scenes?.length ?? 0} Collections · {manifest.contributes.renderers?.length ?? 0} renderers · {manifest.contributes.automations?.length ?? 0} automations</dd>
      <dt className="text-content-muted">Permissions</dt><dd className="wrap-break-word text-content-secondary">{permissions.length ? permissions.join(", ") : "None"}</dd>
      <dt className="text-content-muted">Network</dt><dd className="text-content-secondary">{manifest.permissions?.network === "unrestricted" ? "Unrestricted" : "Blocked by CSP"}</dd>
      <dt className="text-content-muted">SHA-256</dt><dd className="min-w-0"><CodeBlock code={extension.sha256} copyable copyLabel="Copy SHA-256" surface="canvas" /></dd>
    </dl>

    <p className="text-compact text-content-muted">{temporary
      ? "Loading activates this package for the current session only — nothing is stored, and it is gone when you reload. Its renderer runs as soon as a file selects it."
      : "Installation validates and stores the package without running code. A personal renderer starts only after you select it for a file."}</p>
    <ButtonGroup label="Install confirmation actions" className="justify-end">
      <ActionButton action="cancel" context="dialog" accessibleLabel={disposition === "already" ? "Close" : "Cancel"} disabled={busy} onClick={onClose} />
      {disposition !== "already" && (
        <Button
          action={temporary ? "loadTemporarily" : disposition === "update" ? "update" : "install"}
          content="text"
          variant={disposition === "replace" ? "danger" : "primary"}
          controlSize="regular"
          disabled={busy}
          loading={busy}
          onClick={onConfirm}
        >
          {busy ? `${action}…` : action}
        </Button>
      )}
    </ButtonGroup>
  </Dialog>;
}
