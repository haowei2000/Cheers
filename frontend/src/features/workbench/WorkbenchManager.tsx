import { CollectionConfirmationItem } from "@/components/ui/collection-manager";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { AlertCircle, CircleCheck, Download, ExternalLink, Laptop, Package, Power, PowerOff, Trash2, Upload } from "lucide-react";
import { ActionButton } from "@/components/ui/action-button";
import { AsyncContent } from "@/components/ui/async-content";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { ButtonGroup } from "@/components/ui/button-group";
import { Banner } from "@/components/ui/banner";
import { EmptyState } from "@/components/ui/empty-state";
import { HelpLabel } from "@/components/ui/help-text";
import { IconButton } from "@/components/ui/icon-button";
import { ItemSection, WorkbenchItem } from "@/components/ui/item";
import { SettingsCard } from "@/components/ui/settings-card";
import { isTauri } from "@/lib/serverConfig";
import {
  downloadCatalogExtension,
  installPersonalExtension,
  listPersonalExtensions,
  removePersonalExtension,
} from "@/lib/desktop";
import { listExtensions, type ExtensionSummary } from "@/features/chat/workbench/extensions/api";
import type { ParsedExtension } from "@/features/chat/workbench/extensions/package";
import { parseExtensionPackageOffThread, parsePersonalExtension } from "@/features/chat/workbench/extensions/parseOffThread";
import {
  isPersonalExtensionDisabled,
  listTemporaryExtensions,
  personalExtensionStatus,
  removeTemporaryExtension,
  setPersonalExtensionDisabled,
  subscribeExtensionRuntime,
} from "@/features/chat/workbench/extensions/runtime";
import {
  clearExtensionInstallIntent,
  EXTENSION_INSTALL_EVENT,
  peekExtensionInstallIntent,
} from "@/lib/extensionInstallIntent";
import { ExtensionInstallDialog } from "./ExtensionInstallDialog";
import {
  compareSemver,
  permissionSummary,
  type ExtensionInstallCandidate,
  type InstalledExtensionIdentity,
  type InstallScope,
} from "./extensionInstall";

const OFFICIAL_CATALOG_URL = "https://haowei2000.github.io/Cheers/plugins.html";
const OFFICIAL_CATALOG_JSON_URL = "https://haowei2000.github.io/Cheers/extensions/catalog.json";

export interface CatalogPackageEntry {
  kind: "package";
  id: string;
  version: string;
  publisher: string;
  category: string;
  featured?: boolean;
  title: { en: string; "zh-CN"?: string };
  description: { en: string; "zh-CN"?: string };
  manifestTitle?: string;
  manifestDescription?: string;
  sha256: string;
  downloadPath: string;
  sourceUrl: string;
  globalCapable: boolean;
  contributes: { scenes: number; renderers: number; automations: number };
  permissions: Record<string, unknown>;
}

export interface CatalogData {
  schemaVersion: number;
  publisher: string;
  entries: (CatalogPackageEntry | { kind: "builtin"; id: string; [key: string]: unknown })[];
}

function reasonMessage(reason: unknown): string {
  return reason instanceof Error ? reason.message : String(reason);
}

