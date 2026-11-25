import type { ComponentType, ReactNode } from "react";
import { X } from "lucide-react";
import { cn } from "@/lib/cn";
import { Button } from "./button";
import { IconButton } from "./icon-button";

type Severity = "error" | "warning" | "info" | "success";

// Editorial callout strip: clean panel surface with a directional 2px left
// accent rule and theme-aware semantic text, avoiding muddy tinted fills in
// light mode.
const severityCls: Record<Severity, string> = {
  error: "bg-panel border-l-2 border-l-danger-400 text-danger-300",
  warning: "bg-panel border-l-2 border-l-warning-300 text-warning-200",
  info: "bg-panel border-l-2 border-l-accent-500 text-content-primary",
  success: "bg-panel border-l-2 border-l-success-400 text-success-400",
};

const actionCls: Record<Severity, string> = {
  error: "bg-control text-danger-300 hover:bg-control-hover",
  warning: "bg-control text-warning-200 hover:bg-control-hover",
  info: "bg-control text-content-primary hover:bg-control-hover",
  success: "bg-control text-success-400 hover:bg-control-hover",
};

// Tier M of the global error system: a persistent status strip pinned to the top
// of the affected region (chat area, dialog form, settings section). A banner
// reflects an ongoing STATE, not an event — mount it while the state holds and
// unmount when it clears; one-off failures belong in a toast instead. Ongoing
// states ("reconnecting…") should omit `onDismiss` and clear themselves.
export function Banner({
  severity,
  icon: Icon,
  action,
  onDismiss,
  className,
  children,
}: {
  severity: Severity;
  icon?: ComponentType<{ className?: string }>;
  action?: { label: string; onClick: () => void };
  onDismiss?: () => void;
  className?: string;
  children: ReactNode;
}) {
  return (
    <div
      role={severity === "error" ? "alert" : "status"}
      className={cn(
        "flex items-center gap-3 rounded-none px-3 py-2 font-utility text-regular",
        severityCls[severity],
        className
      )}
    >
      {Icon && <Icon className="w-4 h-4 shrink-0" />}
      <div className="flex-1 min-w-0">{children}</div>
      {action && (
        <Button
          variant="ghost"
          controlSize="compact"
          onClick={action.onClick}
          className={cn(
            "shrink-0 px-3 font-semibold",
            "focus-visible:outline-none focus-visible:ring-1 focus-visible:ring-content-strong/50",
            actionCls[severity]
          )}
        >
          {action.label}
        </Button>
      )}
      {onDismiss && (
        <IconButton
          onClick={onDismiss}
          label="Dismiss"
          controlSize="compact"
          className="shrink-0 opacity-60 hover:opacity-100 transition-opacity"
        >
          <X className="w-4 h-4" />
        </IconButton>
      )}
    </div>
  );
}
