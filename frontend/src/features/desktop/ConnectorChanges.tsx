import { useCallback, useEffect, useState } from "react";
import { GitBranch, GitPullRequest, RotateCcw, FileText } from "@/components/icons/actions/action-icons";
import toast from "react-hot-toast";
import { Button } from "@/components/ui/button";
import { ConfirmDialog } from "@/components/ui/confirm-dialog";
import { ItemGroup, ItemList, WorkbenchItem } from "@/components/ui/item";
import { PresenceDot } from "@/components/ui/presence-dot";
import { HelpLabel } from "@/components/ui/help-text";
import { invokeDesktop } from "@/lib/desktop";
import {
  connectorWatchStart,
  connectorWatchStop,
  connectorGitStatus,
  connectorFileDiff,
  connectorFileRevert,
  connectorOpenPr,
  onConnectorChanges,
  type GitStatus,
  type FileStatus,
} from "@/lib/desktopConnector";

/** An app that can open a workspace dir (Finder + installed editors). */
export interface Opener {
  key: string;
  label: string;
}

/** Colorize a unified diff into per-line spans (no external diff lib). */
function DiffView({ diff }: { diff: string }) {
  if (!diff.trim()) {
    return <p className="text-compact text-content-muted px-2 py-1"><HelpLabel help="The file is binary or its text is unchanged.">No textual diff.</HelpLabel></p>;
  }
  return (
    <pre className="text-compact bg-zinc-950 rounded-sm p-2 overflow-auto max-h-72 leading-reading">
      {diff.split("\n").map((line, i) => {
        const c = line[0];
        const cls =
          line.startsWith("+++") || line.startsWith("---")
            ? "text-content-muted"
            : line.startsWith("@@")
              ? "text-info-400"
              : c === "+"
                ? "text-success-400"
                : c === "-"
                  ? "text-removed-400"
                  : "text-content-muted";
        return (
          <div key={i} className={cls}>
            {line || " "}
          </div>
        );
      })}
    </pre>
  );
}

/** Live changed-files + git status + per-file diff / revert for one connector's
 *  workdir. Purely a LOCAL view: it watches the disk, shells git, and opens
 *  local tools — no message or permission decision touches the gateway. */
