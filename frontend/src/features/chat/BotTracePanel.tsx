import { useAnnotationSurface } from "@/features/annotations/AnnotationProvider";
import { eventTarget, sameTarget } from "@/features/annotations/model";
import { useContextSurface } from "@/components/ui/context-actions";
import { EditorialIcon } from "@/components/ui/editorial-icons";
import { Button as UiButton } from "@/components/ui/button";
import { ControlTrigger } from "@/components/ui/control-trigger";
import { useEffect, useMemo, useRef, useState } from "react";
import {
  ChevronRight,
  ChevronDown,
  Wrench,
  ListTodo,
  ShieldCheck,
  Check,
  X,
  XCircle,
  Clock,
  Zap,
  Loader2,
  FileSearch,
  Pencil,
  FilePlus2,
  Terminal,
  Search,
  GitBranch,
  GitCommit,
  KeyRound,
  type LucideIcon,
} from "lucide-react";
import { cn } from "@/lib/cn";
import { fetchMessageTrace } from "@/api/approval";
import { Badge } from "@/components/ui/badge";
import { Banner } from "@/components/ui/banner";
import { CodeBlock } from "@/components/ui/code-block";
import { ContentPreview } from "@/components/ui/content-preview";
import type { Message, PermissionContentData, TraceEvent } from "@/types";
import { DiffView } from "./DiffView";
import {
  aggregateDiffStats,
  asRecord,
  diffStats,
  fileDiffPreview,
  fileDiffsFromData,
  formatDiffDelta,
  pathBasename,
  stringField,
  type FileDiff,
  type JsonRecord,
} from "./fileEditDiff";
import { PermissionCard } from "./PermissionCard";
import { coalesceTraceEvents } from "./traceEvent";
import { isUnresolvedApproval } from "./messageTree";
import {
  parseGitStatusResult,
  toolPresentationFromTrace,
  type ToolEventType,
  type ToolPresentation,
} from "./toolPresentation";

interface Props {
  channelId: string;
  msgId: string;
  liveEvents?: TraceEvent[];
  /** Pending permission messages anchored to this bot turn. */
  pendingApprovals?: Message[];
  currentUserId?: string;
  /** True while the bot turn is still streaming / partial — show only the latest step. */
  streaming?: boolean;
  /** Deep-link: expand and focus the approval with this request_id. */
  focusRequestId?: string | null;
  focusEventId?: string | null;
  /** Controlled disclosure state when Agent steps live inside message Details. */
  expanded?: boolean;
  onExpandedChange?: (expanded: boolean) => void;
  /** False when the parent message renders the unified Details trigger. */
  showToggle?: boolean;
  /** Inline messages show only live/urgent state; the record owns full history. */
  view?: "inline" | "record";
}

type EventVisual = { Icon: LucideIcon; tone: string; label: string };

// The Gateway event type is the only tool-display routing input. Adding a new
// visual treatment requires a new backend event type and an explicit entry here.
const TOOL_EVENT_META: Record<ToolEventType, EventVisual> = {
  file_read: { Icon: FileSearch, tone: "text-content-muted", label: "Read" },
  file_edit: { Icon: Pencil, tone: "text-content-muted", label: "Edit" },
  file_write: { Icon: FilePlus2, tone: "text-content-muted", label: "Write" },
  file_delete: { Icon: XCircle, tone: "text-danger-400/70", label: "Delete" },
  file_move: { Icon: Wrench, tone: "text-content-muted", label: "Move" },
  file_access: { Icon: FileSearch, tone: "text-content-muted", label: "File" },
  shell_command: { Icon: Terminal, tone: "text-content-muted", label: "Run" },
  web_search: { Icon: Search, tone: "text-content-muted", label: "Web search" },
  web_fetch: { Icon: Search, tone: "text-content-muted", label: "Web fetch" },
  search_results: { Icon: Search, tone: "text-content-muted", label: "Search" },
  git_status: { Icon: GitBranch, tone: "text-content-muted", label: "Git status" },
  git_diff: { Icon: GitBranch, tone: "text-content-muted", label: "Git diff" },
  git_show: { Icon: GitCommit, tone: "text-content-muted", label: "Git show" },
  git_log: { Icon: GitCommit, tone: "text-content-muted", label: "Git log" },
  git_commit: { Icon: GitCommit, tone: "text-content-muted", label: "Git commit" },
  git_remote: { Icon: GitBranch, tone: "text-content-muted", label: "Git remote" },
  git_command: { Icon: GitBranch, tone: "text-content-muted", label: "Git command" },
};

const GIT_EVENT_TYPES = new Set<ToolEventType>([
  "git_status", "git_diff", "git_show", "git_log", "git_commit", "git_remote", "git_command",
]);

/** Icon + tone + short label for a persisted trace row. Approval rows get the
 *  shield/check/x family; agent-progress rows map by phase. */
