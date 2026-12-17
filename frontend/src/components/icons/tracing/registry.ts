import {
  Check,
  Clock,
  FilePlus2,
  FileSearch,
  GitBranch,
  GitCommit,
  KeyRound,
  ListTodo,
  Pencil,
  Search,
  ShieldCheck,
  Terminal,
  Wrench,
  X,
  XCircle,
  Zap,
  type LucideIcon,
} from "@/components/icons/actions/action-icons";
import type { TraceEvent } from "@/types";
import { toolPresentationFromTrace, type ToolEventType } from "./tool-presentation";

export interface TraceEventVisual {
  Icon: LucideIcon;
  tone: string;
  label: string;
}

/** Gateway event type is the sole routing key for tool-event visuals. */
export const toolEventVisuals: Record<ToolEventType, TraceEventVisual> = {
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

export const gitTraceEventTypes = new Set<ToolEventType>([
  "git_status", "git_diff", "git_show", "git_log", "git_commit", "git_remote", "git_command",
]);

/** Shared trace icon grammar. Color remains quiet except for actionable or failed states. */
export function traceEventVisual(
  event: TraceEvent,
  options: { mcpStartupError?: boolean } = {},
): TraceEventVisual {
  if (event.kind === "approval") {
    const approvalKind = event.approval_kind ?? "";
    if (approvalKind === "resolved") {
      return (event.decision ?? "").startsWith("allow")
        ? { Icon: Check, tone: "text-content-muted", label: "Approved" }
        : { Icon: X, tone: "text-danger-400/70", label: "Denied" };
    }
    if (approvalKind === "expired" || approvalKind === "rejected") {
      return { Icon: X, tone: "text-content-muted", label: approvalKind === "expired" ? "Expired" : "Rejected" };
    }
    if (approvalKind === "auto_allowed") {
      return { Icon: Check, tone: "text-content-muted", label: "Auto-allowed" };
    }
    return { Icon: ShieldCheck, tone: "text-warning-400/70", label: "Approval" };
  }

  const presentation = toolPresentationFromTrace(event);
  if (presentation) return toolEventVisuals[presentation.event_type];
  if (options.mcpStartupError) {
    return { Icon: KeyRound, tone: "text-warning-400/90", label: "MCP login required" };
  }

  switch (event.phase) {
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
      return { Icon: Clock, tone: "text-content-muted", label: event.phase || "Event" };
  }
}
