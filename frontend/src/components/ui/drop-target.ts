import type { DragEvent } from "react";

/** Supplemental copy gesture for a labelled group with its own keyboard controls. */
export function copyDropTarget(
  label: string,
  acceptsPreview: (data: DataTransfer) => boolean,
  setActive: (active: boolean) => void,
  receive: (data: DataTransfer) => boolean,
) {
  return {
    role: "group",
    "aria-label": label,
    onDragOver(event: DragEvent<HTMLElement>) {
      if (!acceptsPreview(event.dataTransfer)) return;
      event.preventDefault();
      event.dataTransfer.dropEffect = "copy";
      setActive(true);
    },
    onDragLeave(event: DragEvent<HTMLElement>) {
      if (event.relatedTarget instanceof Node && event.currentTarget.contains(event.relatedTarget)) return;
      setActive(false);
    },
    onDrop(event: DragEvent<HTMLElement>) {
      setActive(false);
      // Only a drop exposes the payload. Leave native text drops alone.
      if (receive(event.dataTransfer)) event.preventDefault();
    },
  };
}
