import type { DragEvent as ReactDragEvent } from "react";
import { locatorToContextItem, type ContextItem } from "./contextPick";

/** Dedicated MIME type for dragging any Cheers URI-backed entity into the composer. */
export const CHEERS_CONTEXT_MIME = "application/x-cheers-context";

export interface CheersDragPayload {
  uri: string;
  label?: string;
  item?: ContextItem;
}

/** Spread onto any URI-backed row/card to make it draggable into the composer.
 *  Also writes the canonical `cheers:` URI to `text/plain` so external drops stay useful. */
export function cheersDragProps(payload: CheersDragPayload) {
  return {
    draggable: true,
    onDragStart: (event: ReactDragEvent<HTMLElement>) => {
      event.dataTransfer.setData(CHEERS_CONTEXT_MIME, JSON.stringify(payload));
      event.dataTransfer.setData("text/plain", payload.uri);
      event.dataTransfer.effectAllowed = "copy";
    },
  };
}

export function hasCheersDragData(dataTransfer: DataTransfer): boolean {
  return Array.from(dataTransfer.types).includes(CHEERS_CONTEXT_MIME);
}

/** Resolve a dropped Cheers drag payload into a `ContextItem` chip.
 *  Prefers the structured `CHEERS_CONTEXT_MIME` payload and falls back to plain `cheers:` URIs. */
export function readCheersDragItem(dataTransfer: DataTransfer): ContextItem | null {
  const raw = dataTransfer.getData(CHEERS_CONTEXT_MIME);
  if (raw) {
    try {
      const parsed = JSON.parse(raw) as Partial<CheersDragPayload>;
      if (parsed.item && typeof parsed.item.id === "string" && typeof parsed.item.verb === "string") {
        return parsed.item;
      }
      if (typeof parsed.uri === "string") {
        return locatorToContextItem(parsed.uri, parsed.label);
      }
    } catch {
      /* fall through to plain-text URI */
    }
  }

  const plain = dataTransfer.getData("text/plain").trim();
  if (plain.startsWith("cheers:")) {
    return locatorToContextItem(plain);
  }
  return null;
}
