import { useState } from "react";
import { cn } from "@/lib/cn";
import { notify } from "@/lib/notify";
import { ActionButton } from "@/components/icons/actions/action-button";

export interface CodeBlockProps {
  code: string;
  copyable?: boolean;
  copyLabel?: string;
  wrap?: boolean;
  surface?: "control" | "canvas";
  className?: string;
}

/** Monospace code/token/command block with optional clipboard copy action. */
export function CodeBlock({
  code,
  copyable = false,
  copyLabel = "Copy code",
  wrap = true,
  surface = "control",
  className,
}: CodeBlockProps) {
  const [copied, setCopied] = useState(false);

  async function handleCopy() {
    try {
      await navigator.clipboard.writeText(code);
      setCopied(true);
      window.setTimeout(() => setCopied(false), 1500);
    } catch {
      notify.error("Clipboard unavailable — select and copy manually");
    }
  }

  return (
    <div
      className={cn(
        "flex items-start gap-2 rounded-sm px-3 py-2",
        surface === "canvas" ? "bg-canvas" : "bg-control",
        className,
      )}
    >
      <pre
        className={cn(
          "m-0 min-w-0 flex-1 font-code text-compact leading-reading text-content-primary",
          wrap ? "whitespace-pre-wrap break-all" : "overflow-x-auto whitespace-pre",
        )}
      >
        <code>{code}</code>
      </pre>
      {copyable && (
        <ActionButton
          action="copy"
          context="resourceCard"
          accessibleLabel={copied ? "Copied" : copyLabel}
          controlSize="compact"
          onClick={() => void handleCopy()}
          className="shrink-0"
        />
      )}
    </div>
  );
}
