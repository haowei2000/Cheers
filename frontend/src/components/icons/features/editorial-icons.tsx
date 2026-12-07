import type { ReactNode, SVGProps } from "react";
import { cn } from "@/lib/cn";
import { contentIconClasses, type ContentSize } from "@/components/ui/content-size";

export const editorialIconNames = [
  "correspondence",
  "reply",
  "thread",
  "section",
  "edition",
  "editorialDesk",
  "excerpt",
  "attachment",
  "proof",
  "approvalSeal",
  "dispatch",
  "archive",
  "agentMark",
  "bot",
  "fleet",
  "session",
  "taskDocket",
  "diffProof",
  "collection",
  "tab",
  "addContext",
  "annotation",
] as const;

export type EditorialIconName = (typeof editorialIconNames)[number];

export const editorialIconLabels: Record<EditorialIconName, string> = {
  addContext: "Add context",
  annotation: "Annotation",
  correspondence: "Correspondence",
  reply: "Reply",
  thread: "Thread",
  section: "Section / channel",
  edition: "Edition / workspace",
  editorialDesk: "Editorial desk",
  excerpt: "Context excerpt",
  attachment: "Attachment",
  proof: "Proof / plan",
  approvalSeal: "Approval seal",
  dispatch: "Dispatch / notice",
  archive: "Archive",
  agentMark: "Agent mark",
  bot: "Bot",
  fleet: "Fleet",
  session: "Session",
  taskDocket: "Task docket",
  diffProof: "Diff proof",
  collection: "Collection folio",
  tab: "Tab sheet",
};

export const annotationIconPaths = [
  "M4 5.5h16v11H9l-4 3v-3H4z",
  "M8 9h8M8 12.5h6",
] as const;

/** Shared non-React markup for CodeMirror gutters and other DOM-only hosts. */
export const annotationIconSvgMarkup = `<svg width="12" height="12" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">${annotationIconPaths.map((d) => `<path d="${d}"/>`).join("")}</svg>`;

const iconArtwork: Record<EditorialIconName, ReactNode> = {
  addContext: (
    <>
      {/* The shared context/annotation silhouette comes from the product mark:
          a primary correspondence bubble with a smaller card connected at its
          upper-right corner. The plus makes this the transient "attach to the
          next prompt" action rather than a durable margin note. */}
      <path d="M3.5 8h11v8.5H8.25L5 19v-2.5H3.5z" />
      <path d="M6.75 11.25h4.5M6.75 14h3" />
      <path d="M13 4.5h7.5v7H18l-1.75 1.75V11.5H13z" />
      <path d="M16.75 6.5v3M15.25 8h3" />
    </>
  ),
  annotation: (
    <>
      {/* A durable note uses one uninterrupted silhouette. The previous
          double-card drawing broke into several short strokes at toolbar size
          and read as visual noise rather than a saved annotation. */}
      {annotationIconPaths.map((d) => <path key={d} d={d} />)}
    </>
  ),
  correspondence: (
    <>
      <path d="M3.75 6.5h16.5v11H3.75z" />
      <path d="m4.5 7.25 7.5 5.5 7.5-5.5" />
    </>
  ),
  reply: (
    <path d="M20 18.5c-2.25-5-5.75-7-11-7H4.5M9 6.5l-5 5 5 5" />
  ),
  thread: (
    <>
      <path d="M4.5 5.5H8c2.5 0 4 1.5 4 4v5c0 2.5 1.5 4 4 4h3.5" />
      <path d="M4.5 18.5H8c2.5 0 4-1.5 4-4v-5c0-2.5 1.5-4 4-4h3.5" />
    </>
  ),
  section: (
    <>
      <path d="M4 5h16M5.5 9v10M10 9v10M14.5 9v10M19 9v10" />
      <path d="M5.5 9h13.5" />
    </>
  ),
  edition: (
    <>
      <path d="M6 4h12v15H7.5A1.5 1.5 0 0 1 6 17.5z" />
      <path d="M6 4v13.5a1.5 1.5 0 0 1-3 0V7h3M9 8h6M9 12h6" />
    </>
  ),
  editorialDesk: (
    <>
      <path d="M3 11h18M5 11v9M19 11v9" />
      <path d="m8 11 1.5-6h5L16 11" />
    </>
  ),
  excerpt: (
    <>
      <path d="M8 5H5v3M16 5h3v3M19 16v3h-3M8 19H5v-3" />
      <path d="M8.5 10h7M8.5 14h5" />
    </>
  ),
  attachment: <path d="m8.5 12.5 5.75-5.75a3 3 0 0 1 4.25 4.25l-7.25 7.25a4.5 4.5 0 0 1-6.36-6.36l7-7" />,
  proof: <path d="M5 18 12 6l7 12M8 18h8" />,
  approvalSeal: (
    <>
      <circle cx="12" cy="10.5" r="6" />
      <path d="m8.5 16-1 5 4.5-2 4.5 2-1-5M9.25 10.5l1.75 1.75 3.75-4" />
    </>
  ),
  dispatch: <path d="m3.5 5 17 7-17 7 3-7zm3 7h8" />,
  archive: (
    <>
      <path d="M4 8h16v12H4zM3 4h18v4H3z" />
      <path d="M9 12h6" />
    </>
  ),
  agentMark: (
    <>
      <circle cx="12" cy="12" r="3" />
      <path d="M12 3v6M12 15v6M3 12h6M15 12h6M5.75 5.75 10 10M14 14l4.25 4.25M18.25 5.75 14 10M10 14l-4.25 4.25" />
    </>
  ),
  bot: (
    <>
      {/* A bot is a correspondent: the product's speech-bubble silhouette
          given an antenna and two eyes, so it reads as "an agent that writes"
          rather than a generic robot head. */}
      <circle cx="12" cy="3.5" r="1.25" />
      <path d="M12 4.75V7M4 7h16v10H10l-4 3v-3H4z" />
      <path d="M9 11.25v1.5M15 11.25v1.5" />
    </>
  ),
  fleet: (
    <>
      {/* The bot glyph in front of a second card: the same antenna keeps the
          family resemblance, the offset card says "several". Eyes stay on the
          front card only — a second pair turns to noise at 14px. */}
      <circle cx="9.75" cy="3.75" r="1.25" />
      <path d="M9.75 5v3M13 8V4.5h8V13h-3" />
      <path d="M3 8h15v9H9l-3.5 2.5V17H3z" />
      <path d="M7.5 11.75v1.5M13.5 11.75v1.5" />
    </>
  ),
  session: (
    <>
      <path d="M7 4h10M7 20h10M8 4c0 4 1.5 6.25 4 8-2.5 1.75-4 4-4 8M16 4c0 4-1.5 6.25-4 8 2.5 1.75 4 4 4 8" />
    </>
  ),
  taskDocket: (
    <>
      <path d="M7 5h10v15H7zM9 5V3h6v2" />
      <path d="m9.5 12 1.75 1.75L15 9.5" />
    </>
  ),
  diffProof: (
    <>
      <path d="M12 4v16M4 8h6M7 5v6M14 8h6" />
      <path d="M5 16h4M15 16h4" />
    </>
  ),
  collection: (
    <>
      {/* Bound manuscript folio booklet: perimeter */}
      <path d="M5 4.5h14v15H5z" />
      {/* Spine crease dividing binding rail from document cover */}
      <path d="M8.5 4.5v15" />
      {/* Archival thread stitches binding the spine */}
      <path d="M5 8h3.5M5 16h3.5" />
      {/* Ruled title / index lines on the cover */}
      <path d="M12 9.5h4.5M12 13.5h3" />
    </>
  ),
  tab: (
    <>
      {/* Main manuscript card body */}
      <path d="M4.5 7h15v12.5h-15z" />
      {/* Protruding index tab atop the card shoulder */}
      <path d="M4.5 7V4.5h7V7" />
      {/* Ruled handwriting lines on the card */}
      <path d="M8 12h8M8 15.5h5" />
    </>
  ),
};

