import { Check } from "@/components/icons/actions/action-icons";
import { cn } from "@/lib/cn";
import { Separator } from "./separator";

export interface StepperProps {
  steps: readonly string[];
  currentStep: number;
  ariaLabel?: string;
  className?: string;
}

/** Ordered multi-step progress indicator for wizards and guided flows. */
export function Stepper({
  steps,
  currentStep,
  ariaLabel = "Progress",
  className,
}: StepperProps) {
  return (
    <nav aria-label={ariaLabel} className={cn("min-w-0", className)}>
      <ol className="flex flex-wrap items-center gap-2 text-compact">
        {steps.map((label, index) => {
          const completed = index < currentStep;
          const active = index === currentStep;
          const reached = completed || active;

          return (
            <li
              key={label}
              aria-current={active ? "step" : undefined}
              className="flex items-center gap-2"
            >
              <span
                data-design-system-exempt="step-indicator"
                className={cn(
                  "inline-flex h-5 w-5 shrink-0 items-center justify-center rounded-full text-compact font-semibold",
                  reached
                    ? "bg-emphasis text-content-on-accent"
                    : "bg-control text-content-muted",
                )}
              >
                {completed ? <Check className="h-3.5 w-3.5" aria-hidden="true" /> : index + 1}
              </span>
              <span className={reached ? "text-content-primary font-medium" : "text-content-muted"}>
                {label}
              </span>
              {index < steps.length - 1 && <Separator className="mx-1 w-6" />}
            </li>
          );
        })}
      </ol>
    </nav>
  );
}
