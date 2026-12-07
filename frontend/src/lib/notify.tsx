import toast from "react-hot-toast";
import { AlertCircle, CircleCheck, Info, TriangleAlert, X } from "@/components/icons/actions/action-icons";
import type { ComponentType } from "react";
import { Button } from "@/components/ui/button";
import { IconButton } from "@/components/ui/icon-button";

// Tier S of the global error system: a thin semantic layer over react-hot-toast.
// Adds the severity icon and an optional ACTION (the exit — "Retry", "Reload"),
// which the stock toast.error string form can't carry. Prefer these over raw
// toast.* in new code; existing call sites migrate progressively.
//
// Durations: success is read-and-gone (3s); errors linger (6s), and an error
// with an action stays long enough to actually click it (10s).

type Severity = "error" | "warning" | "success" | "info";

interface NotifyOpts {
  /** At most one exit per toast; clicking it dismisses the toast. */
  action?: { label: string; onClick: () => void };
  /** Override the per-severity default (ms). */
  duration?: number;
}

const ICONS: Record<Severity, ComponentType<{ className?: string }>> = {
  error: AlertCircle,
  warning: TriangleAlert,
  success: CircleCheck,
  info: Info,
};

const ICON_CLS: Record<Severity, string> = {
  error: "text-danger-400",
  warning: "text-warning-400",
  success: "text-success-400",
  info: "text-accent-400",
};

const DURATION: Record<Severity, number> = {
  error: 6000,
  warning: 6000,
  success: 3000,
  info: 5000,
};

function show(severity: Severity, message: string, opts?: NotifyOpts): string {
  const Icon = ICONS[severity];
  const duration =
    opts?.duration ??
    (opts?.action && severity !== "success" ? 10000 : DURATION[severity]);
  return toast.custom(
    (t) => (
      <div
        role={severity === "error" ? "alert" : "status"}
        className={`pointer-events-auto flex max-w-xs items-start gap-3 rounded-sm bg-zinc-900 px-3 py-3 shadow-xl shadow-black/40 transition-[opacity,transform] duration-150 ${
          t.visible ? "opacity-100 translate-y-0" : "opacity-0 translate-y-1"
        }`}
      >
        <Icon className={`mt-1 h-4 w-4 shrink-0 ${ICON_CLS[severity]}`} />
        <div className="min-w-0 text-regular text-content-secondary">
          <span className="wrap-break-word">{message}</span>
          {opts?.action && (
            <div className="mt-1">
              <Button action="dismiss"
                variant="ghost"
                controlSize="compact"
                onClick={() => {
                  toast.dismiss(t.id);
                  opts.action!.onClick();
                }}
                className=" font-semibold text-accent-400 hover:text-accent-300 hover:underline"
              >
                {opts.action.label}
              </Button>
            </div>
          )}
        </div>
        <IconButton
          onClick={() => toast.dismiss(t.id)}
          label="Dismiss"
          controlSize="compact"
          className="-my-1 -mr-1 shrink-0 text-content-primary transition-colors hover:text-content-strong"
        >
          <X className="h-4 w-4" />
        </IconButton>
      </div>
    ),
    { duration }
  );
}

export const notify = {
  error: (message: string, opts?: NotifyOpts) => show("error", message, opts),
  warning: (message: string, opts?: NotifyOpts) => show("warning", message, opts),
  success: (message: string, opts?: NotifyOpts) => show("success", message, opts),
  info: (message: string, opts?: NotifyOpts) => show("info", message, opts),
};

const NAME_TAKEN_MESSAGE = "That name is already taken — choose another, or use Existing bot";

/** The human message of an unknown thrown value. Unlike `String(e)`, never
 *  yields "Error: …" / "[object Object]" — the api client already humanizes
 *  ApiError messages, so `e.message` is the renderable sentence. */
export function messageOf(e: unknown, fallback = "Something went wrong"): string {
  if (e instanceof Error) {
    const msg = e.message?.trim();
    // Legacy gateway unique-violation bodies were literally "conflict".
    if (msg && msg.toLowerCase() !== "conflict") return msg;
    if (
      "status" in e &&
      typeof (e as { status?: unknown }).status === "number" &&
      (e as { status: number }).status === 409
    ) {
      return NAME_TAKEN_MESSAGE;
    }
    return msg || fallback;
  }
  if (typeof e === "string" && e.trim()) {
    const msg = e.trim();
    if (msg.toLowerCase() === "conflict") {
      return NAME_TAKEN_MESSAGE;
    }
    return msg;
  }
  return fallback;
}
