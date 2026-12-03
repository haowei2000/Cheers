import {
  useCallback,
  useEffect,
  useId,
  useRef,
  useState,
  type HTMLAttributes,
  type ReactNode,
} from "react";
import { cn } from "@/lib/cn";
import { FloatingLayer } from "./floating-layer";
import { contrastTooltipSurfaceClasses } from "./tooltip-surface";
import { isPointerFocus, markPointerInteraction, onDisarmHover, whenPointerRests } from "@/lib/hoverIntent";

export type OverflowStrategy = "singleLine" | "wrap" | "horizontalScroll";

export interface OverflowTextProps extends Omit<HTMLAttributes<HTMLSpanElement>, "children"> {
  fullText: string;
  strategy?: OverflowStrategy;
  reveal?: "auto" | "always" | "none";
  children?: ReactNode;
  onOverflowChange?: (overflowing: boolean) => void;
  /** Allow direct text disclosure; turn off inside an existing row action. */
  touchDisclosure?: boolean;
}

export function OverflowText({
  fullText,
  strategy = "singleLine",
  reveal = "auto",
  children,
  className,
  onOverflowChange,
  touchDisclosure = true,
  ...props
}: OverflowTextProps) {
  const id = useId();
  const rootRef = useRef<HTMLSpanElement>(null);
  const textRef = useRef<HTMLSpanElement>(null);
  const cancelRest = useRef<(() => void) | null>(null);
  const [overflowing, setOverflowing] = useState(false);
  const [open, setOpen] = useState(false);

  const measure = useCallback(() => {
    const node = textRef.current;
    if (!node) return;
    const next = node.scrollWidth > node.clientWidth + 1 || node.scrollHeight > node.clientHeight + 1;
    setOverflowing(next);
    onOverflowChange?.(next);
    if (!next && reveal !== "always") setOpen(false);
  }, [onOverflowChange, reveal]);

  useEffect(() => {
    measure();
    const node = textRef.current;
    if (!node || typeof ResizeObserver === "undefined") return;
    const observer = new ResizeObserver(measure);
    observer.observe(node);
    return () => observer.disconnect();
  }, [fullText, measure]);

  const canReveal = reveal === "always" || (reveal === "auto" && overflowing);
  const hide = () => {
    cancelRest.current?.();
    cancelRest.current = null;
    setOpen(false);
  };

  useEffect(() => {
    return onDisarmHover(hide);
  }, []);

  useEffect(() => {
    if (!open) return;
    const close = (event: MouseEvent) => {
      if (!rootRef.current?.contains(event.target as Node)) setOpen(false);
    };
    const escape = (event: KeyboardEvent) => {
      if (event.key === "Escape") setOpen(false);
    };
    document.addEventListener("mousedown", close);
    document.addEventListener("keydown", escape);
    return () => {
      document.removeEventListener("mousedown", close);
      document.removeEventListener("keydown", escape);
    };
  }, [open]);

  return (
    <span ref={rootRef} className={cn("relative inline-flex min-w-0 max-w-full items-center", className)} {...props}>
      {/* eslint-disable-next-line jsx-a11y/no-static-element-interactions -- Hover-only text reveals a tooltip; the text itself supports keyboard and touch disclosure. */}
      <span
        ref={textRef}
        {...(canReveal && touchDisclosure ? { role: "button" as const, tabIndex: 0, "aria-expanded": open } : {})}
        aria-describedby={open ? id : undefined}
        className={cn(
          "min-w-0 max-w-full",
          strategy === "singleLine" && "block overflow-hidden text-ellipsis whitespace-nowrap",
          strategy === "wrap" && "whitespace-pre-wrap wrap-anywhere",
          strategy === "horizontalScroll" && "block overflow-x-auto whitespace-pre",
        )}
        onMouseEnter={(event) => {
          cancelRest.current?.();
          cancelRest.current = canReveal
            ? whenPointerRests(event.currentTarget, () => setOpen(true))
            : null;
        }}
        onMouseLeave={hide}
        onPointerDownCapture={() => {
          markPointerInteraction();
          hide();
        }}
        onClickCapture={() => {
          markPointerInteraction();
          if (canReveal && touchDisclosure && !textRef.current?.closest("button,a,[role=button]")) setOpen(true);
          else hide();
        }}
        onKeyDown={(event) => {
          if (canReveal && touchDisclosure && (event.key === "Enter" || event.key === " ")) {
            event.preventDefault();
            event.stopPropagation();
            setOpen((value) => !value);
          }
        }}
        onFocus={(event) => {
          if (!isPointerFocus(event.nativeEvent) && canReveal) setOpen(true);
        }}
        onBlur={hide}
      >
        {children ?? fullText}
      </span>
      {canReveal && open && (
        <FloatingLayer
          anchorRef={rootRef}
          placement="up"
          align="start"
          layer="tooltip"
          id={id}
          role="tooltip"
          className={cn(
            contrastTooltipSurfaceClasses,
            "max-w-[min(28rem,calc(100vw-2rem))] whitespace-pre-wrap text-regular font-normal wrap-anywhere",
          )}
        >
          {fullText}
        </FloatingLayer>
      )}
    </span>
  );
}
