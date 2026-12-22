import type { ReactNode } from "react";
import type { LucideIcon } from "@/components/icons/actions/action-icons";
import { cn } from "@/lib/cn";
import { FloatingPanel } from "./floating-panel";

export interface FloatPageProps {
  title: ReactNode;
  icon?: LucideIcon;
  onClose: () => void;
  storageKey?: string;
  open?: boolean;
  /** Grow height with content (clamped to viewport) instead of starting at a fixed height. */
  autoFit?: boolean;
  /** Left-rail primary navigation (e.g. `SectionNav`), matching `PageLayout`. */
  navigation?: ReactNode;
  /** Top-bar secondary tabs (e.g. `PageSubTabs`), matching `PageLayout`. */
  subNavigation?: ReactNode;
  className?: string;
  bodyClassName?: string;
  children: ReactNode;
}

/**
 * Unified floating page template: combines `FloatingPanel` window chrome
 * (drag, resize, minimize, mobile sheet) with `PageLayout`'s two-level
 * `navigation` + `subNavigation` + `<main>` content anatomy.
 */
export function FloatPage({
  title,
  icon,
  onClose,
  storageKey = "cheers.float-page",
  open = true,
  autoFit = false,
  navigation,
  subNavigation,
  className,
  bodyClassName,
  children,
}: FloatPageProps) {
  return (
    <FloatingPanel
      title={title}
      chromeTitle={title}
      icon={icon}
      onClose={onClose}
      storageKey={storageKey}
      open={open}
      autoFit={autoFit}
      viewport
      className={cn(autoFit ? "w-[min(92vw,56rem)] h-auto" : "w-[min(92vw,56rem)] h-[min(82vh,40rem)]", className)}
      bodyClassName={cn("overflow-y-auto p-6 max-md:p-4", bodyClassName)}
    >
      <div className="flex flex-col gap-6 sm:flex-row">
        {navigation}
        <div className="min-w-0 flex-1 space-y-4">
          {subNavigation}
          <main className="min-w-0">{children}</main>
        </div>
      </div>
    </FloatingPanel>
  );
}
