import { useCallback, useMemo, useState } from "react";
import {
  File,
  Terminal as TerminalIcon,
} from "@/components/icons/actions/action-icons";

export type WorkspacePrimaryView = "files" | "changes" | "history" | "terminal";

export interface UseWorkspacePrimaryViewArgs {
  botId: string | null;
  onLeaveDiff?: () => void;
}

/**
 * Manages the Host panel's two top-level surfaces (`Files` and `Terminal`).
 * Git details remain available inside the file workspace instead of competing
 * with the primary Files/Terminal switch.
 */
export function useWorkspacePrimaryView({
  botId,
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
  }, [botId, leftView, terminalOpen, selectPrimaryView]);

  return {
    leftView,
    setLeftView,
    terminalOpen,
    setTerminalOpen,
    selectPrimaryView,
    primaryNavigation,
  };
}
