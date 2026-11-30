import { forwardRef, type TextareaHTMLAttributes } from "react";
import { cn } from "@/lib/cn";
import { useFieldControl } from "./field-context";
import { controlMinHeightClasses, useControlSize, type ControlSize } from "./control-size";

interface TextareaProps extends TextareaHTMLAttributes<HTMLTextAreaElement> {
  error?: boolean;
  controlSize?: ControlSize;
}

// Borderless filled textarea at rest; focus and error states reveal an inset ring.
export const Textarea = forwardRef<HTMLTextAreaElement, TextareaProps>(
  ({ error, controlSize, className, ...props }, ref) => {
    const size = useControlSize(controlSize);
    const fieldProps = useFieldControl(props);
    return (
    <textarea
      ref={ref}
      className={cn(
        "w-full rounded-sm border-0 bg-control/60 px-3 py-2 text-comfortable md:text-regular text-content-primary placeholder:text-content-muted ring-0 transition-shadow",
        controlMinHeightClasses[size],
        "focus:outline-none focus:ring-1 focus:ring-inset focus:ring-content-strong/50",
        error && "ring-1 ring-inset ring-red-500/70",
        "disabled:opacity-50 disabled:cursor-not-allowed",
        className
      )}
      {...fieldProps}
    />
    );
  }
);
Textarea.displayName = "Textarea";