// Keep the timeline quiet and monochrome (Codex/Claude style): icons carry the
// category, but the palette stays muted zinc so steps read as ambient progress
// rather than a loud status board. Color is reserved for genuine failures (and a
// soft amber for a still-pending approval).
function eventMeta(e: TraceEvent): EventVisual {
  if (e.kind === "approval") {
    const ak = e.approval_kind ?? "";
    if (ak === "resolved") {
      const ok = (e.decision ?? "").startsWith("allow");
      return ok
        ? { Icon: Check, tone: "text-content-muted", label: "Approved" }
        : { Icon: X, tone: "text-danger-400/70", label: "Denied" };
    }
    if (ak === "expired" || ak === "rejected") {
      return { Icon: X, tone: "text-content-muted", label: ak === "expired" ? "Expired" : "Rejected" };
    }
    if (ak === "auto_allowed") {
      return { Icon: Check, tone: "text-content-muted", label: "Auto-allowed" };
    }
    return { Icon: ShieldCheck, tone: "text-warning-400/70", label: "Approval" };
  }
  const presentation = toolPresentationFromTrace(e);
  if (presentation) return TOOL_EVENT_META[presentation.event_type];
  if (isMcpStartupError(e)) {
    return { Icon: KeyRound, tone: "text-warning-400/90", label: "MCP login required" };
  }
  switch (e.phase) {
    case "tool_call":
    case "tool_call_update":
      return { Icon: Wrench, tone: "text-content-muted", label: "Tool" };
    case "plan":
      return { Icon: ListTodo, tone: "text-content-muted", label: "Plan" };
    case "prompt_finished":
      return { Icon: Check, tone: "text-content-muted", label: "Done" };
    case "prompt_started":
      return { Icon: Zap, tone: "text-content-muted", label: "Start" };
    case "prompt_failed":
    case "terminal_ack_failed":
      return { Icon: XCircle, tone: "text-danger-400/70", label: "Failed" };
    default:
      return { Icon: Clock, tone: "text-content-muted", label: e.phase || "Event" };
  }
}

/**
 * The MCP server a startup failure is about, or null when the trace does not
 * name one.
 *
 * The connector gives each channel its own Cheers server name, so there is no
 * fixed name to fall back on — and guessing one would print a login command
 * that does not match any server the agent actually has. Reconstructing the
 * name here would duplicate the connector's naming rule in a second place;
 * better to say less.
 */
export function mcpStartupServer(e: TraceEvent): string | null {
  const id = e.tool_call_id ?? "";
  if (!id.startsWith("mcp_startup.")) return null;
  const rest = id.slice("mcp_startup.".length);
  return rest.split(".")[0] || null;
}

export function isMcpStartupError(e: TraceEvent): boolean {
  if (e.status && e.status !== "failed") return false;
  if (e.tool_call_id?.startsWith("mcp_startup.")) return true;
  const data = asRecord(e.data);
  if (!data) return false;
  const text = typeof data.text === "string" ? data.text : "";
  const content = Array.isArray(data.content) ? data.content : [];
  const contentText = content
    .map((c) => {
      const record = asRecord(c);
      const innerContent = asRecord(record?.content);
      return typeof innerContent?.text === "string"
        ? innerContent.text
        : typeof record?.text === "string"
          ? record.text
          : "";
    })
    .join(" ");
  const fullText = `${text} ${contentText}`;
  // The quoted name is matched by prefix: each channel gets its own Cheers
  // server name (`cheers-<channel>`), so an exact "cheers" no longer appears.
  return (
    fullText.includes("mcp_startup") ||
    fullText.includes("MCP server `cheers") ||
    fullText.includes("MCP server 'cheers")
  );
}

// Map the ACP tool-call status vocabulary (pending/in_progress/completed/failed)
// to human labels — mirrors PlanBoardPanel's group labels — with a humanize
// fallback so an unknown token never renders as raw snake_case.
const STATUS_LABELS: Record<string, string> = {
  pending: "Pending",
  in_progress: "In progress",
  completed: "Completed",
  failed: "Failed",
};

function statusLabel(status: string): string {
  return (
    STATUS_LABELS[status] ??
    status.replace(/_/g, " ").replace(/^\w/, (c) => c.toUpperCase())
  );
}

function GitStatusInspector({ presentation }: { presentation: ToolPresentation }) {
  const result = parseGitStatusResult(presentation);
  if (!result) return null;
  const countItems = [
    ["staged", result.counts.staged],
    ["unstaged", result.counts.unstaged],
    ["untracked", result.counts.untracked],
    ["conflicted", result.counts.conflicted],
  ].filter((item): item is [string, number] => typeof item[1] === "number" && item[1] > 0);

  return (
    <div className="rounded-sm bg-control/35 px-3 py-3">
      <div className="flex flex-wrap items-baseline justify-between gap-x-5 gap-y-2">
        <span className="font-code text-compact text-content-muted">{result.branch ?? "Working tree"}</span>
        {result.clean === true && <span className="text-success-400/80">Clean</span>}
        {countItems.length > 0 && (
          <span className="text-minimal text-content-muted">
            {countItems.map(([name, count]) => `${count} ${name}`).join(" · ")}
          </span>
        )}
      </div>
      {result.files.length > 0 && (
        <div className="mt-3 max-h-64 space-y-1 overflow-auto">
          {result.files.map((file, index) => {
            const marker = file.state === "untracked" ? "A" : file.index.trim() || file.worktree.trim() || "M";
            return (
              <div key={`${file.path}-${index}`} className="flex min-w-0 items-center gap-3 rounded-sm px-1 py-2 hover:bg-control-hover">
                <span className={cn(
                  "w-4 shrink-0 font-code text-minimal",
                  file.state === "conflicted" ? "text-danger-300/80" : file.state === "untracked" ? "text-success-400/80" : "text-content-muted",
                )}>{marker}</span>
                <span className="min-w-0 flex-1 truncate font-code text-compact text-content-secondary" title={file.path}>{file.path}</span>
              </div>
            );
          })}
        </div>
      )}
      {result.truncated && <div className="mt-2 text-content-muted">More files omitted.</div>}
      {presentation.compound && (
        <div className="mt-2 text-minimal text-content-muted">
          Status summary extracted from compound shell output.
        </div>
      )}
    </div>
  );
}