export interface EditorialIconProps extends Omit<SVGProps<SVGSVGElement>, "name"> {
  name: EditorialIconName;
  title?: string;
  contentSize?: ContentSize;
}

/** Cheers product-semantic icon. Utility actions should keep using platform-native icons. */
export function EditorialIcon({ name, title, contentSize = "regular", className, ...props }: EditorialIconProps) {
  return (
    <svg
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      strokeWidth="1.75"
      strokeLinecap="round"
      strokeLinejoin="round"
      aria-hidden={title ? undefined : true}
      role={title ? "img" : undefined}
      data-content-size={contentSize}
      className={cn(contentIconClasses[contentSize], className)}
      {...props}
    >
      {title ? <title>{title}</title> : null}
      {iconArtwork[name]}
    </svg>
  );
}

export function CollectionIcon({ contentSize, className, ...props }: Omit<EditorialIconProps, "name">) {
  return <EditorialIcon name="collection" contentSize={contentSize} className={className} {...props} />;
}

export function TabIcon({ contentSize, className, ...props }: Omit<EditorialIconProps, "name">) {
  return <EditorialIcon name="tab" contentSize={contentSize} className={className} {...props} />;
}

export function AddContextIcon({ contentSize, className, ...props }: Omit<EditorialIconProps, "name">) {
  return <EditorialIcon name="addContext" contentSize={contentSize} className={className} {...props} />;
}

export function AnnotationIcon({ contentSize, className, ...props }: Omit<EditorialIconProps, "name">) {
  return <EditorialIcon name="annotation" contentSize={contentSize} className={className} {...props} />;
}

export function BotIcon({ contentSize, className, ...props }: Omit<EditorialIconProps, "name">) {
  return <EditorialIcon name="bot" contentSize={contentSize} className={className} {...props} />;
}

export function FleetIcon({ contentSize, className, ...props }: Omit<EditorialIconProps, "name">) {
  return <EditorialIcon name="fleet" contentSize={contentSize} className={className} {...props} />;
}
