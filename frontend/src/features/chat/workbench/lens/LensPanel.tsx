import { ActionButton } from "@/components/icons";
import { pointRect, useContextActions } from "@/components/ui/context-actions";
import { AddContextIcon, AnnotationIcon } from "@/components/icons";
import { rangedFileContextItem, workbenchFileContextItem, locatorToContextItem, useContextPickStore, type ContextItem } from "@/features/chat/context/contextPick";
import { Code2, Copy, Trash2 } from "@/components/icons/actions/action-icons";
import { useEffect, useMemo, useRef } from "react";
import toast from "react-hot-toast";
import type { FsClient } from "../fsClient";
import { canEditData, canPatch, useFileSession, type FileSession } from "../jsonFile";
import { annotationsFor, notesOnTarget, type AnnotationDoc } from "../annotations";
import type { LensContextTarget, LensProps } from "./registry";
import { getLens } from "./registry";
import { inspectableIdLineRange, sourcePathLineRange, uniqueSourceTextRange } from "../contextSource";
import { LensAnnotationOverlay } from "./LensAnnotationOverlay";
import type { InteractionDispatcher } from "../interaction";

// One built-in lens over one file SESSION. The session is owned by the host, because the
// host is what shows the file's other view: Raw and Preview must be the same buffer, the
// same version and the same dirty flag, or a mode switch silently shows two answers for
// one file. `LensPanel` below is the standalone case — a host with no second view.
export function LensView({
  session,
  lensId,
  config,
  channelId,
  standalone,
  annotations,
  activeAnnotationId,
  onSelectAnnotation,
  onRevealSource,
  openLocator,
  artifactRefs,
  inspectorActive,
  onFormSubmit,
  artifactId,
  onInteraction,

}: {
  session: FileSession;
  lensId: string;
  config?: unknown;
  channelId: string;
  /** Notes anchored into this file, and the host's way of taking a new one. Absent when
   *  the host has nowhere to compose one — the menu then offers only the pick. */
  annotations?: {
    doc: AnnotationDoc;
    onAnnotate: (target: LensContextTarget, at: { x: number; y: number }) => void;
    onRemove: (id: string) => void;
  };
  activeAnnotationId?: string | null;
  onSelectAnnotation?: (id: string) => void;
  onRevealSource?: (line: number) => void;
  /** This lens is the file's whole UI, so it renders the session's own chrome (Save,
   *  status). False when the host has a Raw view over the same session and its own
   *  header: one buffer must not grow two Save buttons or report "Saved" twice. */
  standalone?: boolean;
  openLocator?: (uri: string) => void;
  artifactRefs?: LensProps["artifactRefs"];
  inspectorActive?: boolean;
  artifactId?: string;
  onFormSubmit?: (data: { actionId: string; formData: Record<string, unknown> }) => void;
  onInteraction?: InteractionDispatcher;
}) {
  const lens = getLens(lensId);
  const { open } = useContextActions();
  const addContext = useContextPickStore((state) => state.add);
  const { path, data, parsedText } = session;

  // The session refuses these anyway (canEditData / canPatch); withdrawing the
  // affordance is the other half — an edit control that always bounces is a promise the
  // host does not keep. See LensProps.readOnly.
  const writable = canEditData(session);
  const patchable = canPatch(session);
  const onOps = patchable ? (ops: Parameters<FileSession["applyOps"]>[0]) => void session.applyOps(ops) : undefined;

  // Right-click on anything a lens can name: what you can do WITH that part of the file.
  // Pick attaches it to the next message; annotate leaves a note on it that outlives the
  // message. Both address the same target the lens handed us, so the two never disagree
  // about which row you meant.
  const requestContextPick: NonNullable<LensProps["requestContextPick"]> = (event, target) => {
    // Resolved against `parsedText`, not `text`: the lens is pointing into the document
    // its data came from, and lines from any other revision would anchor elsewhere.
    const range = target.inspectableId
      ? inspectableIdLineRange(parsedText, target.inspectableId)
      : target.sourceLine && target.sourceLine <= parsedText.split("\n").length
        ? { start: target.sourceLine, end: target.sourceLine }
      : target.sourceText !== undefined
        ? uniqueSourceTextRange(parsedText, target.sourceText)
        : target.sourcePath
          ? sourcePathLineRange(parsedText, target.sourcePath)
          : null;
    const fallbackFileItem: ContextItem | null = path
      ? {
          ...workbenchFileContextItem(path),
          label: target.label ? `${target.label} (${path.split("/").pop() || path})` : (path.split("/").pop() || path),
        }
      : null;
    const resolvedItem: ContextItem | null = target.contextItem
      ?? (artifactId && target.locator?.startsWith("cheers:artifact/") ? locatorToContextItem(target.locator, target.label) : null)
      ?? (target.inspectableId && range ? { ...rangedFileContextItem(path, range.start, range.end), label: target.label } : null)
      ?? (target.locator ? locatorToContextItem(target.locator, target.label) : null)
      ?? (range ? { ...rangedFileContextItem(path, range.start, range.end), label: target.label } : fallbackFileItem);
    event.preventDefault();
    event.stopPropagation();
    const existing = annotations ? notesOnTarget(annotations.doc, path, target) : [];
    const keyboard = "key" in event;
    const origin = keyboard && event.target instanceof HTMLElement ? event.target : event.currentTarget;
    const anchor = keyboard ? origin.getBoundingClientRect() : pointRect(event.clientX, event.clientY);
    open({
      anchor,
      source: keyboard ? "keyboard" : "pointer",
      restoreFocus: origin instanceof HTMLElement ? origin : null,
      actions: [
        {
          id: "add-context",
          label: resolvedItem ? `Add to context` : "Source row unavailable",
          icon: <AddContextIcon className="h-4 w-4" />,
          disabled: !resolvedItem,
          run: () => {
            if (!resolvedItem) return;
            addContext(channelId, resolvedItem);
            const lineDetail = range ? ` (lines ${range.start}-${range.end})` : "";
            toast.success(`Added ${target.label}${lineDetail} to context`);
          },
        },
        ...(target.locator || path ? [{
          id: "copy-locator",
          label: `Copy URI`,
          icon: <Copy className="h-4 w-4" />,
          run: () => {
            const uri = target.locator ?? `cheers:desk/${path}`;
            void navigator.clipboard.writeText(uri);
            toast.success(`Copied ${uri}`);
          },
        }] : []),
        ...(range && onRevealSource ? [{
          id: "reveal-source",
          label: "Open source",
          icon: <Code2 className="h-4 w-4" />,
          run: () => onRevealSource(range.start),
        }] : []),
        ...(target.extraActions ?? []),
        ...(annotations ? [{
          id: "annotate",
          label: `Annotate`,
          icon: <AnnotationIcon className="h-4 w-4" />,
          // The click point travels with the target: the composer opens on the row you
          // right-clicked, not in a chrome slot somewhere else in the panel.
          run: () => annotations.onAnnotate(target, { x: anchor.left, y: anchor.top }),
        }] : []),
        // The notes already on THIS target, listed where they were made — the only place
        // you would think to look for them.
        ...existing.map((note) => ({
          id: `remove-${note.id}`,
          label: `Remove note: ${note.note}`,
          icon: <Trash2 className="h-4 w-4" />,
          group: "danger" as const,
          run: () => annotations?.onRemove(note.id),
        })),
      ],
    });
  };

  const lensContainerRef = useRef<HTMLDivElement>(null);
  const fileNotes = useMemo(
    () => (annotations ? annotationsFor(annotations.doc, path) : []),
    [annotations, path]
  );

  const saveable = standalone && !lens?.viewOnly && !lens?.savesItself;
  return (
    <div className="flex flex-col h-full text-compact">
      <div ref={lensContainerRef} className="relative flex-1 min-h-0 overflow-hidden">
        {lens ? (
          lens.render({
            data,
            path,
            artifactId,
            sourceVersion: session.sourceVersion ?? session.version ?? undefined,
            resourceUri:session.resourceUri,

            config,
            onChange: session.setData,
            onOps,
            readOnly: !writable,
            requestContextPick,
            openLocator,
            artifactRefs,
            inspectorActive,
            onFormSubmit,
            onInteraction,
          })
        ) : (
          <div className="p-3 text-warning-400">Unknown lens: {lensId}</div>
        )}
        <LensAnnotationOverlay
          containerRef={lensContainerRef}
          notes={fileNotes}
          activeAnnotationId={activeAnnotationId}
          onSelectAnnotation={onSelectAnnotation}
        />
      </div>
      {standalone && (session.status || saveable) && (
        <div className="mx-2 mb-2 flex shrink-0 items-center gap-2 rounded-sm bg-panel/50 px-3 py-2">
          <span className="text-compact text-content-muted truncate flex-1">{session.status}</span>
          {saveable && (
            <ActionButton
              action="save"
              context="form"
              accessibleLabel={`Save ${path}`}
              controlSize="regular"
              disabled={!session.dirty}
              onClick={() => void session.save()}
            />
          )}
        </div>
      )}
    </div>
  );
}