export function ConnectorChanges({ name, openers }: { name: string; openers: Opener[] }) {
  const [git, setGit] = useState<GitStatus | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [open, setOpen] = useState<string | null>(null); // path with an expanded diff
  const [diff, setDiff] = useState<string>("");
  const [diffLoading, setDiffLoading] = useState(false);
  const [reverting, setReverting] = useState<string | null>(null);
  const [pendingRevertPath, setPendingRevertPath] = useState<string | null>(null);
  const [busyPr, setBusyPr] = useState(false);

  const load = useCallback(async () => {
    try {
      setGit(await connectorGitStatus(name));
      setError(null);
    } catch (e) {
      setError(typeof e === "string" ? e : "couldn't read git status");
    }
  }, [name]);

  // Start the FSEvents watch + one immediate status read; live-update on the
  // debounced `connector://changes` stream. Cleanup stops the watcher so they
  // don't accumulate across opens.
  useEffect(() => {
    let unlisten = () => {};
    let cancelled = false;
    void connectorWatchStart(name).catch(() => {});
    void load();
    void onConnectorChanges((payload) => {
      if (payload.name === name) setGit(payload.git);
    }).then((u) => (cancelled ? u() : (unlisten = u)));
    return () => {
      cancelled = true;
      unlisten();
      void connectorWatchStop(name).catch(() => {});
    };
  }, [name, load]);

  async function toggleDiff(path: string) {
    if (open === path) {
      setOpen(null);
      return;
    }
    setOpen(path);
    setDiff("");
    setDiffLoading(true);
    try {
      setDiff(await connectorFileDiff(name, path));
    } catch (e) {
      setDiff(typeof e === "string" ? e : "couldn't load diff");
    } finally {
      setDiffLoading(false);
    }
  }

  async function revert(path: string) {
    setReverting(path);
    try {
      await connectorFileRevert(name, path);
      toast.success("Reverted");
      if (open === path) setOpen(null);
      setPendingRevertPath(null);
      await load();
    } catch (e) {
      toast.error(typeof e === "string" ? e : "Unable to discard changes. Try again.");
    } finally {
      setReverting(null);
    }
  }

  async function openPr() {
    setBusyPr(true);
    try {
      await connectorOpenPr(name);
    } catch (e) {
      toast.error(typeof e === "string" ? e : "couldn't open a PR");
    } finally {
      setBusyPr(false);
    }
  }

  if (error) {
    return <p className="text-compact text-removed-400">{error}</p>;
  }
  if (git === null) {
    return <p className="text-compact text-content-muted">Loading…</p>;
  }
  if (!git.is_repo) {
    return (
      <p className="text-compact text-content-muted">
        <HelpLabel help="Initialize or open a Git repository to track changes.">Not a Git repository.</HelpLabel>
      </p>
    );
  }

  const primaryOpener = openers[0];

  return (
    <div>
      {/* status header */}
      <div className="flex items-center gap-2 mb-3 text-compact">
        <GitBranch className="w-3.5 h-3.5 text-content-muted shrink-0" />
        <span className="font-medium text-content-secondary truncate">{git.branch || "(detached)"}</span>
        {git.dirty ? (
          <PresenceDot contentSize="small" className="bg-amber-400" title="uncommitted changes" />
        ) : (
          <span className="text-compact text-content-muted">clean</span>
        )}
        {(git.ahead > 0 || git.behind > 0) && (
          <span className="text-compact text-content-muted tabular-nums">
            {git.ahead > 0 && `↑${git.ahead}`} {git.behind > 0 && `↓${git.behind}`}
          </span>
        )}
        <Button action="openPr" content="iconText"
          variant="secondary"
          controlSize="compact"
          className="ml-auto"
          loading={busyPr}
          onClick={() => void openPr()}
        >
          <GitPullRequest className="w-3.5 h-3.5" />
        </Button>
      </div>

      {git.files.length === 0 ? (
        <p className="text-compact text-content-muted">No changed files.</p>
      ) : (
        <ItemList presentationLevel="medium" controlSize="regular" className="max-h-[55vh] overflow-auto pr-1">
          {git.files.map((f: FileStatus) => (
            <ItemGroup key={f.path} className="text-compact">
              <WorkbenchItem containerRole="presentation" title={f.path}
                leading={<span
                  className="font-code text-minimal text-content-muted w-6 shrink-0 uppercase"
                  title={f.status}
                >
                  {f.status.trim() || "?"}
                </span>}
                actions={<><Button action="preview" variant="plain"
                  type="button"
                  onClick={() => void toggleDiff(f.path)}
                  className="text-content-primary hover:text-content-strong"
                  title={f.path}
                >
                  View diff
                </Button>
                {primaryOpener && (
                  <Button action="open" variant="plain"
                    type="button"
                    title={`Open in ${primaryOpener.label}`}
                    aria-label={`Open in ${primaryOpener.label}`}
                    className="text-content-primary hover:text-content-strong shrink-0"
                    onClick={() =>
                      void invokeDesktop("open_path", {
                        name,
                        path: f.path,
                        opener: primaryOpener.key,
                      }).catch((e) =>
                        toast.error(typeof e === "string" ? e : "couldn't open the file")
                      )
                    }
                  >
                    <FileText className="w-3.5 h-3.5" />
                  </Button>
                )}
                <Button action="discard" variant="plain"
                  type="button"
                  title="Discard changes (revert)"
                  aria-label="Discard changes"
                  disabled={reverting === f.path}
                  className="text-removed-400 hover:text-removed-300 disabled:opacity-50 shrink-0"
                  onClick={() => setPendingRevertPath(f.path)}
                >
                  <RotateCcw className="w-3.5 h-3.5" />
                </Button>
                </>}
                className="border-0"
              />
              {open === f.path && (
                <div className="ml-8 mt-1 mb-1">
                  {diffLoading ? (
                    <p className="text-compact text-content-muted px-2">Loading diff…</p>
                  ) : (
                    <DiffView diff={diff} />
                  )}
                </div>
              )}
            </ItemGroup>
          ))}
        </ItemList>
      )}
      {pendingRevertPath && (
        <ConfirmDialog
          title="Discard uncommitted changes"
          confirmAction="discard"
          confirmLabel="Discard changes"
          busy={reverting === pendingRevertPath}
          onConfirm={() => void revert(pendingRevertPath)}
          onClose={() => setPendingRevertPath(null)}
        >
          Discard all uncommitted changes to <code className="font-code">{pendingRevertPath}</code>? This cannot be undone.
        </ConfirmDialog>
      )}
    </div>
  );
}
