import { Avatar } from "@/components/ui/avatar";
import { InlineReference } from "@/components/ui/inline-reference";
import { createContext, memo, useContext, useMemo, type ReactNode } from "react";
import ReactMarkdown from "react-markdown";
import remarkGfm from "remark-gfm";
import { PathOpenContext, looksLikePath } from "@/features/chat/workspaceLink";
import { canOpenLocator, classifyMessageLink, LocatorOpenContext } from "@/features/chat/messageLinks";
import type { MessageMention } from "@/types";
import { remarkLocatorLinks } from "./remarkLocatorLinks";
import { createRemarkMentions } from "./remarkMentions";
import hljs from "highlight.js/lib/common";
import { cn } from "@/lib/cn";

interface Props {
  content: string;
  className?: string;
  mentions?: readonly MessageMention[];
  resolveMentionAvatar?: (memberId: string) => string | undefined;
  onMentionClick?: (
    anchor: HTMLElement,
    member: { id: string; name?: string; memberType?: string },
  ) => void;
}

// Restrict auto-detection to the grammars actually seen in agent output. lib/common
// already ships ~37 languages; passing an explicit subset keeps highlightAuto's scan
// bounded and deterministic on the streaming hot path.
const AUTO_DETECT_LANGS = [
  "javascript", "typescript", "python", "rust", "json", "bash", "yaml",
  "xml", "css", "sql", "go", "java", "cpp", "markdown", "diff",
];

const InCodeBlock = createContext(false);

function escapeHtml(text: string): string {
  return text.replace(/[&<>"']/g, (character) => ({
    "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;",
  })[character] ?? character);
}

function CodeBlock({
  language,
  children,
}: {
  language?: string;
  children: string;
}) {
  const highlighted = useMemo(() => {
    try {
      if (language && hljs.getLanguage(language)) {
        return hljs.highlight(children, { language }).value;
      }
      return hljs.highlightAuto(children, AUTO_DETECT_LANGS).value;
    } catch {
      return escapeHtml(children);
    }
  }, [language, children]);

  return (
    <pre className="rounded-sm bg-zinc-900 p-4 overflow-x-auto my-2">
      <code
        className={cn("hljs text-regular leading-reading", language && `language-${language}`)}
        dangerouslySetInnerHTML={{ __html: highlighted }}
      />
    </pre>
  );
}

function RenderCode({ className, children }: { className?: string; children?: ReactNode }) {
  const inCodeBlock = useContext(InCodeBlock);
  const onPath = useContext(PathOpenContext);
  const onLocator = useContext(LocatorOpenContext);
  const language = /language-(\w+)/.exec(className ?? "")?.[1];
  const value = String(children).replace(/\n$/, "");
  if (inCodeBlock) return <CodeBlock language={language}>{value}</CodeBlock>;
  if (onLocator && canOpenLocator(value)) {
    return <InlineReference reference={value} onClick={() => onLocator(value)} title={`Open ${value}`} aria-label={`Open ${value}`} />;
  }
  if (onPath && looksLikePath(value)) {
    return (
      <InlineReference
        reference={value}
        onClick={() => onPath(value)}
        title={`Open ${value} in the remote workspace`}
        aria-label={`Open ${value} in the remote workspace`}
      />
    );
  }
  return <code className="bg-zinc-800 px-1 py-1 rounded-sm text-regular">{children}</code>;
}

export const MarkdownRenderer = memo(function MarkdownRenderer({
  content,
  className,
  mentions,
  resolveMentionAvatar,
  onMentionClick,
}: Props) {
  const onPath = useContext(PathOpenContext);
  const onLocator = useContext(LocatorOpenContext);
  const remarkPlugins = useMemo(() => {
    const mentionPlugin = createRemarkMentions(mentions);
    return mentionPlugin ? [remarkGfm, remarkLocatorLinks, mentionPlugin] : [remarkGfm, remarkLocatorLinks];
  }, [mentions]);
  // react-markdown v10 dropped the `className` prop (passing it throws). Wrap in a styled
  // div instead so "prose" + caller classes still apply.
  return (
    <div className={cn("prose", className)}>
    <ReactMarkdown
      remarkPlugins={remarkPlugins}
      urlTransform={(url) => classifyMessageLink(url) ? url : ""}
      components={{
        pre({ children }) {
          return <InCodeBlock.Provider value>{children}</InCodeBlock.Provider>;
        },
        code({ className, children }) {
          return <RenderCode className={className}>{children}</RenderCode>;
        },
        a({ href, children }) {
          const target = href ? classifyMessageLink(href) : null;
          if (target?.kind === "external") {
            return <a href={target.href} target="_blank" rel="noopener noreferrer">{children}</a>;
          }
          if (target?.kind === "locator" && onLocator && canOpenLocator(target.uri)) {
            return <a href={`#workspace-ref-${encodeURIComponent(target.uri)}`} onClick={(event) => { event.preventDefault(); onLocator(target.uri); }} title={`Open ${target.uri}`}>{children}</a>;
          }
          if (target?.kind === "file" && onPath) {
            return <a href={`#workspace-ref-${encodeURIComponent(target.ref)}`} onClick={(event) => { event.preventDefault(); onPath(target.ref); }} title={`Open ${target.ref}`}>{children}</a>;
          }
          return <>{children}</>;
        },
        span(props) {
          const mentionUri = (props as Record<string, unknown>)["data-mention-uri"] as string | undefined;
          if (!mentionUri) return <span {...props} />;
          const mentionId = (props as Record<string, unknown>)["data-mention-id"] as string | undefined;
          const mentionName = (props as Record<string, unknown>)["data-mention-name"] as string | undefined;
          const mentionType = (props as Record<string, unknown>)["data-mention-type"] as string | undefined;
          const src = mentionId ? resolveMentionAvatar?.(mentionId) : undefined;
          const chipClass = cn(
            "inline-flex items-center gap-1 rounded-sm bg-accent-400/15 pe-2 ps-0 align-middle font-medium text-accent-300",
            onMentionClick &&
              mentionId &&
              "cursor-pointer transition hover:bg-accent-400/25 active:bg-accent-400/35 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent-400",
          );
          if (onMentionClick && mentionId) {
            return (
              <span
                role="button"
                tabIndex={0}
                data-mention-uri={mentionUri}
                data-mention-type={mentionType}
                onClick={(event) => {
                  event.stopPropagation();
                  onMentionClick(event.currentTarget, {
                    id: mentionId,
                    name: mentionName,
                    memberType: mentionType,
                  });
                }}
                onKeyDown={(event) => {
                  if (event.key === "Enter" || event.key === " ") {
                    event.preventDefault();
                    event.stopPropagation();
                    onMentionClick(event.currentTarget, {
                      id: mentionId,
                      name: mentionName,
                      memberType: mentionType,
                    });
                  }
                }}
                className={chipClass}
              >
                <Avatar name={mentionName} id={mentionId} src={src} size="small" />
                <span>{props.children}</span>
              </span>
            );
          }
          return (
            <span
              data-mention-uri={mentionUri}
              data-mention-type={mentionType}
              className={chipClass}
            >
              <Avatar name={mentionName} id={mentionId} src={src} size="small" />
              <span>{props.children}</span>
            </span>
          );
        },
      }}
    >
      {content}
    </ReactMarkdown>
    </div>
  );
});
