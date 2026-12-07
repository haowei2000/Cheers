import { forwardRef, type HTMLAttributes, type ReactNode } from "react";
import { ChevronRight } from "@/components/icons/actions/action-icons";
import { cn } from "@/lib/cn";
import {
  controlIconClasses,
  controlMinHeightClasses,
  controlTextClasses,
  useControlSize,
  type ControlSize,
} from "./control-size";

export interface BreadcrumbItem {
  id?: string;
  label: ReactNode;
  href?: string;
  onClick?: () => void;
  /** Marks this item as the current page (`aria-current="page"`). Defaults to the last item. */
  current?: boolean;
}

export interface BreadcrumbProps extends HTMLAttributes<HTMLElement> {
  items: readonly BreadcrumbItem[];
  ariaLabel?: string;
  controlSize?: ControlSize;
  separator?: ReactNode;
}

/**
 * Hierarchical path navigation (`<nav>` + `<ol>`). Ancestor segments render as
 * links or buttons depending on whether `href` or `onClick` is provided; the
 * current segment carries `aria-current="page"`.
 */
export const Breadcrumb = forwardRef<HTMLElement, BreadcrumbProps>(
  ({ items, ariaLabel = "Breadcrumb", controlSize, separator, className, ...props }, ref) => {
    const size = useControlSize(controlSize);
    const interactiveClass = cn(
      "inline-flex min-w-0 items-center rounded-sm px-1 text-content-secondary transition-colors",
      "hover:text-content-primary focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-content-strong/50",
      controlMinHeightClasses[size],
    );

    return (
      <nav ref={ref} aria-label={ariaLabel} className={cn("min-w-0", className)} {...props}>
        <ol className={cn("flex flex-wrap items-center gap-1", controlTextClasses[size])}>
          {items.map((item, index) => {
            const isCurrent = item.current ?? index === items.length - 1;
            const key = item.id ?? (typeof item.label === "string" ? item.label : index);
            const currentAttr = isCurrent ? ("page" as const) : undefined;

            let content: ReactNode;
            if (item.href !== undefined) {
              content = (
                <a
                  href={item.href}
                  aria-current={currentAttr}
                  onClick={item.onClick}
                  className={cn(interactiveClass, isCurrent && "font-medium text-content-primary")}
                >
                  <span className="truncate">{item.label}</span>
                </a>
              );
            } else if (item.onClick && !isCurrent) {
              content = (
                <button type="button" onClick={item.onClick} className={interactiveClass}>
                  <span className="truncate">{item.label}</span>
                </button>
              );
            } else {
              content = (
                <span
                  aria-current={currentAttr}
                  className={cn(
                    "inline-flex min-w-0 items-center px-1",
                    controlMinHeightClasses[size],
                    isCurrent ? "font-medium text-content-primary" : "text-content-secondary",
                  )}
                >
                  <span className="truncate">{item.label}</span>
                </span>
              );
            }

            return (
              <li key={key} className="inline-flex min-w-0 items-center gap-1">
                {index > 0 && (
                  <span aria-hidden="true" className="inline-flex shrink-0 items-center text-content-muted">
                    {separator ?? <ChevronRight className={controlIconClasses[size]} />}
                  </span>
                )}
                {content}
              </li>
            );
          })}
        </ol>
      </nav>
    );
  },
);
Breadcrumb.displayName = "Breadcrumb";
