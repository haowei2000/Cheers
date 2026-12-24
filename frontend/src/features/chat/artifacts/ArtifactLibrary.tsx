import { useCallback, useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { ChevronRight, Copy, FileText, MessageSquarePlus, Pencil, Plus, RefreshCw, Trash2, Upload, Workflow } from "@/components/icons/actions/action-icons";
import { ConfirmDialog } from "@/components/ui/confirm-dialog";
import { InlineEditActions } from "@/components/ui/inline-edit-actions";
import { useContextSurface, type ContextAction } from "@/components/ui/context-actions";
import { FileGlyph } from "@/components/ui/file-icon";
import { ActionButton } from "@/components/icons/actions/action-button";
import { Button } from "@/components/ui/button";
import { ButtonGroup } from "@/components/ui/button-group";
import { EmptyState } from "@/components/ui/empty-state";
import type { FloatingPanelAction } from "@/components/ui/floating-panel";
import { IconButton } from "@/components/ui/icon-button";
import { Input } from "@/components/ui/input";
import { isComposing } from "@/lib/ime";
import { cn } from "@/lib/cn";
import { Banner } from "@/components/ui/banner";
import { ItemList, WorkbenchItem } from "@/components/ui/item";
import { SurfaceSpinner } from "@/components/ui/spinner";
import type { WorkbenchContext } from "../workbench/context";
import { FilePanel } from "../workbench/panels/FilePanel";
import { ArtifactLens } from "../workbench/lens/ArtifactLens";
import { formatOf } from "../workbench/renderers/formats";
import { FileContentPreview } from "../FilePreviewModal";
import { locatorToContextItem, useContextPickStore } from "../context/contextPick";
import { cheersDragProps } from "../context/dragUri";
import { parseLocator } from "../locator";
import { artifactEditorClient, makeArtifactClient, type Artifact, type ArtifactContent } from "./client";
import { ArtifactViewChanges } from "./ArtifactViewChanges";
import { artifactPathFor, isTextUploadFile } from "./newCanvas";
import { artifactType, availabilityLabel } from "./presentation";

export interface ArtifactLibraryChrome {
  context?: ReactNode;
  actions: FloatingPanelAction[];
}

/** One shared library for authored documents and delivered files. FilePanel is
 * still the source/preview editing host, so there is no second editing buffer. */
export function ArtifactLibrary({ ctx, target, onDirtyChange, onChromeChange }: {
  ctx: WorkbenchContext; target?: string; onDirtyChange?: (dirty: boolean) => void;
  onChromeChange?: (chrome: ArtifactLibraryChrome) => void;
}) {
  const client = useMemo(() => makeArtifactClient(ctx.sendResourceReq, ctx.channelId), [ctx.sendResourceReq, ctx.channelId]);
  const [items, setItems] = useState<Artifact[]>([]);
  const [next, setNext] = useState<string | null>(null);
  const [selected, setSelected] = useState<Artifact | null>(null);
  const [currentFolder, setCurrentFolder] = useState<string>("");
  const [loading, setLoading] = useState(true);
  const [opening, setOpening] = useState(false);
  const [error, setError] = useState<string | null>(null);
  // The name being typed for a new canvas; null when the field is closed. The key is
  // fixed per opened field and name, so a retried Enter replays instead of colliding
  // with the canvas it already created.
  const [canvasName, setCanvasName] = useState<string | null>(null);
  const createKey = useRef("");
  const [creating, setCreating] = useState(false);
  const [dragActive, setDragActive] = useState(false);
  const uploadInputRef = useRef<HTMLInputElement>(null);
  const [renameTarget, setRenameTarget] = useState<Artifact | null>(null);
  const [renameValue, setRenameValue] = useState("");
  const [renaming, setRenaming] = useState(false);
  const [deleteTarget, setDeleteTarget] = useState<Artifact | null>(null);
  const [deleting, setDeleting] = useState(false);
  const naming = canvasName !== null;
  const nameField = useRef<HTMLInputElement>(null);
  const renameField = useRef<HTMLInputElement>(null);
  useEffect(() => { if (renameTarget) renameField.current?.focus(); }, [renameTarget]);
  // The field opens because the person pressed "New canvas"; typing is the next step.
  useEffect(() => { if (naming) nameField.current?.focus(); }, [naming]);
  const generation = useRef(0);
  const openingGeneration = useRef(0);
  const dirty = useRef(false);
  const [hasEdits, setHasEdits] = useState(false);
  const reportDirty = useCallback((value: boolean) => {
    dirty.current = value;
    setHasEdits(value);
    onDirtyChange?.(value);
  }, [onDirtyChange]);
  const addContext = useContextPickStore((state) => state.add);

  const refresh = useCallback(async (before?: string) => {
    const request = ++generation.current;
    setLoading(true);
    setError(null);
    try {
      const page = await client.list(before);
      if (request !== generation.current) return;
      setItems((current) => before
        ? [...new Map([...current, ...page.artifacts].map((item) => [item.artifact_id, item])).values()]
        : page.artifacts);
      setNext(page.next_cursor);
    } catch (reason) {
      if (request === generation.current) setError(reason instanceof Error ? reason.message : "Could not load artifacts");
    } finally {
      if (request === generation.current) setLoading(false);
    }
  }, [client]);

  useEffect(() => {
    const requests = generation;
    void refresh();
    return () => { requests.current++; };
  }, [refresh, ctx.filesTick]);

  const open = useCallback(async (uri: string) => {
    if (dirty.current) { setError("Save or discard your changes before opening another artifact."); return; }
    const request = ++openingGeneration.current;
    setOpening(true);
    setError(null);
    try {
      const artifact = await (uri.startsWith("cheers:") ? client.resolve(uri) : client.resolvePath(uri));
      if (request === openingGeneration.current) setSelected(artifact);
    } catch (reason) {
      if (request === openingGeneration.current) setError(reason instanceof Error ? reason.message : "Could not open artifact");
    } finally {
      if (request === openingGeneration.current) setOpening(false);
    }
  }, [client]);

  const createCanvas = async () => {
    const spec = artifactPathFor(canvasName ?? "", currentFolder);
    if (!spec) { setCanvasName(null); return; }
    setCreating(true);
    setError(null);
    try {
      const { artifact } = await client.create(spec.path, spec.initialContent, `${createKey.current}:${spec.path}`);
      setCanvasName(null);
      // Supersede an open started while this create was in flight; that open no longer
      // clears its own spinner, so this does.
      openingGeneration.current++;
      setOpening(false);
      setSelected(artifact);
      void refresh();
    } catch (reason) {
      setError(reason instanceof Error ? reason.message : "Could not create the artifact");
    } finally {
      setCreating(false);
    }
  };

  const handleDroppedFiles = async (fileList: FileList) => {
    const files = Array.from(fileList);
    if (files.length === 0) return;
    setError(null);
    const rejected: string[] = [];
    const folder = currentFolder.trim().replace(/^\/+|\/+$/g, "");
    let createdCount = 0;

    for (const file of files) {
      if (!isTextUploadFile(file)) {
        rejected.push(file.name);
        continue;
      }
      const path = folder ? `${folder}/${file.name}` : file.name;
      try {
        const text = await file.text();
        await client.create(path, text, crypto.randomUUID());
        createdCount += 1;
      } catch (reason) {
        setError(reason instanceof Error ? reason.message : `Could not upload ${file.name}`);
      }
    }

    if (createdCount > 0) void refresh();
    if (rejected.length > 0) {
      setError(`Only text files can be dropped into Artifacts for now (skipped: ${rejected.join(", ")}).`);
    }
  };

  const startRename = (artifact: Artifact) => {
    setError(null);
    setRenameTarget(artifact);
    setRenameValue(artifact.path ?? artifact.title);
  };

  const submitRename = async () => {
    if (!renameTarget || renaming) return;
    const nextPath = renameValue.trim();
    if (!nextPath || nextPath === renameTarget.path) {
      setRenameTarget(null);
      return;
    }
    setRenaming(true);
    setError(null);
    try {
      const { artifact } = await client.rename(renameTarget.artifact_id, nextPath, renameTarget.version);
      setRenameTarget(null);
      if (selected?.artifact_id === artifact.artifact_id) setSelected(artifact);
      void refresh();
    } catch (reason) {
      setError(reason instanceof Error ? reason.message : "Could not rename the artifact");
    } finally {
      setRenaming(false);
    }
  };

  const confirmDelete = async () => {
    if (!deleteTarget || deleting) return;
    setDeleting(true);
    setError(null);
    try {
      await client.remove(deleteTarget.artifact_id, deleteTarget.version);
      if (selected?.artifact_id === deleteTarget.artifact_id) setSelected(null);
      setDeleteTarget(null);
      void refresh();
    } catch (reason) {
      setError(reason instanceof Error ? reason.message : "Could not delete the artifact");
    } finally {
      setDeleting(false);
    }
  };

  useEffect(() => {
    const requests = openingGeneration;
    if (dirty.current) { setError("Save or discard your changes before opening another artifact."); return; }
    setSelected(null);
    if (target) void open(target);
    return () => { requests.current++; };
  }, [target, open]);

  // Metadata changes refresh availability while the existing editor owns dirty
  // content and conflict resolution. Do not remount the editor on every version.
  const selectedId = selected?.artifact_id;
  const editorFs = useMemo(() => selected
    ? artifactEditorClient(ctx.fs, ctx.sendResourceReq, ctx.channelId, selected) : ctx.fs,
  [ctx.fs, ctx.sendResourceReq, ctx.channelId, selected]);
  useEffect(() => {
    if (!selectedId) return;
    let alive = true;
    void client.get(selectedId).then((item) => {
      if (!alive) return;
      if (dirty.current) {
        // A rename/deletion must not unmount an editor containing local changes.
        setError("This artifact changed. Save or discard your edits before refreshing.");
        return;
      }
      setSelected(item);
    }).catch((reason) => {
      if (alive) setError(reason instanceof Error ? reason.message : "Could not refresh artifact");
    });
    return () => { alive = false; };
  }, [client, selectedId, ctx.filesTick]);

  const targetLocator = target ? parseLocator(target) : null;
  const { folders, directItems } = useMemo(() => {
    const prefix = currentFolder ? `${currentFolder}/` : "";
    const folderCounts = new Map<string, number>();
    const files: Artifact[] = [];
    for (const item of items) {
      const rel = (item.path || item.title).replace(/^\/+/, "");
      if (prefix && !rel.startsWith(prefix)) continue;
      const rest = prefix ? rel.slice(prefix.length) : rel;
      const slash = rest.indexOf("/");
      if (slash > 0) {
        const name = rest.slice(0, slash);
        folderCounts.set(name, (folderCounts.get(name) ?? 0) + 1);
      } else {
        files.push(item);
      }
    }
    const sortedFolders = Array.from(folderCounts.entries())
      .sort(([a], [b]) => a.localeCompare(b))
      .map(([name, count]) => ({
        name,
        path: prefix ? `${prefix}${name}` : name,
        count,
      }));
    return { folders: sortedFolders, directItems: files };
  }, [currentFolder, items]);

  const chromeRef = useRef(onChromeChange);
  chromeRef.current = onChromeChange;

  useEffect(() => {
    if (!chromeRef.current) return;
    if (selected) {
      chromeRef.current({
        context: (
          <div className="flex min-w-0 items-center gap-1">
            <ActionButton
              action="back"
              context="windowChrome"
              controlSize="compact"
              accessibleLabel="Back to artifacts"
              disabled={hasEdits}
              onClick={() => { openingGeneration.current++; setSelected(null); setOpening(false); }}
            />
            <span className="min-w-0 truncate font-utility text-compact font-medium text-content-primary">
              {selected.title}
            </span>
          </div>
        ),
        actions: [],
      });
      return;
    }

    chromeRef.current({
      context: currentFolder ? (
        <div className="flex min-w-0 items-center gap-1">
          <ActionButton
            action="back"
            context="windowChrome"
            controlSize="compact"
            accessibleLabel="Up one folder"
            onClick={() => {
              const idx = currentFolder.lastIndexOf("/");
              setCurrentFolder(idx > 0 ? currentFolder.slice(0, idx) : "");
            }}
          />
          <span className="min-w-0 truncate font-utility text-regular font-medium text-content-primary">{currentFolder}</span>
        </div>
      ) : undefined,
      actions: [
        {
          id: "refresh",
          label: "Refresh",
          priority: "secondary",
          icon: RefreshCw,
          disabled: hasEdits,
          onSelect: () => { void refresh(); },
        },
        {
          id: "upload-artifact",
          label: "Upload file",
          priority: "secondary",
          icon: Upload,
          disabled: hasEdits,
          control: (
            <IconButton
              label="Upload file"
              controlSize="compact"
              disabled={hasEdits}
              onClick={() => uploadInputRef.current?.click()}
            >
              <Upload className="h-3.5 w-3.5" aria-hidden="true" />
            </IconButton>
          ),
          onSelect: () => uploadInputRef.current?.click(),
        },
        {
          id: "new-canvas",
          label: "New artifact",
          priority: "primary",
          icon: Plus,
          disabled: naming,
          control: (
            <IconButton
              label="New artifact"
              controlSize="compact"
              disabled={naming}
              onClick={() => { createKey.current = crypto.randomUUID(); setCanvasName(""); }}
            >
              <Plus className="h-3.5 w-3.5" aria-hidden="true" />
            </IconButton>
          ),
          onSelect: () => { createKey.current = crypto.randomUUID(); setCanvasName(""); },
        },
      ],
    });
  }, [addContext, ctx.channelId, currentFolder, hasEdits, naming, open, refresh, selected]);

  return <div className="flex h-full min-h-0 flex-col">
    {/* design-system-native: file-input */}
    <input
      ref={uploadInputRef}
      type="file"
      aria-label="Upload artifact files"
      multiple
      className="hidden"
      onChange={(event) => {
        if (event.target.files) void handleDroppedFiles(event.target.files);
        event.target.value = "";
      }}
    />
    {!onChromeChange && (
    <div className="flex items-center justify-between gap-2 border-b border-control/60 px-3 py-2">
      {selected ? (
        <>
          <ButtonGroup label="Artifact navigation" controlSize="compact">
            <ActionButton action="back" context="windowChrome" accessibleLabel="Back to artifacts"
              disabled={hasEdits}
              onClick={() => { openingGeneration.current++; setSelected(null); setOpening(false); }} />
            <ActionButton action="refresh" context="windowChrome" accessibleLabel="Refresh artifact"
              disabled={hasEdits}
              onClick={() => { void refresh(); void open(selected.uri); }} />
          </ButtonGroup>
          <span className="min-w-0 flex-1 truncate font-utility text-regular font-medium text-content-primary">{selected.title}</span>
          <ButtonGroup label="Artifact actions" controlSize="compact">
            {selected.source_kind === "text" && selected.path && selected.availability === "ready" && (
              <>
                <IconButton
                  label="Rename artifact"
                  controlSize="compact"
                  disabled={hasEdits}
                  onClick={() => startRename(selected)}
                >
                  <Pencil className="h-3.5 w-3.5" aria-hidden="true" />
                </IconButton>
                <IconButton
                  label="Delete artifact"
                  tone="danger"
                  controlSize="compact"
                  disabled={hasEdits}
                  onClick={() => setDeleteTarget(selected)}
                >
                  <Trash2 className="h-3.5 w-3.5" aria-hidden="true" />
                </IconButton>
              </>
            )}
            <ActionButton action="copy" context="security" accessibleLabel="Copy artifact link"
              onClick={() => { void navigator.clipboard.writeText(selected.uri).catch(() => setError("Could not copy the link")); }} />
            <Button action="addContext" content="icon" variant="ghost" aria-label="Add artifact to context" onClick={() => {
              const item = locatorToContextItem(selected.uri, selected.title);
              if (item) addContext(ctx.channelId, item);
            }} />
          </ButtonGroup>
        </>
      ) : (
        <>
          <span className="min-w-0 flex-1 truncate font-utility text-regular font-medium text-content-primary">Artifacts</span>
          <ButtonGroup label="Artifact library actions" controlSize="compact">
            <ActionButton action="refresh" context="windowChrome" accessibleLabel="Refresh artifacts"
              disabled={hasEdits}
              onClick={() => { void refresh(); }} />
            <IconButton
              label="Upload file"
              controlSize="compact"
              disabled={hasEdits}
              onClick={() => uploadInputRef.current?.click()}
            >
              <Upload className="h-3.5 w-3.5" aria-hidden="true" />
            </IconButton>
            <ActionButton action="add" context="toolbar" accessibleLabel="New artifact"
              disabled={naming}
              onClick={() => { createKey.current = crypto.randomUUID(); setCanvasName(""); }} />
          </ButtonGroup>
        </>
      )}
    </div>
    )}
    {error && <Banner severity="error">{error}</Banner>}
    {renameTarget && (
      <div className="flex items-center gap-2 border-b border-control/60 px-3 py-2">
        <Input
          ref={renameField}
          aria-label="New artifact path"
          controlSize="compact"
          value={renameValue}
          disabled={renaming}
          onChange={(event) => setRenameValue(event.target.value)}
          onKeyDown={(event) => {
            if (isComposing(event)) return;
            if (event.key === "Enter") { event.preventDefault(); void submitRename(); }
            if (event.key === "Escape") setRenameTarget(null);
          }}
        />
        <InlineEditActions
          label="artifact path"
          editing
          saving={renaming}
          onEdit={() => {}}
          onSave={() => void submitRename()}
          onCancel={() => setRenameTarget(null)}
        />
      </div>
    )}
    {opening ? <SurfaceSpinner /> : selected ? (
      selected.availability !== "ready" ? <Banner severity="warning">
        {availabilityLabel[selected.availability]}. {selected.availability === "expired" ? "Ask the author to deliver a new copy." : "This artifact is not available to open."}
      </Banner> : selected.source_kind === "text" && selected.path ? (
        <FilePanel key={selected.artifact_id} initialTreeOpen={false} showTree={false} onDirtyChange={reportDirty} ctx={{ ...ctx,
          fs: editorFs,
          artifactId: selected.artifact_id,
          openTarget: selected.path,
          openInspectableId: targetLocator?.kind === "desk" || targetLocator?.kind === "artifact" ? targetLocator.inspectableId : undefined,
        }} />
      ) : <AttachmentContent key={selected.artifact_id} artifact={selected} ctx={ctx} />
    ) : <div
      className={cn(
        "min-h-0 flex-1 overflow-y-auto p-3 transition-colors",
        dragActive && "rounded-sm bg-selected/20 ring-1 ring-inset ring-accent-400/60",
      )}
      aria-busy={loading}
      onDragOver={(event) => {
        if (!event.dataTransfer.types.includes("Files")) return;
        event.preventDefault();
        event.dataTransfer.dropEffect = "copy";
        if (!dragActive) setDragActive(true);
      }}
      onDragLeave={(event) => {
        if (event.currentTarget.contains(event.relatedTarget as Node | null)) return;
        setDragActive(false);
      }}
      onDrop={(event) => {
        if (!event.dataTransfer.files?.length) return;
        event.preventDefault();
        setDragActive(false);
        void handleDroppedFiles(event.dataTransfer.files);
      }}
    >
      {naming && <div className="mb-3 flex items-center gap-2 px-1">
        <Workflow className="h-4 w-4 shrink-0 text-content-muted" aria-hidden="true" />
        <Input ref={nameField} value={canvasName} disabled={creating} aria-label="New artifact name"
          placeholder="File or canvas name, e.g. notes.md or roadmap" controlSize="compact" className="flex-1"
          onChange={(event) => setCanvasName(event.target.value)}
          onKeyDown={(event) => {
            if (isComposing(event)) return;
            if (event.key === "Enter") { event.preventDefault(); void createCanvas(); }
            else if (event.key === "Escape") setCanvasName(null);
          }}
          onBlur={() => { if (!canvasName.trim() && !creating) setCanvasName(null); }} />
      </div>}
      <ArtifactViewChanges items={items} client={client} ctx={ctx} onRenamed={() => { void refresh(); }} />
      {(folders.length > 0 || directItems.length > 0) && (
        <ItemList presentationLevel="medium" controlSize="regular" aria-label="Artifacts">
          {folders.map((folder) => (
            <WorkbenchItem
              key={`folder:${folder.path}`}
              title={folder.name}
              leading={<FileGlyph isDir name={folder.name} size={18} />}
              status={`${folder.count} ${folder.count === 1 ? "item" : "items"}`}
              trailing={<ChevronRight className="h-4 w-4 text-content-muted" aria-hidden="true" />}
              onClick={() => setCurrentFolder(folder.path)}
            />
          ))}
          {directItems.map((item) => (
            <ArtifactListRow
              key={item.artifact_id}
              item={item}
              onOpen={() => { void open(item.uri); }}
              onCopyLink={() => {
                void navigator.clipboard.writeText(item.uri).catch(() => setError("Could not copy the link"));
              }}
              onAddToContext={() => {
                const picked = locatorToContextItem(item.uri, item.title);
                if (picked) addContext(ctx.channelId, picked);
              }}
              onRefresh={() => { void refresh(); }}
              onRename={item.source_kind === "text" && item.path && item.availability === "ready"
                ? () => startRename(item)
                : undefined}
              onDelete={item.source_kind === "text" && item.path && item.availability === "ready"
                ? () => setDeleteTarget(item)
                : undefined}
            />
          ))}
        </ItemList>
      )}
      {loading ? <SurfaceSpinner /> : folders.length === 0 && directItems.length === 0 && !error ? (
        <EmptyState
          icon={FileText}
          title="No artifacts yet"
          hint="Upload a file or ask a Bot to create one."
        />
      ) : null}
      {next && <div className="mt-3 flex justify-center"><Button action="more" variant="secondary" disabled={loading} onClick={() => { void refresh(next); }}>Load more</Button></div>}
    </div>}
    {deleteTarget && (
      <ConfirmDialog
        title="Delete artifact?"
        confirmAction="delete"
        busy={deleting}
        onClose={() => setDeleteTarget(null)}
        onConfirm={() => void confirmDelete()}
      >
        <p className="text-regular text-content-secondary">
          &ldquo;{deleteTarget.title}&rdquo; will be permanently removed from this channel.
        </p>
      </ConfirmDialog>
    )}
  </div>;
}

function ArtifactListRow({
  item,
  onOpen,
  onCopyLink,
  onAddToContext,
  onRefresh,
  onRename,
  onDelete,
}: {
  item: Artifact;
  onOpen: () => void;
  onCopyLink: () => void;
  onAddToContext: () => void;
  onRefresh: () => void;
  onRename?: () => void;
  onDelete?: () => void;
}) {
  const rowRef = useRef<HTMLDivElement>(null);
  const surface = useContextSurface({
    surfaceRef: rowRef,
    actions: (): ContextAction[] => [
      {
        id: "copy-link",
        label: "Copy link",
        icon: <Copy className="h-4 w-4" />,
        group: "primary",
        run: onCopyLink,
      },
      {
        id: "add-context",
        label: "Add to context",
        icon: <MessageSquarePlus className="h-4 w-4" />,
        group: "primary",
        run: onAddToContext,
      },
      {
        id: "refresh",
        label: "Refresh",
        icon: <RefreshCw className="h-4 w-4" />,
        group: "secondary",
        run: onRefresh,
      },
      ...(onRename ? [{
        id: "rename",
        label: "Rename",
        icon: <Pencil className="h-4 w-4" />,
        group: "secondary",
        run: onRename,
      } satisfies ContextAction] : []),
      ...(onDelete ? [{
        id: "delete",
        label: "Delete",
        icon: <Trash2 className="h-4 w-4" />,
        group: "danger",
        run: onDelete,
      } satisfies ContextAction] : []),
    ],
  });

  return (
    <div
      ref={rowRef}
      {...surface}
      {...cheersDragProps({
        uri: item.uri,
        label: item.title,
        item: locatorToContextItem(item.uri, item.title) ?? undefined,
      })}
    >
      <WorkbenchItem
        title={item.title}
        leading={
          artifactType(item) === "Canvas"
            ? <Workflow className="h-4 w-4" aria-hidden="true" />
            : <FileGlyph name={item.title} size={18} />
        }
        status={item.availability === "ready" ? artifactType(item) : availabilityLabel[item.availability]}
        trailing={<ChevronRight className="h-4 w-4 text-content-muted" aria-hidden="true" />}
        onClick={onOpen}
      />
    </div>
  );
}

function AttachmentContent({ artifact, ctx }: { artifact: Artifact; ctx: WorkbenchContext }) {
  const format = formatOf(artifact.title);
  const interactive = format === "html" || format === "react";
  const [content, setContent] = useState<ArtifactContent | null>(null);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    if (!interactive) return;
    let alive = true;
    void makeArtifactClient(ctx.sendResourceReq, ctx.channelId).read(artifact.artifact_id)
      .then((value) => { if (alive) setContent(value); })
      .catch((reason) => { if (alive) setError(reason instanceof Error ? reason.message : "Could not load preview"); });
    return () => { alive = false; };
  }, [artifact.artifact_id, ctx.channelId, ctx.sendResourceReq, interactive]);
  if (error) return <Banner severity="error">{error}</Banner>;
  if (interactive && !content) return <SurfaceSpinner />;
  if (interactive && content?.content && !content.truncated) return <ArtifactLens
    data={content.content} path={artifact.title} mode={format === "html" ? "html" : "react"}
    config={undefined} readOnly onChange={() => {}} openLocator={ctx.openLocator}
    onFormSubmit={({ actionId, formData }) => ctx.composeMessage?.(`[Action ${actionId}] ${JSON.stringify(formData)}`)} />;
  return <div className="flex min-h-0 flex-1 flex-col overflow-hidden p-4">
    {interactive && <Banner severity="warning" className="mb-3 shrink-0">{content?.note ?? "Preview unavailable. Download the complete file."}</Banner>}
    <FileContentPreview file={{
      file_id: artifact.source_id,
      original_filename: artifact.title,
      content_type: artifact.content_type ?? undefined,
      size_bytes: artifact.size_bytes,
    }} />
  </div>;
}