const DETAIL_PREVIEW_LIMIT = 12_000;

function truncatePreview(text: string, limit = DETAIL_PREVIEW_LIMIT): string {
  return text.length > limit
    ? `${text.slice(0, limit)}\n… preview truncated (${text.length - limit} more characters)`
    : text;
}

function formatJson(value: unknown, limit = DETAIL_PREVIEW_LIMIT): string {
  return truncatePreview(JSON.stringify(value, null, 2) ?? String(value), limit);
}

function DetailValue({ value }: { value: unknown }) {
  const rendered = typeof value === "string" ? truncatePreview(value) : formatJson(value);
  return (
    <pre className="whitespace-pre-wrap wrap-break-word font-code">
      {rendered}
    </pre>
  );
}

function RawEventData({ metadata, data }: { metadata: JsonRecord; data: JsonRecord | null }) {
  const rawJson = useMemo(
    () => JSON.stringify({ ...metadata, ...(data ? { data } : {}) }, null, 2),
    [metadata, data],
  );
  return (
    <div className="space-y-1">
      <div className="text-minimal font-medium uppercase tracking-label text-content-muted">Raw event data</div>
      <div className="max-h-64 overflow-auto">
        <ContentPreview content={rawJson} language="json" copyable copyLabel="Copy raw event data" surface="canvas" />
      </div>
    </div>
  );
}

function DiffDelta({ stats }: { stats: { additions: number; deletions: number } }) {
  return (
    <span className="shrink-0 font-code text-minimal tabular-nums">
      <span className="text-success-400/90">+{stats.additions}</span>
      {" "}
      <span className="text-danger-400/80">−{stats.deletions}</span>
    </span>
  );
}

function FileEditInspector({ diffs }: { diffs: FileDiff[] }) {
  const [selectedPath, setSelectedPath] = useState(diffs[0]?.path ?? "");
  const selected = diffs.find((diff) => diff.path === selectedPath) ?? diffs[0];
  const total = aggregateDiffStats(diffs);
  if (!selected) return null;
  const selectedStats = diffStats(selected);
  return (
    <div className="space-y-2">
      <div className="flex flex-wrap items-baseline justify-between gap-x-3 gap-y-1 px-1">
        <span className="min-w-0 truncate font-code text-compact text-content-secondary" title={selected.path}>
          {pathBasename(selected.path)}
        </span>
        <DiffDelta stats={diffs.length === 1 ? selectedStats : total} />
      </div>
      <div className="grid min-h-64 grid-cols-[minmax(9rem,12rem)_minmax(0,1fr)] gap-3">
        <div role="tablist" aria-orientation="vertical" aria-label="Changed files" className="min-w-0 space-y-1 py-1">
          {diffs.map((diff) => {
            const stats = diffStats(diff);
            const active = diff.path === selected.path;
            return (
              <UiButton controlWidth="fill" variant="plain" role="tab" tabOrientation="vertical" aria-selected={active} selected={active}
                key={diff.path}
                type="button"
                onClick={() => setSelectedPath(diff.path)}
                controlSize="regular"
                className="flex items-center gap-2 text-left transition-colors"
                title={diff.path}
              >
                <span className="min-w-0 flex-1 truncate font-code text-compact">
                  {pathBasename(diff.path)}
                </span>
                <DiffDelta stats={stats} />
              </UiButton>
            );
          })}
        </div>
        <DiffView diff={fileDiffPreview(selected)} className="max-h-80 rounded-sm bg-panel" />
      </div>
    </div>
  );
}

function FileEditEmptyState({ path }: { path: string | null }) {
  return (
    <div className="rounded-sm bg-control/35 px-3 py-3">
      <div className="text-compact text-content-secondary">No file changes</div>
      {path && (
        <div className="mt-1 truncate font-code text-compact text-content-muted" title={path}>
          {path}
        </div>
      )}
      <div className="mt-1 text-minimal text-content-muted">
        The edit reported identical before/after content.
      </div>
    </div>
  );
}

