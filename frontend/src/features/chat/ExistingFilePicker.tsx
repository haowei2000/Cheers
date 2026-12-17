import { HelpLabel } from "@/components/ui/help-text";
import { Button as UiButton } from "@/components/ui/button";
import { useEffect, useState } from "react";
import { Loader2 } from "@/components/icons/actions/action-icons";
import { BallotCheckbox } from "@/components/ui/ballot-checkbox";
import { listChannelFiles } from "@/api/files";
import type { FileInfo } from "@/types";
import { Dialog } from "@/components/ui/dialog";
import { Button } from "@/components/ui/button";
import { FileTypeIcon } from "./fileIcon";
import { formatBytes } from "./fileUtils";

/**
 * Pick already-uploaded channel files to attach to the composer — the counterpart to
 * "upload from computer". Lists the channel's file library (listChannelFiles), multi-select,
 * and returns the chosen FileInfo[]. Files already attached to the draft are shown checked +
 * disabled so they can't be added twice.
 */
export function ExistingFilePicker({
  channelId,
  attachedIds,
  onPick,
  onClose,
  single = false,
}: {
  channelId: string;
  attachedIds: string[];
  onPick: (files: FileInfo[]) => void;
  onClose: () => void;
  single?: boolean;
}) {
  const [files, setFiles] = useState<FileInfo[] | null>(null);
  const [selected, setSelected] = useState<Set<string>>(new Set());
  const already = new Set(attachedIds);

  useEffect(() => {
    let alive = true;
    listChannelFiles(channelId)
      .then((f) => alive && setFiles(f))
      .catch(() => alive && setFiles([]));
    return () => {
      alive = false;
    };
  }, [channelId]);

  function toggle(id: string) {
    setSelected((prev) => {
      if (single) return prev.has(id) ? new Set() : new Set([id]);
      const next = new Set(prev);
      if (next.has(id)) next.delete(id);
      else next.add(id);
      return next;
    });
  }

  function confirm() {
    const picked = (files ?? []).filter((f) => selected.has(f.file_id));
    if (picked.length) onPick(picked);
    onClose();
  }

  return (
    <Dialog title={single ? "Choose a channel file" : "Pick channel files"} onClose={onClose} maxWidth="max-w-xl">
      {files === null ? (
        <div className="py-8 flex items-center justify-center gap-2 text-compact text-content-muted">
          <Loader2 className="w-4 h-4 animate-spin" /> Loading…
        </div>
      ) : files.length === 0 ? (
        <div className="py-8 text-center text-compact text-content-muted"><HelpLabel help={<>Upload a file from the composer first.</>}>No files in this channel yet.</HelpLabel>
        </div>
      ) : (
        <div className="max-h-[50vh] overflow-auto -mx-1">
          {files.map((f) => {
            const isAttached = already.has(f.file_id);
            const isSel = selected.has(f.file_id);
            const checked = isAttached || isSel;
            return (
              <UiButton content="iconText" controlWidth="fill" variant="plain" role="option" aria-selected={checked}
                key={f.file_id}
                type="button"
                selected={isSel}
                disabled={isAttached}
                onClick={() => toggle(f.file_id)}
                controlSize="regular" className={
 "flex items-center gap-3 rounded-sm text-left transition-colors "+
 (isAttached
 ? "opacity-50 cursor-not-allowed"
 : isSel
 ? ""
 : "hover:bg-zinc-800/60")
 }
              >
                <BallotCheckbox checked={checked} />
                <FileTypeIcon file={f} size={16} className="shrink-0" />
                <span
                  className="min-w-0 flex-1 truncate text-regular text-content-secondary"
                  title={f.original_filename || f.file_id}
                >
                  {f.original_filename || f.file_id.slice(0, 8)}
                </span>
                {typeof f.size_bytes === "number" && (
                  <span className="text-compact text-content-muted">{formatBytes(f.size_bytes)}</span>
                )}
                {isAttached && <span className="text-minimal text-content-muted">Added</span>}
              </UiButton>
            );
          })}
        </div>
      )}

      <div className="flex items-center justify-end gap-2 pt-1">
        <Button action="cancel" variant="ghost" controlSize="compact" onClick={onClose}>
          Cancel
        </Button>
        <Button action="add" controlSize="compact" onClick={confirm} disabled={selected.size === 0}>
          Add{selected.size > 0 ? ` (${selected.size})` : ""}
        </Button>
      </div>
    </Dialog>
  );
}
