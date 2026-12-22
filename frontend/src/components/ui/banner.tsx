import type { ComponentType, ReactNode } from "react";
import { AlertCircle, AlertTriangle, CheckCircle2, Info, X } from "@/components/icons/actions/action-icons";
import { cn } from "@/lib/cn";
import { Button } from "./button";
import { IconButton } from "./icon-button";

type Severity = "error" | "warning" | "info" | "success";

// Clean rounded callout strip: soft semantic tint + default glyph, matching
// the rounded-sm geometry of cards and controls in both light and dark modes.
const severityCls: Record<Severity, string> = {
  error: "bg-red-500/10 text-danger-300",
  warning: "bg-amber-500/10 text-warning-200",
  info: "bg-control/50 text-content-primary",
  success: "bg-emerald-500/10 text-success-400",
};

const defaultIcons: Record<Severity, ComponentType<{ className?: string }>> = {
  error: AlertCircle,
  warning: AlertTriangle,
  info: Info,
  success: CheckCircle2,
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
  icon,
  action,
  onDismiss,
  dismissLabel = "Dismiss",
  ariaLabel,
  className,
  children,
}: {
  severity: Severity;
  icon?: ComponentType<{ className?: string }>;
  action?: { label: string; onClick: () => void };
  onDismiss?: () => void;
  dismissLabel?: string;
  ariaLabel?: string;
  className?: string;
  children: ReactNode;
}) {
  const Icon = icon ?? defaultIcons[severity];
  return (
    <div
      role={severity === "error" ? "alert" : "status"}
      aria-label={ariaLabel}
      className={cn(
        "flex items-center gap-3 rounded-sm px-3 py-2 font-utility text-regular",
        severityCls[severity],
        className
      )}
    >
      <Icon className="h-4 w-4 shrink-0" aria-hidden="true" />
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
          label={dismissLabel}
          title={dismissLabel}
          controlSize="compact"
          className="shrink-0 opacity-60 hover:opacity-100 transition-opacity"
        >
          <X className="w-4 h-4" />
        </IconButton>
      )}
    </div>
  );
}