function eventPreview(event: TraceEvent): string | null {
  const presentation = toolPresentationFromTrace(event);
  const data = asRecord(event.data);
  const diffs = fileDiffsFromData(data);
  if (presentation?.event_type === "file_edit") {
    if (diffs.length > 0) {
      const stats = aggregateDiffStats(diffs);
      const label = diffs.length === 1
        ? pathBasename(diffs[0].path)
        : `${diffs.length} files`;
      return `${label} · ${formatDiffDelta(stats)}`;
    }
    const path = presentation.path ?? presentation.target;
    return path ? `${pathBasename(path)} · no changes` : "No file changes";
  }
  const gitStatus = parseGitStatusResult(presentation);
  if (gitStatus) {
    if (gitStatus.clean) {
      return gitStatus.branch ? `${gitStatus.branch} · clean` : "Clean";
    }
    if (gitStatus.files.length > 0) {
      return `${gitStatus.files.length} file${gitStatus.files.length === 1 ? "" : "s"} changed`;
    }
  }
  if (presentation) {
    return presentation.target ?? presentation.path ?? presentation.query ?? presentation.command ?? null;
  }
  if (isMcpStartupError(event)) {
    const server = mcpStartupServer(event);
    return server
      ? `Run 'mcp login ${server}' in your agent's CLI to grant tools`
      : "Log in to the Cheers MCP server in your agent's CLI to grant tools";
  }
  const input = asRecord(data?.input);
  const command = stringField(input, "command") ?? stringField(data, "command");
  const filePath = stringField(input, "path", "filePath", "file_path");
  if (diffs.length) return `${diffs.length} file${diffs.length === 1 ? "" : "s"} changed`;
  if (command) return command;
  if (filePath) return filePath;
  if (event.kind === "approval" && event.decision) return event.decision;
  if (event.message && event.message !== event.title) return event.message;
  return null;
}

function McpStartupErrorCard({ server }: { server: string | null }) {
  if (!server) {
    return (
      <Banner severity="warning" icon={KeyRound}>
        Cheers MCP tools need a login. Run{" "}
        <code className="font-code">mcp login</code> with the CLI of the agent
        behind this bot, naming the Cheers server it lists.
      </Banner>
    );
  }
  return (
    <Banner severity="warning" icon={KeyRound}>
      Cheers MCP tools need a login. Run{" "}
      <code className="font-code">mcp login {server}</code> with the CLI of the
      agent behind this bot — for Codex that is{" "}
      <code className="font-code">codex mcp login {server}</code>.
    </Banner>
  );
}

/** The inspector deliberately omits the single-line row's preview. It exposes
 * only the additional context needed to inspect the operation. */
function TraceEventInspector({ event }: { event: TraceEvent }) {
  const data = asRecord(event.data);
  const input = asRecord(data?.input);
  const cwd = stringField(input, "cwd", "working_directory");
  const filePath = stringField(input, "path", "filePath", "file_path");
  const diffs = fileDiffsFromData(data);
  const planEntries = Array.isArray(data?.entries) ? data.entries : null;
  const output = data?.output;
  const presentation = toolPresentationFromTrace(event);
  const outputText = typeof output === "string"
    ? output
    : typeof asRecord(output)?.text === "string"
      ? asRecord(output)?.text as string
      : null;
  const outputDiff = presentation && ["file_edit", "git_diff", "git_show"].includes(presentation.event_type)
    && outputText?.includes("diff --git ")
    ? outputText
    : null;
  const hasGitStatus = Boolean(parseGitStatusResult(presentation));
  const isFileEdit = presentation?.event_type === "file_edit";
  const showFileEditEmpty = isFileEdit && diffs.length === 0 && !outputDiff;
  const metadata = {
    phase: event.phase,
    kind: event.kind,
    event_id: event.event_id ?? event.id,
    ...(event.tool_call_id ? { tool_call_id: event.tool_call_id } : {}),
    ...(event.request_id ? { request_id: event.request_id } : {}),
    created_at: event.created_at,
  };

  return (
    <div className="space-y-3 p-3 text-compact text-content-muted">
      {isMcpStartupError(event) && <McpStartupErrorCard server={mcpStartupServer(event)} />}
      {presentation && (
        <div className="rounded-sm bg-control/35 px-3 py-3">
          <div className="flex flex-wrap items-center gap-2">
            <span className="font-medium text-content-secondary">
              {TOOL_EVENT_META[presentation.event_type].label}
            </span>
            {presentation.risk && (
              <span className="text-minimal text-content-muted">
                {presentation.risk.replace(/_/g, " ")}
              </span>
            )}
            {presentation.compound && (
              <span className="text-minimal text-warning-300/80">
                compound shell command
              </span>
            )}
          </div>
          {presentation.command && (
            <pre className="mt-2 overflow-x-auto whitespace-pre-wrap wrap-break-word font-code text-content-secondary">{presentation.command}</pre>
          )}
          {!presentation.command && presentation.target && (
            <div className="mt-2 break-all font-code text-content-secondary">{presentation.target}</div>
          )}
        </div>
      )}
      {diffs.length > 0 && <FileEditInspector diffs={diffs} />}
      {showFileEditEmpty && (
        <FileEditEmptyState path={presentation?.path ?? presentation?.target ?? filePath} />
      )}
      {outputDiff && <DiffView diff={outputDiff} className="max-h-80 rounded-sm bg-panel" />}
      {presentation && hasGitStatus && <GitStatusInspector presentation={presentation} />}
      {planEntries && (
        <div className="space-y-2">
          <div className="text-minimal font-medium uppercase tracking-label text-content-muted">Plan</div>
          {planEntries.length > 0 ? (
            <ol className="space-y-1 pl-4 list-decimal">
              {planEntries.map((entry, index) => {
                const item = asRecord(entry);
                const content =
                  typeof item?.content === "string"
                    ? item.content
                    : formatJson(entry);
                const status = typeof item?.status === "string" ? item.status : null;
                return (
                  <li key={`${index}-${content}`} className="wrap-break-word">
                    <span className="text-content-secondary">{content}</span>
                    {status && (
                      <span className="ml-2 text-content-muted">
                        {statusLabel(status)}
                      </span>
                    )}
                  </li>
                );
              })}
            </ol>
          ) : (
            <div>No plan entries reported.</div>
          )}
        </div>
      )}

      {cwd && (
        <div>
          <div className="text-minimal font-medium uppercase tracking-label text-content-muted">Working directory</div>
          <div className="mt-1 font-code text-content-secondary">{cwd}</div>
        </div>
      )}
      {!diffs.length && !showFileEditEmpty && filePath && (
        <div>
          <div className="text-minimal font-medium uppercase tracking-label text-content-muted">File</div>
          <div className="mt-1 font-code text-content-secondary">{filePath}</div>
        </div>
      )}
      {output != null && !outputDiff && !hasGitStatus && !showFileEditEmpty && (
        <div>
          <div className="mb-1 text-minimal font-medium uppercase tracking-label text-content-muted">Output</div>
          <div className="max-h-56 overflow-auto rounded-sm bg-panel px-3 py-2 text-content-secondary"><DetailValue value={output} /></div>
        </div>
      )}
      <RawEventData metadata={metadata} data={data} />
    </div>
  );
}


