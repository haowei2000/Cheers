import { useId, type ReactNode } from "react";
import { cn } from "@/lib/cn";
import { HelpLabel } from "./help-text";
import { FieldContext } from "./field-context";

// Form field stack (DESIGN.md §2.13): a persistent label over a control, with an
// optional hint. The label is never replaced by a placeholder (HIG data-entry
// floor). `children` is any shared field (Input/Textarea/Select) or a custom row.
export function Field({
  label,
  htmlFor,
  hint,
  tip,
  error,
  status,
  children,
  className,
}: {
  label: ReactNode;
  htmlFor?: string;
  hint?: ReactNode;
  tip?: ReactNode;
  error?: ReactNode;
  status?: ReactNode;
  children: ReactNode;
  className?: string;
}) {

  const labelId = useId();
  const statusId = `${labelId}-status`;
  const errorId = `${labelId}-error`;
  return (
    <FieldContext.Provider value={{ labelId, htmlFor, invalid: Boolean(error), descriptionIds: [status && statusId, error && errorId].filter((id): id is string => typeof id === "string") }}>
      <div className={cn("space-y-2", className)}>
        <HelpLabel helpLabel={typeof label === "string" ? `About ${label}` : undefined} help={tip && hint ? <>{tip}<br />{hint}</> : tip ?? hint}>
          {htmlFor ? (
            /* eslint-disable-next-line jsx-a11y/label-has-for -- Custom Input children expose the matching id through this field API. */
            <label id={labelId} htmlFor={htmlFor} className="text-compact font-medium text-content-secondary">{label}</label>
          ) : <span id={labelId} className="text-compact font-medium text-content-secondary">{label}</span>}
        </HelpLabel>
        {children}
        {status && <p id={statusId} className="text-caption" role="status">{status}</p>}
        {error && <p id={errorId} className="text-caption-error" role="alert">{error}</p>}
      </div>
    </FieldContext.Provider>
  );
}

// Compact horizontal property row (Notion/Linear style): fixed-width quiet label
// beside an inline control or value, avoiding tall vertical label+input stacks.
export function PropertyRow({
  label,
  children,
  className,
}: {
  label: ReactNode;
  children: ReactNode;
  className?: string;
}) {
  return (
    <div className={cn("flex items-center gap-3", className)}>
      <span className="w-24 shrink-0 truncate text-compact text-content-muted">{label}</span>
      <div className="min-w-0 flex-1">{children}</div>
    </div>
  );
}

// A read-only metadata row for a card's "Details" section (DESIGN.md §2.13):
// a fixed-width label beside a value area. `children` is the value — a code
// pill + copy button, a plain span, or a small control (Issue token, a Select).
// Both identity cards use this so Bot ID / User ID / Role / Channels line up.
export function MetaRow({
  label,
  children,
  className,
}: {
  label: ReactNode;
  children: ReactNode;
  className?: string;
}) {
  return (
    <div className={cn("flex items-center gap-3 text-caption", className)}>
      <span className="w-28 shrink-0 text-content-muted">{label}</span>
      <span className="flex min-w-0 flex-1 items-center gap-2 text-content-primary">{children}</span>
    </div>
  );
}

// In-card divider heading (DESIGN.md §2.13). Don't repeat a heading the
// surrounding chrome already states.
export function SectionHead({
  children,
  icon: Icon,
  tip,
  className,
}: {
  children: ReactNode;
  icon?: React.ComponentType<{ className?: string }>;
  tip?: ReactNode;
  className?: string;
}) {

  return (
    <p
      className={cn(
        "flex items-center gap-2 text-section-label",
        className
      )}
    >
      {Icon && <Icon className="h-3.5 w-3.5" />}
      <HelpLabel help={tip}>{children}</HelpLabel>
    </p>
  );
}
