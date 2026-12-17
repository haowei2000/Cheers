import { forwardRef, type AnchorHTMLAttributes } from "react";
import { ExternalLink } from "@/components/icons/actions/action-icons";
import { cn } from "@/lib/cn";

export interface TextLinkProps extends AnchorHTMLAttributes<HTMLAnchorElement> {
  tone?: "muted" | "accent";
  external?: boolean;
  externalIcon?: boolean;
}

const toneClasses: Record<NonNullable<TextLinkProps["tone"]>, string> = {
  muted: "text-content-muted hover:text-content-primary text-compact",
  accent: "font-utility text-regular font-medium text-accent-300 hover:text-accent-200",
};

/**
 * Standard inline/navigable text link primitive with consistent touch target,
 * underline affordance, and focus-visible ring.
 */
export const TextLink = forwardRef<HTMLAnchorElement, TextLinkProps>(
  ({ tone = "muted", external = false, externalIcon = false, className, children, target, rel, ...props }, ref) => (
    <a
      ref={ref}
      target={external ? (target ?? "_blank") : target}
      rel={external ? (rel ?? "noreferrer") : rel}
      className={cn(
        "inline-flex min-h-control-compact max-md:min-h-11 items-center gap-1 rounded-sm px-1 underline underline-offset-4 transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-content-strong/50",
        toneClasses[tone],
        className,
      )}
      {...props}
    >
      {children}
      {externalIcon && <ExternalLink className="h-3.5 w-3.5 shrink-0" aria-hidden="true" />}
    </a>
  ),
);
TextLink.displayName = "TextLink";