/** Visual approval detail built from a trace event when the permission message
 *  is gone — never fall back to raw JSON for kind=approval. */
function ApprovalEventCard({ event }: { event: TraceEvent }) {
  const data = asRecord(event.data);
  const tool = asRecord(data?.tool);
  const command =
    stringField(tool, "command", "summary")
    ?? (typeof event.message === "string" && event.message.trim() ? event.message : null);
  const cwd = stringField(tool, "cwd", "working_directory");
  const title =
    (typeof event.title === "string" && event.title.trim() && event.title !== "ACP permission request"
      ? event.title
      : null)
    ?? "Approval needed";
  const pending =
    event.status === "pending"
    || event.approval_kind === "requested"
    || (!event.decision && event.approval_kind !== "resolved" && event.approval_kind !== "expired");
  const decision = event.decision ?? null;
  const ok = typeof decision === "string" && decision.startsWith("allow");
  const denied = typeof decision === "string" && decision.startsWith("reject");
  const expired = event.approval_kind === "expired" || event.status === "expired";

  return (
    <div className="overflow-hidden rounded-sm bg-control/35">
      <header className="flex items-start justify-between gap-3 px-3 py-3 border-b border-control/70">
        <div className="min-w-0">
          <p className="text-regular font-medium text-content-secondary">{title}</p>
          <p className="mt-1 text-compact text-content-muted">
            {pending
              ? "Waiting for a decision."
              : expired
                ? "This request expired."
                : ok
                  ? "Approved."
                  : denied
                    ? "Denied."
                    : statusLabel(event.status ?? event.approval_kind ?? "done")}
          </p>
        </div>
        <Badge
          tone={pending ? "warning" : ok ? "success" : denied || expired ? "danger" : "neutral"}
          className="shrink-0"
        >
          {pending ? "Needs approval" : expired ? "Expired" : ok ? "✓ Approved" : denied ? "✕ Denied" : statusLabel(event.status ?? "Done")}
        </Badge>
      </header>
      {command && (
        <div className="border-b border-control/70 bg-panel/40 px-3 py-3">
          <p className="mb-2 text-minimal uppercase tracking-label text-content-muted">Command</p>
          <div className="max-h-32 overflow-auto">
            <CodeBlock code={command} copyable copyLabel="Copy command" surface="canvas" />
          </div>
          {cwd && (
            <p className="mt-2 truncate font-code text-compact text-content-muted" title={cwd}>
              {cwd}
            </p>
          )}
        </div>
      )}
      {!pending && decision && (
        <div className="px-3 py-3 text-compact text-content-muted">
          Decision: <span className="font-code text-content-secondary">{decision}</span>
        </div>
      )}
    </div>
  );
}

