import type { WindowDrag } from "@/hooks/useWindowDrag";

/**
 * Invisible, forgiving edge and corner resize hitboxes for floating windows.
 * Desktop-only — mobile windows render as full-screen sheets.
 * No visible corner icon; hover lights a subtle 1px edge line + resize cursor,
 * and double-clicking any edge toggles fit/restore.
 */
export function ResizeGrip({
  resizeProps,
  onDoubleClick,
}: {
  resizeProps: WindowDrag["resizeProps"];
  onDoubleClick?: () => void;
}) {
  return (
    <>
      {/* Left edge (12px straddling hitbox) */}
      <div
        {...resizeProps}
        data-resize-edge="left"
        onDoubleClick={onDoubleClick}
        aria-hidden="true"
        className="group/edge absolute inset-y-3 -left-1.5 z-20 w-3 cursor-ew-resize select-none max-md:hidden"
      >
        <span className="pointer-events-none absolute inset-y-0 left-1.5 w-px bg-transparent transition-colors group-hover/edge:bg-zinc-400/70 dark:group-hover/edge:bg-zinc-500/70" />
      </div>

      {/* Right edge (12px straddling hitbox) */}
      <div
        {...resizeProps}
        data-resize-edge="right"
        onDoubleClick={onDoubleClick}
        aria-hidden="true"
        className="group/edge absolute inset-y-3 -right-1.5 z-20 w-3 cursor-ew-resize select-none max-md:hidden"
      >
        <span className="pointer-events-none absolute inset-y-0 right-1.5 w-px bg-transparent transition-colors group-hover/edge:bg-zinc-400/70 dark:group-hover/edge:bg-zinc-500/70" />
      </div>

      {/* Bottom edge (12px straddling hitbox) */}
      <div
        {...resizeProps}
        data-resize-edge="bottom"
        onDoubleClick={onDoubleClick}
        aria-hidden="true"
        className="group/edge absolute inset-x-3 -bottom-1.5 z-20 h-3 cursor-ns-resize select-none max-md:hidden"
      >
        <span className="pointer-events-none absolute inset-x-0 bottom-1.5 h-px bg-transparent transition-colors group-hover/edge:bg-zinc-400/70 dark:group-hover/edge:bg-zinc-500/70" />
      </div>

      {/* Bottom-left corner (24x24px hitbox) */}
      <div
        {...resizeProps}
        data-resize-edge="bottom-left"
        onDoubleClick={onDoubleClick}
        aria-hidden="true"
        className="absolute -bottom-1.5 -left-1.5 z-30 h-6 w-6 cursor-nesw-resize select-none max-md:hidden"
      />

      {/* Bottom-right corner (24x24px hitbox) */}
      <div
        {...resizeProps}
        data-resize-edge="bottom-right"
        onDoubleClick={onDoubleClick}
        aria-hidden="true"
        className="absolute -bottom-1.5 -right-1.5 z-30 h-6 w-6 cursor-nwse-resize select-none max-md:hidden"
      />
    </>
  );
}
