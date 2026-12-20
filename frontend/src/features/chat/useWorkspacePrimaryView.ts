import { useCallback, useMemo, useState } from "react";
import {
  File,
  GitCompare,
  History,
  Terminal as TerminalIcon,
} from "@/components/icons/actions/action-icons";

export type WorkspacePrimaryView = "files" | "changes" | "history" | "terminal";

export interface UseWorkspacePrimaryViewArgs {
  botId: string | null;
  hasGit: boolean;
  changeCount: number;
  onLeaveDiff?: () => void;
}

/**
 * Manages the Host panel's top-level view tabs (`Files`, `Changes`, `History`,
 * and first-class `Terminal`) so `RemoteWorkspaceDialog` stays focused on file
 * browsing, editing, and git operations.
 */
export function useWorkspacePrimaryView({
  botId,
  hasGit,
  changeCount,
  onLeaveDiff,
}: UseWorkspacePrimaryViewArgs) {
  const [leftView, setLeftView] = useState<"files" | "changes" | "history">("files");
  const [terminalOpen, setTerminalOpen] = useState(false);

  const selectPrimaryView = useCallback(
    (view: WorkspacePrimaryView) => {
      if (view === "terminal") {
        setTerminalOpen(true);
        return;
      }
      setTerminalOpen(false);
      setLeftView(view);
      if (view === "files") onLeaveDiff?.();
    },
    [onLeaveDiff],
  );

  const primaryNavigation = useMemo(() => {
    if (!botId) return undefined;
    const items = [
      {
        id: "files",
        label: "Files",
        icon: File,
        selected: !terminalOpen && leftView === "files",
        onSelect: () => selectPrimaryView("files"),
      },
      ...(hasGit
        ? [
            {
              id: "changes",
              label: "Changes",
              icon: GitCompare,
              badge: changeCount || undefined,
              selected: !terminalOpen && leftView === "changes",
              onSelect: () => selectPrimaryView("changes"),
            },
            {
              id: "history",
              label: "History",
              icon: History,
              selected: !terminalOpen && leftView === "history",
              onSelect: () => selectPrimaryView("history"),
            },
          ]
        : []),
      {
        id: "terminal",
        label: "Terminal",
        icon: TerminalIcon,
        selected: terminalOpen,
        onSelect: () => selectPrimaryView("terminal"),
      },
    ];
    return {
      ariaLabel: "Workspace views",
      items,
    };
  }, [botId, hasGit, changeCount, leftView, terminalOpen, selectPrimaryView]);

  return {
    leftView,
    setLeftView,
    terminalOpen,
    setTerminalOpen,
    selectPrimaryView,
    primaryNavigation,
  };
}
