import { useFocusOnOpen } from "@/hooks/useFocusOnOpen";
import { useEffect, useState } from "react";
import { Pencil } from "@/components/icons/actions/action-icons";
import { cn } from "@/lib/cn";
import { InlineEditActions } from "./inline-edit-actions";
import { Textarea } from "./textarea";

export interface InlineEditableTextProps {
  /** Current saved value. */
  value: string;
  /** Accessible name describing what is being edited (e.g. "annotation"). */
  label: string;
  /** Whether the user can click to enter edit mode. */
  editable?: boolean;
  /** Controlled edit mode override (optional). */
  editing?: boolean;
  onEditingChange?: (editing: boolean) => void;
  saving?: boolean;
  disabled?: boolean;
  rows?: number;
  maxLength?: number;
  placeholder?: string;
  className?: string;
  onSave: (next: string) => void | Promise<void>;
}

/**
 * Shared three-state click-to-edit text primitive:
 * - Rest: clean reading prose with no box clutter.
 * - Hover (when editable): subtle tint, `cursor-text`, and faint edit signifier.
 * - Editing: crisp `rounded-sm` focus ring, auto-focused Textarea, and `InlineEditActions`.
 */
export function InlineEditableText({
  value,
  label,
  editable = true,
  editing: controlledEditing,
  onEditingChange,
  saving = false,
  disabled = false,
  rows = 3,
  maxLength,
  placeholder,
  className,
  onSave,
}: InlineEditableTextProps) {
  const [uncontrolledEditing, setUncontrolledEditing] = useState(false);
  const isEditing = controlledEditing ?? uncontrolledEditing;
  const [draft, setDraft] = useState(value);
  const editorRef = useFocusOnOpen<HTMLTextAreaElement>(isEditing);

  useEffect(() => {
    if (!isEditing) setDraft(value);
  }, [isEditing, value]);

  const setEditing = (next: boolean) => {
    if (controlledEditing === undefined) setUncontrolledEditing(next);
    onEditingChange?.(next);
  };

  const commit = () => {
    const trimmed = draft.trim();
    if (!trimmed || saving) return;
    void onSave(draft);
    setEditing(false);
  };

  const cancel = () => {
    setDraft(value);
    setEditing(false);
  };

  if (isEditing) {
    return (
      <div className={cn("space-y-2 rounded-sm bg-canvas/60 p-2 ring-1 ring-inset ring-accent-400/60", className)}>
        <Textarea
          value={draft}
          onChange={(e) => setDraft(e.target.value)}
          rows={rows}
          ref={editorRef}
          disabled={saving || disabled}
          maxLength={maxLength}
          placeholder={placeholder}
          aria-label={`Edit ${label}`}
          controlSize="regular"
          className="bg-transparent ring-0 focus-visible:ring-0"
          onKeyDown={(e) => {
            if (e.key === "Escape" && !e.nativeEvent.isComposing) {
              e.preventDefault();
              cancel();
              return;
            }
            if (e.key === "Enter" && (e.metaKey || e.ctrlKey) && !e.nativeEvent.isComposing) {
              e.preventDefault();
              commit();
            }
          }}
        />
        <div className="flex justify-end">
          <InlineEditActions
            label={label}
            editing
            saving={saving}
            disabled={disabled || !draft.trim()}
            onEdit={() => {}}
            onCancel={cancel}
            onSave={commit}
          />
        </div>
      </div>
    );
  }

  if (!editable || disabled) {
    return (
      <p className={cn("whitespace-pre-wrap wrap-break-word font-reading text-regular text-content-primary", className)}>
        {value}
      </p>
    );
  }

  return (
    <div
      role="button"
      tabIndex={0}
      aria-label={`Click to edit ${label}`}
      onClick={() => {
        setDraft(value);
        setEditing(true);
      }}
      onKeyDown={(e) => {
        if (e.key === "Enter" || e.key === " ") {
          e.preventDefault();
          setDraft(value);
          setEditing(true);
        }
      }}
      className={cn(
        "group/inline-edit flex cursor-text items-start justify-between gap-2 rounded-sm px-2 py-1 -mx-2 -my-1 transition-colors hover:bg-control/60 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-zinc-700/60 dark:focus-visible:ring-zinc-300/60",
        className,
      )}
    >
      <p className="min-w-0 flex-1 whitespace-pre-wrap wrap-break-word font-reading text-regular text-content-primary">
        {value}
      </p>
      <Pencil
        className="mt-1 h-3.5 w-3.5 shrink-0 text-content-muted opacity-0 transition-opacity group-hover/inline-edit:opacity-70 group-focus-visible/inline-edit:opacity-70"
        aria-hidden="true"
      />
    </div>
  );
}
