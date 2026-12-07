import type { SVGProps } from "react";
import { ChevronDown } from "./action-icons";
import { cn } from "@/lib/cn";
import { contentIconClasses, type ContentSize } from "@/components/ui/content-size";

export interface DropdownIndicatorProps extends Omit<SVGProps<SVGSVGElement>, "name"> {
  expanded?: boolean;
  contentSize?: ContentSize;
}

/** Shared visual grammar for selection and command-menu triggers. */
export function DropdownIndicator({
  expanded = false,
  contentSize = "regular",
  className,
  ...props
}: DropdownIndicatorProps) {
  return (
    <ChevronDown
      aria-hidden="true"
      data-expanded={expanded || undefined}
      className={cn(
        contentIconClasses[contentSize],
        "shrink-0 transition-transform motion-reduce:transition-none",
        expanded && "rotate-180",
        className,
      )}
      {...props}
    />
  );
}