export function WorkbenchManager() {
  const desktop = isTauri();
  const [official, setOfficial] = useState<ExtensionSummary[]>([]);
  const [personal, setPersonal] = useState<ParsedExtension[]>([]);
  const [catalogEntries, setCatalogEntries] = useState<CatalogPackageEntry[]>([]);
  const [catalogError, setCatalogError] = useState<string | null>(null);
  const [catalogLoadingState, setCatalogLoadingState] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [candidate, setCandidate] = useState<ExtensionInstallCandidate | null>(null);
  const [installing, setInstalling] = useState(false);
  const [uninstallTarget, setUninstallTarget] = useState<string | null>(null);
  const [uninstalling, setUninstalling] = useState(false);
  const uninstallInFlight = useRef(false);
  const [, setRuntimeRevision] = useState(0);
  const personalRef = useRef<HTMLInputElement>(null);
  const catalogLoading = useRef(false);

  const reload = useCallback(async () => {
    try {
      setOfficial(await listExtensions());
      if (desktop) {
        const stored = await listPersonalExtensions();
        const parsed = await Promise.all(
          stored.map(parsePersonalExtension)
        );
        setPersonal(parsed);
      }
    } catch (reason) {
      setError(reasonMessage(reason));
    }
  }, [desktop]);

  useEffect(() => {
    void reload();
  }, [reload]);

  const loadCatalog = useCallback(async () => {
    setCatalogLoadingState(true);
    setCatalogError(null);
    try {
      const res = await fetch(OFFICIAL_CATALOG_JSON_URL);
      if (!res.ok) throw new Error(`HTTP ${res.status}`);
      const data = (await res.json()) as CatalogData;
      if (Array.isArray(data.entries)) {
        const packages = data.entries.filter((e): e is CatalogPackageEntry => e.kind === "package");
        setCatalogEntries(packages);
      }
    } catch (err) {
      setCatalogError(reasonMessage(err));
    } finally {
      setCatalogLoadingState(false);
    }
  }, []);

  useEffect(() => {
    void loadCatalog();
  }, [loadCatalog]);

  useEffect(() => subscribeExtensionRuntime(() => setRuntimeRevision((value) => value + 1)), []);

  const prepareFile = useCallback(async (file: File, scope: InstallScope) => {
    setError(null);
    try {
      const extension = await parseExtensionPackageOffThread(await file.arrayBuffer(), scope);
      setCandidate({ extension, scope, source: "file", sourceLabel: file.name });
    } catch (reason) {
      setError(reasonMessage(reason));
    }
  }, []);

  const prepareCatalogIntent = useCallback(async () => {
    const intent = peekExtensionInstallIntent();
    if (!desktop || !intent || catalogLoading.current) return;
    catalogLoading.current = true;
    setError(null);
    try {
      const bytes = await downloadCatalogExtension(intent.source, intent.sha256);
      const extension = await parseExtensionPackageOffThread(bytes, "personal");
      if (extension.sha256 !== intent.sha256 || extension.manifest.id !== intent.id || extension.manifest.version !== intent.version) {
        throw new Error("Official catalog metadata does not match the downloaded extension");
      }
      setCandidate({ extension, scope: "personal", source: "official-catalog", sourceLabel: "Cheers official catalog" });
      clearExtensionInstallIntent();
    } catch (reason) {
      clearExtensionInstallIntent();
      setError(reasonMessage(reason));
    } finally {
      catalogLoading.current = false;
    }
  }, [desktop]);

  const installFromCatalog = useCallback(
    async (entry: CatalogPackageEntry, scope: InstallScope) => {
      setError(null);
      try {
        let bytes: Uint8Array;
        if (desktop) {
          bytes = await downloadCatalogExtension(entry.sourceUrl, entry.sha256);
        } else {
          const res = await fetch(entry.sourceUrl);
          if (!res.ok) throw new Error(`Failed to download package: HTTP ${res.status}`);
          bytes = new Uint8Array(await res.arrayBuffer());
        }
        const extension = await parseExtensionPackageOffThread(bytes, scope);
        if (extension.sha256 !== entry.sha256 || extension.manifest.id !== entry.id) {
          throw new Error("Official catalog metadata does not match the downloaded extension");
        }
        setCandidate({ extension, scope, source: "official-catalog", sourceLabel: entry.title.en });
      } catch (reason) {
        setError(reasonMessage(reason));
      }
    },
    [desktop]
  );

  useEffect(() => {
    void prepareCatalogIntent();
    const receive = () => void prepareCatalogIntent();
    window.addEventListener(EXTENSION_INSTALL_EVENT, receive);
    return () => window.removeEventListener(EXTENSION_INSTALL_EVENT, receive);
  }, [prepareCatalogIntent]);

  const installed = useMemo<InstalledExtensionIdentity | undefined>(() => {
    if (!candidate) return undefined;
    const match = personal.find((extension) => extension.manifest.id === candidate.extension.manifest.id);
    return match ? { version: match.manifest.version, sha256: match.sha256, permissions: match.manifest.permissions ?? {} } : undefined;
  }, [candidate, personal]);

  const confirmInstall = useCallback(async () => {
    if (!candidate || installing) return;
    setInstalling(true);
    setError(null);
    try {
      await installPersonalExtension(candidate.extension.manifest.id, candidate.extension.bytes, candidate.extension.sha256);
      setNotice(`Installed on this Mac: ${candidate.extension.manifest.title}`);
      setCandidate(null);
      await reload();
    } catch (reason) {
      setError(reasonMessage(reason));
    } finally {
      setInstalling(false);
    }
  }, [candidate, installing, reload]);

  async function confirmUninstall(id: string) {
    if (uninstallInFlight.current) return;
    uninstallInFlight.current = true;
    setUninstalling(true); setError(null); setNotice(null);
    try {
      await removePersonalExtension(id);
      setPersonal(items => items.filter(item => item.manifest.id !== id));
      setPersonalExtensionDisabled(id, false);
      setUninstallTarget(null);
      setNotice("Extension uninstalled from this Mac");
      await reload();
    } catch (reason) { setError(reasonMessage(reason)); }
    finally { uninstallInFlight.current = false; setUninstalling(false); }
  }

  const temporary = listTemporaryExtensions();

  return (
    <>
      {(error || notice) && (
        <Banner severity={error ? "error" : "success"} icon={error ? AlertCircle : CircleCheck} className="mb-3" onDismiss={() => { setError(null); setNotice(null); }}>
          {error ?? notice}
        </Banner>
      )}
      <SettingsCard
        title="Extension library"
        description="Manage built-in, personal, and verified catalog extensions."
      >
      <ItemSection
        label="Installed extensions"
        presentationLevel="medium"
        controlSize="regular"
        description="Official Workbench from this Gateway release, plus extensions installed on this Mac."
        action={<ButtonGroup label="Installed extension actions">
          <IconButton label="Open official extension catalog" controlSize="compact" onClick={() => { const popup = window.open(OFFICIAL_CATALOG_URL, "_blank", "noopener,noreferrer"); if (popup) popup.opener = null; }}>
            <ExternalLink className="h-3.5 w-3.5" aria-hidden="true" />
          </IconButton>
          {desktop && <IconButton label="Install local extension package" controlSize="compact" onClick={() => personalRef.current?.click()}>
            <Laptop className="h-3.5 w-3.5" aria-hidden="true" />
          </IconButton>}
          {/* design-system-native: file-input */}
          <input ref={personalRef} aria-label="Choose a personal extension package" type="file" accept=".cheers-extension,application/vnd.cheers.extension+zip" className="hidden" onChange={(event) => { const file = event.target.files?.[0]; if (file) void prepareFile(file, "personal"); event.target.value = ""; }} />
        </ButtonGroup>}
      >
        {official.map((extension) => (
          <WorkbenchItem
            key={`official:${extension.id}`}
            title={`${extension.title} · ${extension.version}`}
            leading={<Package className="h-3.5 w-3.5 text-accent-300" />}
            criticalStatus={<Badge tone="accent">Official</Badge>}
            subtitle={`This Gateway release · ${extension.scenes.length} Collections · ${extension.automations.length} Automations`}
          />
        ))}
        {personal.map((extension) => {
          if (uninstallTarget === extension.manifest.id) return <CollectionConfirmationItem
            key={`personal:${extension.manifest.id}`}
            title={extension.manifest.title}
            description="This removes the installed package from this Mac. Collections that use it may stop working."
            action="uninstall" prompt="Uninstall?" busy={uninstalling}
            onCancel={() => { setUninstallTarget(null); setError(null); }}
            onConfirm={() => void confirmUninstall(extension.manifest.id)}
          />;
          const permissions = permissionSummary(extension.manifest);
          const disabled = isPersonalExtensionDisabled(extension.manifest.id);
          const runtime = personalExtensionStatus(extension.manifest.id);
          const status = disabled ? "Disabled" : runtime.status === "failed" ? "Failed" : runtime.status === "running" ? "Running" : "Ready";
          const statusTone = disabled ? "neutral" : runtime.status === "failed" ? "danger" : runtime.status === "running" ? "success" : "neutral";
          const rendererNote = extension.manifest.contributes.renderers?.some((renderer) => !renderer.match || Array.isArray(renderer.match))
            ? " · Preview unavailable: declare match.suffix"
            : "";
          return <WorkbenchItem
            key={`personal:${extension.manifest.id}`}
            title={`${extension.manifest.title} · ${extension.manifest.version}`}
            leading={<Laptop className="h-3.5 w-3.5 text-success-300" />}
            criticalStatus={<Badge tone={statusTone}>{status}</Badge>}
            subtitle={
              <HelpLabel help={runtime.error ?? (permissions.length ? `Permissions: ${permissions.join(", ")}` : "No extra permissions")}>
                <span className={runtime.status === "failed" && !disabled ? "text-danger-400" : undefined}>
                  This Mac · {extension.scenes.length} Collections · {extension.manifest.contributes.renderers?.length ?? 0} Renderer · {extension.manifest.contributes.automations?.length ?? 0} Automations{rendererNote}
                </span>
              </HelpLabel>
            }
            actions={<ButtonGroup label={`${extension.manifest.title} actions`}>
              <IconButton label={`${disabled ? "Enable" : "Disable"} ${extension.manifest.title}`} controlSize="compact" disabled={uninstalling} onClick={() => setPersonalExtensionDisabled(extension.manifest.id, !disabled)}>{disabled ? <Power className="h-3.5 w-3.5" aria-hidden="true" /> : <PowerOff className="h-3.5 w-3.5" aria-hidden="true" />}</IconButton>
              <Button action="uninstall" content="icon" variant="danger" controlSize="compact" aria-label={`Uninstall ${extension.manifest.title}`} title="Uninstall from this Mac" disabled={uninstalling} onClick={() => { setUninstallTarget(extension.manifest.id); setError(null); setNotice(null); }}>
                <Trash2 className="h-3.5 w-3.5" aria-hidden="true" />
              </Button>
            </ButtonGroup>}
          />;
        })}
        {temporary.map(({ extension, status, error: runtimeError }) => {
          const permissions = permissionSummary(extension.manifest);
          const statusLabel = status === "failed" ? "Failed" : status === "running" ? "Running" : "Ready";
          const statusTone = status === "failed" ? "danger" : status === "running" ? "warning" : "neutral";
          const rendererNote = extension.manifest.contributes.renderers?.some((renderer) => !renderer.match || Array.isArray(renderer.match))
            ? " · Preview unavailable: declare match.suffix"
            : "";
          return <WorkbenchItem
            key={`temporary:${extension.manifest.id}`}
            title={`${extension.manifest.title} · ${extension.manifest.version}`}
            leading={<Upload className="h-3.5 w-3.5 text-warning-300" />}
            criticalStatus={<Badge tone={statusTone}>{statusLabel}</Badge>}
            subtitle={
              <HelpLabel help={runtimeError ?? (permissions.length ? `Permissions: ${permissions.join(", ")}` : "No extra permissions")}>
                <span className={status === "failed" ? "text-danger-400" : undefined}>
                  Temporary · {extension.scenes.length} Collections · {extension.manifest.contributes.renderers?.length ?? 0} Renderer{rendererNote}
                </span>
              </HelpLabel>
            }
            actions={<ActionButton action="remove" context="toolbar" controlSize="compact" accessibleLabel={`Remove temporary ${extension.manifest.title}`} onClick={() => removeTemporaryExtension(extension.manifest.id)} />}
          />;
        })}
        {official.length === 0 && personal.length === 0 && temporary.length === 0 && <EmptyState icon={Package} title="No extensions installed" className="py-4" />}
      </ItemSection>

      <ItemSection
        label="Official catalog"
        presentationLevel="medium"
        controlSize="regular"
        className="mt-6"
        description="Verified extensions from the official Cheers catalog."
      >
        <AsyncContent loading={catalogLoadingState && catalogEntries.length === 0} error={catalogError} onRetry={() => void loadCatalog()}>
          {catalogEntries.map((entry) => {
            const isInstalledOfficial = official.find((e) => e.id === entry.id);
            const isInstalledPersonal = personal.find((e) => e.manifest.id === entry.id);
            const installedVer = isInstalledPersonal?.manifest.version ?? isInstalledOfficial?.version;
            const hasUpdate = Boolean(installedVer && compareSemver(entry.version, installedVer) > 0);
            const isInstalled = Boolean(isInstalledOfficial || isInstalledPersonal);
            const targetScope: InstallScope = "personal";
            const canInstall = desktop && (!isInstalled || hasUpdate);

            return (
              <WorkbenchItem
                key={`catalog:${entry.id}`}
                title={`${entry.title.en} · ${entry.version}`}
                leading={<Package className="h-3.5 w-3.5 text-accent-300" />}
                criticalStatus={
                  isInstalled ? (
                    <Badge tone={hasUpdate ? "warning" : "success"}>
                      {hasUpdate ? `Update (${installedVer})` : `Installed (${installedVer})`}
                    </Badge>
                  ) : (
                    <Badge tone="neutral">Official</Badge>
                  )
                }
                subtitle={`${entry.category} · ${entry.contributes.scenes} Collections · ${entry.contributes.renderers} Renderers`}
                actions={
                  canInstall ? (
                    <Button
                      action={hasUpdate ? "update" : "install"}
                      content="iconText"
                      variant="plain"
                      controlSize="compact"
                      label={hasUpdate ? "Update" : "Install"}
                      onClick={() => void installFromCatalog(entry, targetScope)}
                    >
                      <Download className="h-3.5 w-3.5" aria-hidden="true" />
                    </Button>
                  ) : undefined
                }
              />
            );
          })}
          {catalogEntries.length === 0 && !catalogLoadingState && !catalogError && (
            <EmptyState icon={Package} title="No catalog extensions found" className="py-4" />
          )}
        </AsyncContent>
      </ItemSection>
      </SettingsCard>

      {candidate && <ExtensionInstallDialog candidate={candidate} installed={installed} busy={installing} onConfirm={() => void confirmInstall()} onClose={() => { clearExtensionInstallIntent(); setCandidate(null); }} />}
    </>
  );
}
