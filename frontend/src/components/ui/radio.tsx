import { forwardRef, useId, type InputHTMLAttributes, type ReactNode } from "react";
import { cn } from "@/lib/cn";
import { contentIconClasses } from "./content-size";
import { controlMinHeightClasses, controlTextClasses, useControlSize, type ControlSize } from "./control-size";
import { HelpLabel } from "./help-text";

export interface RadioProps extends Omit<InputHTMLAttributes<HTMLInputElement>, "type" | "size"> {
  label: ReactNode;
  tip?: ReactNode;
  hint?: ReactNode;
  error?: ReactNode;
  controlSize?: ControlSize;
}

/** Native radio semantics with the kit's shared visual states and one label/hit target. */
export const Radio = forwardRef<HTMLInputElement, RadioProps>(
  ({ label, tip, hint, error, controlSize, className, id, disabled, ...props }, ref) => {
    const size = useControlSize(controlSize);
    const generatedId = useId();
    const inputId = id ?? generatedId;
    const errorId = `${inputId}-error`;

    return (
      <div
        className={cn(
          "min-w-0 space-y-1 text-body-secondary",
          disabled && "opacity-50",
          className,
        )}
      >
        <label
          htmlFor={inputId}
          className={cn(
            "flex min-w-0 items-center gap-2",
            controlMinHeightClasses[size],
            controlTextClasses[size],
            disabled ? "cursor-not-allowed" : "cursor-pointer",
          )}
        >
          {/* design-system-native: radio — native semantics stay intact behind the shared visual. */}
          <input
            {...props}
            ref={ref}
            id={inputId}
            type="radio"
            disabled={disabled}
            aria-describedby={
              [props["aria-describedby"], error ? errorId : undefined].filter(Boolean).join(" ") || undefined
            }
            className="peer sr-only"
          />
          <span
            aria-hidden="true"
            data-design-system-exempt="form-field"
            className={cn(
              "grid shrink-0 place-items-center rounded-full bg-control ring-1 ring-inset transition-colors duration-100",
              error ? "ring-danger-400" : "ring-zinc-600",
              contentIconClasses.regular,
              "peer-checked:bg-content-strong peer-checked:ring-0",
              "peer-focus-visible:ring-2 peer-focus-visible:ring-content-strong/60",
              "peer-checked:[&>span]:opacity-100",
            )}
          >
            <span
              data-design-system-exempt="form-field"
              className="h-2 w-2 rounded-full bg-content-on-light opacity-0 transition-opacity duration-100"
            />
          </span>
          <span className="min-w-0 flex-1">
            <HelpLabel help={tip && hint ? <>{tip}<br />{hint}</> : tip ?? hint}>{label}</HelpLabel>
          </span>
        </label>
        {error && (
          <p id={errorId} className="ml-6 text-caption-error" role="alert">
            {error}
          </p>
        )}
      </div>
    );
  },
);
Radio.displayName = "Radio";

export interface RadioOption<Value extends string> {
  value: Value;
  label: ReactNode;
  tip?: ReactNode;
  hint?: ReactNode;
  disabled?: boolean;
}

export interface RadioGroupProps<Value extends string> {
  name?: string;
  ariaLabel?: string;
  ariaLabelledBy?: string;
  value: Value;
  onChange: (value: Value) => void;
  options: readonly RadioOption<Value>[];
  disabled?: boolean;
  error?: ReactNode;
  orientation?: "vertical" | "horizontal";
  controlSize?: ControlSize;
  className?: string;
}

/** Mutually exclusive native radio group with a shared `name` and group-level validation. */
export function RadioGroup<Value extends string>({
  name,
  ariaLabel,
  ariaLabelledBy,
  value,
  onChange,
  options,
  disabled = false,
  error,
  orientation = "vertical",
  controlSize,
  className,
}: RadioGroupProps<Value>) {
  const size = useControlSize(controlSize);
  const generatedName = useId();
  const groupName = name ?? generatedName;
  const errorId = `${groupName}-error`;

  return (
    <div className={cn("min-w-0 space-y-1", className)}>
      <div
        role="radiogroup"
        aria-label={ariaLabel}
        aria-labelledby={ariaLabelledBy}
        aria-invalid={error ? true : undefined}
        aria-describedby={error ? errorId : undefined}
        className={cn(
          "flex",
          orientation === "horizontal" ? "flex-wrap items-center gap-4" : "flex-col gap-1",
        )}
      >
        {options.map((option) => (
          <Radio
            key={option.value}
            name={groupName}
            value={option.value}
            checked={option.value === value}
            onChange={() => onChange(option.value)}
            label={option.label}
            tip={option.tip}
            hint={option.hint}
            disabled={disabled || option.disabled}
            controlSize={size}
          />
        ))}
      </div>
      {error && (
        <p id={errorId} className="text-caption-error" role="alert">
          {error}
        </p>
      )}
    </div>
  );
}