function TraceItem({
  event,
  active,
  onToggle,
  pendingApproval,
  channelId,
  currentUserId,
  onApprovalResolved,
  view,
}: {
  event: TraceEvent;
  active: boolean;
  onToggle: () => void;
  /** Permission message for this approval row (pending or resolved). */
  pendingApproval?: Message;
  channelId?: string;
  currentUserId?: string;
  onApprovalResolved?: () => void;
  view: "inline" | "record";
}) {
  const { Icon, tone, label } = eventMeta(event);
  const pendingData = pendingApproval
    ? (pendingApproval.content_data as PermissionContentData | null | undefined)
    : null;
  const preview = eventPreview(event)
    ?? pendingData?.tool?.command
    ?? pendingData?.body
    ?? null;
  const presentation = toolPresentationFromTrace(event);
  const displayTitle = presentation
    ? label
    : event.title || (pendingApproval ? "Approval" : label);
  const needsAction = Boolean(pendingApproval && isUnresolvedApproval(pendingApproval));
  const statusTone = needsAction
    ? "text-warning-400/90"
    : event.status === "failed"
      ? "text-danger-400/80"
      : presentation && GIT_EVENT_TYPES.has(presentation.event_type) && event.status === "completed"
        ? "text-success-400/80"
        : "text-content-muted";
  const statusText = needsAction
    ? "Needs approval"
    : event.status
      ? statusLabel(event.status)
      : null;

  const surfaceRef = useRef<HTMLDivElement>(null);
  const annotationSurface = useAnnotationSurface();
  const contextSurface = useContextSurface({
    surfaceRef,
    actions: () => {
      if (!annotationSurface) return [];
      const target = eventTarget(event);
      const count = annotationSurface.notes.filter((n) => sameTarget(n.target, target)).length;
      return [
        {
          id: "annotate-event",
          label: count > 0 ? `Annotate (${count})` : "Annotate",
          icon: <EditorialIcon name="annotation" contentSize="small" />,
          run: () => annotationSurface.open({ target, label: event.title ?? event.phase }),
        },
      ];
    },
  });

  // Escape collapses the selected event card, unless a nested control consumed it.
  useEffect(() => {
    if (!active) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key !== "Escape" || e.defaultPrevented) return;
      e.preventDefault();
      onToggle();
    };
    document.addEventListener("keydown", onKey);
    return () => document.removeEventListener("keydown", onKey);
  }, [active, onToggle]);

  if (view === "inline" && needsAction && pendingApproval) {
    return (
      <div
        ref={surfaceRef}
        className="w-full min-w-0"
        id={`trace-source-${event.msg_id}-${event.event_id ?? event.id}`}
        onContextMenu={contextSurface.onContextMenu}
        onKeyDown={contextSurface.onKeyDown}
        onPointerDown={contextSurface.onPointerDown}
        onPointerMove={contextSurface.onPointerMove}
        onPointerUp={contextSurface.onPointerUp}
        onPointerCancel={contextSurface.onPointerCancel}
        onPointerLeave={contextSurface.onPointerLeave}
        onClickCapture={contextSurface.onClickCapture}
      >
        <PermissionCard
          message={pendingApproval}
          channelId={channelId}
          currentUserId={currentUserId}
          onResolved={onApprovalResolved}
          embedded
          compact
        />
      </div>
    );
  }

  return (
    <div
      ref={surfaceRef}
      className="w-full min-w-0"
      id={`trace-source-${event.msg_id}-${event.event_id ?? event.id}`}
      onContextMenu={contextSurface.onContextMenu}
      onKeyDown={contextSurface.onKeyDown}
      onPointerDown={contextSurface.onPointerDown}
      onPointerMove={contextSurface.onPointerMove}
      onPointerUp={contextSurface.onPointerUp}
      onPointerCancel={contextSurface.onPointerCancel}
      onPointerLeave={contextSurface.onPointerLeave}
      onClickCapture={contextSurface.onClickCapture}
    >
      <ControlTrigger controlWidth="fill"
        aria-controls={active ? `trace-event-${event.id}` : undefined}
        type="button"
        onClick={onToggle}
        aria-expanded={active}
        selected={active}
        controlSize="compact" className="justify-start gap-2 text-left"
      >
        <Icon className={cn("h-3.5 w-3.5 shrink-0", tone)} />
        <span className={cn("min-w-0 shrink truncate text-compact font-medium text-content-secondary", preview ? "max-w-[45%]" : "flex-1")}>
          {displayTitle}
        </span>
        {preview && (
          <span className="min-w-0 flex-1 truncate font-code text-minimal text-content-muted" title={preview}>
            {preview}
          </span>
        )}
        {statusText && (
          <Badge tone={statusTone.includes("danger") ? "danger" : statusTone.includes("warning") ? "warning" : statusTone.includes("success") ? "success" : statusTone.includes("accent") ? "accent" : "neutral"}>
            {statusText}
          </Badge>
        )}
        <ChevronRight
          className={cn(
            "h-3.5 w-3.5 shrink-0 text-content-muted transition-transform",
            active && "rotate-90 text-content-secondary",
          )}
        />
      </ControlTrigger>
      {active && (
        <section
          id={`trace-event-${event.id}`}
          aria-label={`${displayTitle} details`}
          className="mt-2 w-full min-w-0 overflow-hidden rounded-sm bg-control/35"
        >
          {pendingApproval ? (
            <PermissionCard
              message={pendingApproval}
              channelId={channelId}
              currentUserId={currentUserId}
              onResolved={onApprovalResolved}
              embedded
              compact={view === "inline"}
            />
          ) : event.kind === "approval" ? (
            <ApprovalEventCard event={event} />
          ) : (
            <TraceEventInspector event={event} />
          )}
        </section>
      )}
    </div>
  );
}

/** Build a timeline row for a pending permission that has not landed in message_traces yet. */
function syntheticApprovalEvent(message: Message, anchorMsgId: string): TraceEvent {
  const data = (message.content_data ?? {}) as PermissionContentData;
  return {
    v: 1,
    id: `pending:${message.msg_id}`,
    msg_id: anchorMsgId,
    channel_id: null,
    trace_seq: null,
    kind: "approval",
    phase: "approval",
    status: "pending",
    title: data.title && data.title !== "ACP permission request" ? data.title : "Approval needed",
    message: data.body ?? data.tool?.command ?? null,
    data: { tool: data.tool ?? null },
    request_id: data.request_id ?? null,
    tool_call_id: data.tool?.tool_call_id ?? null,
    operation_kind: "approval",
    operation_id: data.request_id ?? message.msg_id,
    is_terminal: false,
    approval_kind: "requested",
    decision: null,
    option_id: null,
    created_at: message.created_at ?? new Date().toISOString(),
  };
}

