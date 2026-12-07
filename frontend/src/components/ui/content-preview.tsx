import { useMemo, useState } from "react";
import hljs from "highlight.js/lib/common";
import { MarkdownRenderer } from "@/components/MarkdownRenderer";
import { cn } from "@/lib/cn";
import { notify } from "@/lib/notify";
import { ActionButton } from "@/components/icons/actions/action-button";
import { ControlTrigger } from "./control-trigger";

export const DEFAULT_PREVIEW_LIMIT = 12_000;

export interface ExpandableTextProps {
  text: string;
  /** Character threshold before collapsing behind an inline expand toggle. */
  limit?: number;
  className?: string;
}

/**
 * Shared progressive-disclosure text/code block: shows up to `limit` characters
 * by default and lets users expand or collapse the full content in place.
 */
export function ExpandableText({ text, limit = DEFAULT_PREVIEW_LIMIT, className }: ExpandableTextProps) {
  const [expanded, setExpanded] = useState(false);
  const isTruncated = text.length > limit;
  const visible = isTruncated && !expanded
    ? `${text.slice(0, limit)}\n… preview truncated (${text.length - limit} more characters)`
    : text;

  return (
    <div className="space-y-2">
      <pre className={cn("whitespace-pre-wrap wrap-break-word font-code", className)}>
        {visible}
      </pre>
      {isTruncated && (
        <ControlTrigger
          type="button"
          controlSize="compact"
          onClick={() => setExpanded((current) => !current)}
        >
          {expanded ? "Show preview only" : `Show full output (${text.length.toLocaleString()} chars)`}
        </ControlTrigger>
      )}
    </div>
  );
}

export interface ContentPreviewProps {
  content: string;
  /** Explicit language or file extension (e.g. "markdown", "yaml", "json", "ts"). */
  language?: string;
  /** Optional filename used to infer language when `language` is omitted. */
  filename?: string;
  copyable?: boolean;
  copyLabel?: string;
  /** Optional character limit before collapsing long previews with an expand toggle. */
  previewLimit?: number;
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
  previewLimit,
  surface = "canvas",
  className,
}: ContentPreviewProps) {
  const [copied, setCopied] = useState(false);
  const [expanded, setExpanded] = useState(false);
  const resolvedLang = resolveLanguage(language, filename);
  const isMarkdown = resolvedLang !== undefined && MARKDOWN_LANGS.has(resolvedLang);
  const isTruncated = previewLimit !== undefined && content.length > previewLimit;
  const displayContent = isTruncated && !expanded
    ? `${content.slice(0, previewLimit)}\n… preview truncated (${content.length - previewLimit} more characters)`
    : content;

  const highlightedHtml = useMemo(() => {
    if (isMarkdown) return "";
    try {
      if (resolvedLang && hljs.getLanguage(resolvedLang)) {
        return hljs.highlight(displayContent, { language: resolvedLang }).value;
      }
      return hljs.highlightAuto(displayContent).value;
    } catch {
      return escapeHtml(displayContent);
    }
  }, [displayContent, isMarkdown, resolvedLang]);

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
      <div className={cn("space-y-2 rounded-sm p-4", SURFACE_CLASS[surface], className)}>
        <MarkdownRenderer content={displayContent} />
        {isTruncated && (
          <ControlTrigger type="button" controlSize="compact" onClick={() => setExpanded((current) => !current)}>
            {expanded ? "Show preview only" : `Show full output (${content.length.toLocaleString()} chars)`}
          </ControlTrigger>
        )}
      </div>
    );
  }

  return (
    <div className={cn("space-y-2 rounded-sm px-3 py-2", SURFACE_CLASS[surface], className)}>
      <div className="flex items-start gap-2">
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
      {isTruncated && (
        <ControlTrigger type="button" controlSize="compact" onClick={() => setExpanded((current) => !current)}>
          {expanded ? "Show preview only" : `Show full output (${content.length.toLocaleString()} chars)`}
        </ControlTrigger>
      )}
    </div>
  );
}
