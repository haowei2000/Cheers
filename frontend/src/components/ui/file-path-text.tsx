import { cn } from "@/lib/cn";

/** Read-only filesystem path. The full value remains available on hover. */
export function FilePathText({ value, wrap = false, className }: {
  value: string;
  wrap?: boolean;
  className?: string;
}) {
  return <span dir="ltr" title={value} className={cn(
    "block min-w-0 font-code text-compact",
    wrap ? "break-all" : "truncate",
    className,
  )}>{value}</span>;
}
