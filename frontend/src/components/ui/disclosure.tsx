import { useEffect, useId, useRef, useState, type ReactNode } from "react";
import { ChevronDown, ChevronRight } from "@/components/icons/actions/action-icons";
import { cn } from "@/lib/cn";
import { controlIconClasses, useControlSize, type ControlSize } from "./control-size";
import { ControlTrigger } from "./control-trigger";

export interface DisclosureProps {
  label: ReactNode;
  open?: boolean;
  defaultOpen?: boolean;
  onOpenChange?: (open: boolean) => void;
  controlSize?: ControlSize;
  /** Visual resting surface passed through to `ControlTrigger`. */
  surface?: "transparent" | "subtle";
  className?: string;
  children: ReactNode;
}

/** Accessible collapsible disclosure replacing raw `<details>/<summary>`. */
export function Disclosure({
  label,
  open: controlledOpen,
  defaultOpen = false,
  onOpenChange,
  controlSize,
  surface,
  className,
  children,
}: DisclosureProps) {
  const size = useControlSize(controlSize);
  const [uncontrolledOpen, setUncontrolledOpen] = useState(defaultOpen);
  const isOpen = controlledOpen ?? uncontrolledOpen;
  const panelId = useId();
  const panelRef = useRef<HTMLDivElement>(null);
  const wasOpen = useRef(isOpen);

  useEffect(() => {
    if (!wasOpen.current && isOpen) {
      window.requestAnimationFrame(() => {
        panelRef.current?.scrollIntoView?.({ block: "nearest", behavior: "smooth" });
      });
    }
    wasOpen.current = isOpen;
  }, [isOpen]);

  function toggle() {
    const next = !isOpen;
    if (controlledOpen === undefined) setUncontrolledOpen(next);
    onOpenChange?.(next);
  }

  return (
    <div className={cn("min-w-0", className)}>
      <ControlTrigger
        type="button"
        controlWidth="content"
        controlSize={size}
        surface={surface}
        aria-expanded={isOpen}
        aria-controls={panelId}
        onClick={toggle}
        className="gap-2 text-content-secondary hover:text-content-primary"
      >
        {isOpen ? (
          <ChevronDown className={controlIconClasses[size]} aria-hidden="true" />
        ) : (
          <ChevronRight className={controlIconClasses[size]} aria-hidden="true" />
        )}
        <span>{label}</span>
      </ControlTrigger>
      <div ref={panelRef} id={panelId} hidden={!isOpen} className="pt-2">
        {children}
      </div>
    </div>
  );
}