/**
 * Collapsible "agent steps" panel for a bot turn. Lazily fetches the durable
 * trace timeline (docs/arch/TRACE_PERSISTENCE.md) on first expand and renders
 * each step — including approval events interleaved inline. Event rows stay
 * collapsed until selected; selecting one reveals its type-specific card.
 * Self-hides when a turn has no recorded steps and no pending approvals.
 */
export function BotTracePanel({
  channelId,
  msgId,
  liveEvents = [],
  pendingApprovals = [],
  currentUserId,
  streaming = false,
  focusRequestId = null,
  focusEventId = null,
  expanded: controlledExpanded,
  onExpandedChange,
  showToggle = true,
  view = "record",
}: Props) {
  const [internalExpanded, setInternalExpanded] = useState(
    pendingApprovals.some(isUnresolvedApproval) || !!focusRequestId,
  );
  const expanded = controlledExpanded ?? internalExpanded;
  const updateExpanded = (next: boolean | ((current: boolean) => boolean)) => {
    const value = typeof next === "function" ? next(expanded) : next;
    if (controlledExpanded === undefined) setInternalExpanded(value);
    onExpandedChange?.(value);
  };
  const [showAll, setShowAll] = useState(false);
  const [activeEventId, setActiveEventId] = useState<string | null>(null);
  const [events, setEvents] = useState<TraceEvent[] | null>(null);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const displayedEvents = useMemo(
    () => coalesceTraceEvents(events ?? [], liveEvents),
    [events, liveEvents],
  );

  const approvalByRequestId = useMemo(() => {
    const map = new Map<string, Message>();
    for (const message of pendingApprovals) {
      const requestId = (message.content_data as PermissionContentData | null | undefined)
        ?.request_id;
      if (requestId) map.set(requestId, message);
    }
    return map;
  }, [pendingApprovals]);

  const actionableApprovals = useMemo(
    () => pendingApprovals.filter(isUnresolvedApproval),
    [pendingApprovals],
  );
  const hasActionable = actionableApprovals.length > 0;

  const renderedApprovalIds = useMemo(() => {
    const ids = new Set<string>();
    for (const event of displayedEvents) {
      if (event.kind !== "approval" || !event.request_id) continue;
      const approval = approvalByRequestId.get(event.request_id);
      if (approval) ids.add(approval.msg_id);
    }
    return ids;
  }, [displayedEvents, approvalByRequestId]);

  const orphanPending = useMemo(
    () =>
      actionableApprovals.filter((message) => !renderedApprovalIds.has(message.msg_id)),
    [actionableApprovals, renderedApprovalIds],
  );

  const timeline = useMemo(() => {
    if (orphanPending.length === 0) return displayedEvents;
    return [
      ...displayedEvents,
      ...orphanPending.map((message) => syntheticApprovalEvent(message, msgId)),
    ];
  }, [displayedEvents, orphanPending, msgId]);

  // The message surface is an operational glance: pending approvals or the
  // latest running step only. Message Record is the sole owner of durable
  // history, preventing the same trace timeline from appearing twice.
  const visibleTimeline = useMemo(() => {
    if (view === "inline") {
      const pending = timeline.filter((event) => {
        if (event.kind !== "approval" || !event.request_id) return false;
        const approval = approvalByRequestId.get(event.request_id);
        return Boolean(approval && isUnresolvedApproval(approval));
      });
      if (!streaming || pending.length > 0) return pending;
      const latest = [...timeline].reverse().find((event) => !pending.includes(event));
      // The overview owns the run lifecycle; repeating Start/Done/Failed here
      // creates a second status row for the same turn.
      if (latest && ["prompt_started", "prompt_finished", "prompt_failed"].includes(latest.phase)) return pending;
      return latest ? [...pending, latest] : pending;
    }
    if (!streaming || showAll || timeline.length <= 1) return timeline;
    const latest = timeline[timeline.length - 1]!;
    const pendingExtras = timeline.filter((e) => {
      if (e === latest || e.kind !== "approval" || !e.request_id) return false;
      const approval = approvalByRequestId.get(e.request_id);
      return Boolean(approval && isUnresolvedApproval(approval));
    });
    return [...pendingExtras, latest];
  }, [view, streaming, showAll, timeline, approvalByRequestId]);

  // Keep Agent steps open while something still needs a decision.
  useEffect(() => {
    if (hasActionable) updateExpanded(true);
    // The controlled parent owns identity; only the actionable state should
    // trigger this transition.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [hasActionable]);

  // Deep-link from ViewBoard: open panel and focus the matching approval row.
  useEffect(() => {
    if (!focusRequestId) return;
    updateExpanded(true);
    setShowAll(true);
    const match = timeline.find((e) => e.request_id === focusRequestId);
    if (match) setActiveEventId(match.id);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [focusRequestId, timeline]);

  useEffect(() => {
    if (!focusEventId) return;
    updateExpanded(true);
    setShowAll(true);
    const match = timeline.find(e => e.id === focusEventId || e.event_id === focusEventId);
    if (match) {
      setActiveEventId(match.id);
      requestAnimationFrame(() => document.getElementById(`trace-source-${match.msg_id}-${match.event_id ?? match.id}`)?.scrollIntoView({ block: "nearest" }));
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [focusEventId, timeline]);

  // After the turn finishes, drop the "latest only" filter so history is full by default.
  useEffect(() => {
    if (!streaming) setShowAll(false);
  }, [streaming]);

  async function load() {
    if (loading) return;
    setLoading(true);
    setError(null);
    try {
      const res = await fetchMessageTrace(channelId, msgId);
      setEvents(res.events ?? []);
    } catch (e) {
      // Leave events === null so the next expand retries.
      setError(e instanceof Error ? e.message : "Failed to load trace");
    } finally {
      setLoading(false);
    }
  }

  // Fetch on open (user toggle or auto-open for a pending approval).
  useEffect(() => {
    if (view === "inline" || !expanded || events !== null || loading) return;
    void load();
    // Intentionally keyed on expand/cache only — load() closes over the latest ids.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [view, expanded, events, loading, channelId, msgId]);

  // Once we've loaded and found nothing (and nothing pending), drop the toggle.
  if (
    events !== null &&
    timeline.length === 0 &&
    !hasActionable &&
    !expanded
  ) {
    return null;
  }

  const approvalCount = timeline.filter((e) => e.kind === "approval").length;
  const pendingCount = actionableApprovals.length;
  const hasRows = visibleTimeline.length > 0;
  const latestOnly = view === "record" && streaming && !showAll && timeline.length > 1;

  return (
    <div className="w-full min-w-0">
      {showToggle && (
        <ControlTrigger
          type="button"
          onClick={() => updateExpanded((value) => !value)}
          aria-expanded={expanded}
          aria-label={expanded ? "Hide agent steps" : "Show agent steps"}
          title={expanded ? "Hide agent steps" : "Show agent steps"}
          className="w-auto justify-start text-content-primary transition-colors hover:bg-control-hover hover:text-content-strong"
        >
          {expanded ? (
            <ChevronDown className="w-3.5 h-3.5" />
          ) : (
            <ChevronRight className="w-3.5 h-3.5" />
          )}
          <span>
            Agent steps
            {latestOnly
              ? " · latest"
              : events !== null || timeline.length > 0 || hasActionable
                ? ` · ${timeline.length}`
                : ""}
          </span>
          {pendingCount > 0 ? (
            <span className="inline-flex items-center gap-1 text-warning-400/80">
              <ShieldCheck className="w-3.5 h-3.5" />
              {pendingCount} pending
            </span>
          ) : approvalCount > 0 ? (
            <span className="inline-flex items-center gap-1 text-content-muted">
              <ShieldCheck className="w-3.5 h-3.5" />
              {approvalCount}
            </span>
          ) : null}
          {loading && <Loader2 className="w-3.5 h-3.5 animate-spin" />}
        </ControlTrigger>
      )}

      {!showToggle && expanded && loading && !hasRows && (
        <div className="flex items-center gap-2 text-compact text-content-muted">
          <Loader2 className="h-3.5 w-3.5 animate-spin" />
          Loading steps…
        </div>
      )}

      {expanded && hasRows && (
        <div className="mt-2 flex flex-col gap-1">
          {visibleTimeline.map((event) => {
            const approval =
              event.kind === "approval" && event.request_id
                ? approvalByRequestId.get(event.request_id)
                : undefined;
            return (
              <TraceItem
                key={event.id}
                event={event}
                active={activeEventId === event.id}
                pendingApproval={approval}
                channelId={channelId}
                currentUserId={currentUserId}
                onToggle={() =>
                  setActiveEventId((current) =>
                    current === event.id ? null : event.id,
                  )
                }
                onApprovalResolved={() => setActiveEventId(null)}
                view={view}
              />
            );
          })}
          {view === "record" && latestOnly && (
            <ControlTrigger
              type="button"
              onClick={() => setShowAll(true)}
              aria-label={`Show all ${timeline.length} agent steps`}
              className="mt-1 w-auto self-start justify-start text-content-primary transition-colors hover:bg-control-hover hover:text-content-strong"
            >
              Show all {timeline.length} steps
            </ControlTrigger>
          )}
          {view === "record" && streaming && showAll && timeline.length > 1 && (
            <ControlTrigger
              type="button"
              onClick={() => setShowAll(false)}
              aria-label="Show the latest agent step only"
              className="mt-1 w-auto self-start justify-start text-content-primary transition-colors hover:bg-control-hover hover:text-content-strong"
            >
              Show latest only
            </ControlTrigger>
          )}
        </div>
      )}

      {expanded && events && !hasRows && !loading && !error && (
        <div className="mt-1 px-3 text-compact text-content-muted">
          No steps recorded.
        </div>
      )}

      {expanded && error && !loading && (
        <div className="mt-1 px-3 flex items-center gap-2 text-compact text-danger-400">
          <span>Failed to load steps.</span>
          <UiButton action="retry" variant="plain"
            type="button"
            onClick={() => void load()}
            className="text-content-primary hover:text-content-strong underline underline-offset-2"
          >
            Retry
          </UiButton>
        </div>
      )}
    </div>
  );
}