// Standalone host: owns the session because nothing above it does. Used where a file has
// only this one view (scene items); a host with a Raw view passes its own session to
// `LensView` instead.
export function LensPanel({
  fs,
  path,
  lensId,
  config,
  channelId,
  reloadTick,
  openLocator,
  artifactRefs,
  inspectorActive,
  onFormSubmit,
  artifactId,
  onInteraction,

}: {
  fs: FsClient;
  path: string;
  lensId: string;
  config?: unknown;
  channelId: string;
  reloadTick?: number;
  openLocator?: (uri: string) => void;
  artifactRefs?: LensProps["artifactRefs"];
  inspectorActive?: boolean;
  artifactId?: string;
  onFormSubmit?: (data: { actionId: string; formData: Record<string, unknown> }) => void;
  onInteraction?: InteractionDispatcher;
}) {
  const session = useFileSession(fs, path);
  // Live-push: the Desk changed on the server (a bot finished writing) — re-pull so the
  // default view of machine-written files (metrics, boards) stays live. An unsaved buffer
  // is never clobbered; `reload(true)` keeps it.
  const seenTick = useRef(reloadTick);
  const reload = session.reload;
  useEffect(() => {
    if (reloadTick === undefined || reloadTick === seenTick.current) return;
    seenTick.current = reloadTick;
    void reload(true);
  }, [reloadTick, reload]);

  return (
    <LensView
      session={session}
      lensId={lensId}
      config={config}
      channelId={channelId}
      standalone
      openLocator={openLocator}
      artifactRefs={artifactRefs}
      inspectorActive={inspectorActive}
      onFormSubmit={onFormSubmit}
      artifactId={artifactId}
      onInteraction={onInteraction}

    />
  );
}
