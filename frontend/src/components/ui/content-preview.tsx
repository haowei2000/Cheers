import { useMemo, useState } from "react";
import hljs from "highlight.js/lib/common";
import { MarkdownRenderer } from "@/components/MarkdownRenderer";
import { cn } from "@/lib/cn";
import { notify } from "@/lib/notify";
import { ActionButton } from "./action-button";

export interface ContentPreviewProps {
  content: string;
  /** Explicit language or file extension (e.g. "markdown", "yaml", "json", "ts"). */
  language?: string;
  /** Optional filename used to infer language when `language` is omitted. */
  filename?: string;
  copyable?: boolean;
  copyLabel?: string;
  surface?: "control" | "canvas" | "panel";
  className?: string;
}

const MARKDOWN_LANGS = new Set(["md", "markdown", "mdx"]);

const LANGUAGE_ALIASES: Record<string, string> = {
  yml: "yaml",
  mjs: "javascript",
  cjs: "javascript",
  mts: "typescript",
  cts: "typescript",
  sh: "bash",
  zsh: "bash",
};

function escapeHtml(text: string): string {
  return text.replace(/[&<>]/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;" })[c] ?? c);
}

function resolveLanguage(language?: string, filename?: string): string | undefined {
  const raw = (language ?? (filename?.includes(".") ? filename.split(".").pop() : undefined))
    ?.trim()
    .toLowerCase();
  if (!raw) return undefined;
  return LANGUAGE_ALIASES[raw] ?? raw;
}

const SURFACE_CLASS: Record<NonNullable<ContentPreviewProps["surface"]>, string> = {
  control: "bg-control",
  canvas: "bg-canvas",
  panel: "bg-panel",
};

/**
 * Standard read-only content preview: renders Markdown via `MarkdownRenderer`
 * and syntax-highlights YAML, JSON, and code files via `highlight.js` using
 * `--font-code` (JetBrains Mono).
 */
export function ContentPreview({
  content,
  language,
  filename,
  copyable = false,
  copyLabel = "Copy content",
  surface = "canvas",
  className,
}: ContentPreviewProps) {
  const [copied, setCopied] = useState(false);
  const resolvedLang = resolveLanguage(language, filename);
  const isMarkdown = resolvedLang !== undefined && MARKDOWN_LANGS.has(resolvedLang);

  const highlightedHtml = useMemo(() => {
    if (isMarkdown) return "";
    try {
      if (resolvedLang && hljs.getLanguage(resolvedLang)) {
        return hljs.highlight(content, { language: resolvedLang }).value;
      }
      return hljs.highlightAuto(content).value;
    } catch {
      return escapeHtml(content);
    }
  }, [content, isMarkdown, resolvedLang]);

  async function handleCopy() {
    try {
      await navigator.clipboard.writeText(content);
      setCopied(true);
      window.setTimeout(() => setCopied(false), 1500);
    } catch {
      notify.error("Clipboard unavailable — select and copy manually");
    }
  }

  if (isMarkdown) {
    return (
      <div className={cn("rounded-sm p-4", SURFACE_CLASS[surface], className)}>
        <MarkdownRenderer content={content} />
      </div>
    );
  }

  return (
    <div className={cn("flex items-start gap-2 rounded-sm px-3 py-2", SURFACE_CLASS[surface], className)}>
      <pre className="m-0 min-w-0 flex-1 overflow-x-auto font-code text-compact leading-reading text-content-primary">
        <code
          className={cn("hljs", resolvedLang && `language-${resolvedLang}`)}
          dangerouslySetInnerHTML={{ __html: highlightedHtml }}
        />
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
