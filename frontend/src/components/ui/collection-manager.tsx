import { useState, type ReactNode } from "react";
import { EmptyState } from "./empty-state";
import { AlertTriangle } from "@/components/icons/actions/action-icons";
import { Button } from "./button";
import { ButtonGroup } from "./button-group";
import { ActionButton } from "@/components/icons";
import { controlMinHeightClasses } from "./control-size";
import { SearchInput } from "./search-input";
import { ItemList } from "./item";
import type { PresentationLevel } from "./presentation";
import type { ControlSize } from "./control-size";
import { HelpLabel } from "./help-text";
import { cn } from "@/lib/cn";

export type CollectionMode =
  | { kind: "browse" }
  | { kind: "add" }
  | { kind: "edit"; id: string }
  | { kind: "delete"; id: string };

type CollectionAddProps =
  | { showAdd: false; addLabel?: string; onAdd?: () => void }
  | { showAdd?: true; addLabel: string; onAdd: () => void };

/**
 * Canonical shell for searchable, editable collections such as Claims, Links,
 * Grants, Passkeys, and Sessions. Business rows remain OperationsItems; add,
 * edit, and delete are explicit list modes rather than unrelated page forms.
 */
export function CollectionManager({
  label,
  tip,
  count,
  query,
  onQueryChange,
  searchPlaceholder = "Search items",
  addLabel,
  onAdd,
  addDisabled,
  showAdd = true,
  showSearch = true,
  showHeader = true,
  searchDisabled,
  headerAction,
  tabs,
  presentationLevel = "medium",
  controlSize = "regular",
  maxItems,
  children,
  className,
}: {
  label: ReactNode;
  tip?: ReactNode;
  count?: number;
  query: string;
  onQueryChange: (query: string) => void;
  searchPlaceholder?: string;
  addDisabled?: boolean;
  showSearch?: boolean;
  /** Hide the collection's local toolbar when its title and actions live in panel chrome. */
  showHeader?: boolean;
  searchDisabled?: boolean;
  headerAction?: ReactNode;
  tabs?: ReactNode;
  presentationLevel?: PresentationLevel;
  controlSize?: ControlSize;
  maxItems?: number;
  children: ReactNode;
  className?: string;
} & CollectionAddProps) {
  const [searchOpen, setSearchOpen] = useState(false);
  const isSearching = showSearch && (searchOpen || Boolean(query));
  const closeSearch = () => {
    onQueryChange("");
    setSearchOpen(false);
  };

  const addControl = showAdd ? (
    <ActionButton
      action="add"
      context="toolbar"
      type="button"
      accessibleLabel={addLabel}
      controlSize={controlSize}
      disabled={addDisabled}
      onClick={onAdd}
      className="shrink-0"
    />
  ) : null;

  return (
    <section className={cn("min-w-0", className)}>
      {showHeader && (isSearching ? (
        <div
          className={cn(
            "flex min-w-0 items-center gap-2 px-1 pb-2",
            controlMinHeightClasses[controlSize],
          )}
        >
          <SearchInput
            containerClassName="flex-1"
            aria-label={searchPlaceholder}
            controlSize={controlSize}
            value={query}
            onChange={(event) => onQueryChange(event.target.value)}
            onKeyDown={(event) => {
              if (event.key === "Escape") closeSearch();
            }}
            placeholder={searchPlaceholder}
          />
          <ButtonGroup label="Search actions" controlSize={controlSize}>
            <ActionButton
              action="close"
              context="windowChrome"
              type="button"
              controlSize={controlSize}
              accessibleLabel="Close search"
              onClick={closeSearch}
            />
            {headerAction}
            {addControl}
          </ButtonGroup>
        </div>
      ) : (
        <header
          className={cn(
            "flex items-center justify-between gap-2 px-1 font-utility text-compact font-semibold uppercase tracking-overline text-content-muted pb-2",
            controlMinHeightClasses[controlSize],
          )}
        >
          <div className="flex min-w-0 items-center gap-2">
            <HelpLabel help={tip}><span className="min-w-0 truncate">{label}</span></HelpLabel>
            {typeof count === "number" && (
              <span className="font-normal tabular-nums text-content-muted">{count}</span>
            )}
          </div>
          <ButtonGroup label="Collection actions" controlSize={controlSize}>
            {headerAction}
            {showSearch && (
              <ActionButton
                action="search"
                context="toolbar"
                type="button"
                accessibleLabel={searchPlaceholder}
                controlSize={controlSize}
                disabled={searchDisabled}
                onClick={() => setSearchOpen(true)}
              />
            )}
            {addControl}
          </ButtonGroup>
        </header>
      ))}

      {tabs && (
        <div className="pb-2">
          {tabs}
        </div>
      )}

      <ItemList presentationLevel={presentationLevel} controlSize={controlSize} maxItems={maxItems}>
        {children}
      </ItemList>
    </section>
  );
}

/** Add-by-search mode used by member, destination, mention, and session pickers. */
export function CollectionPickerItem({
  title,
  query,
  onQueryChange,
  placeholder,
  onCancel,
  children,
}: {
  title: ReactNode;
  query: string;
  onQueryChange: (query: string) => void;
  placeholder: string;
  onCancel: () => void;
  children: ReactNode;
}) {
  return (
    <div role="listitem" data-collection-mode="add" className="rounded-sm bg-zinc-900/80 px-2 py-2">
      <div className={cn("flex items-center gap-2", controlMinHeightClasses.compact)}>
        <span className="min-w-0 flex-1 truncate font-utility text-regular font-semibold text-content-primary">{title}</span>
        <ActionButton action="cancel" context="form" controlSize="compact" onClick={onCancel} />
      </div>
      <SearchInput
        containerClassName="mt-1"
        aria-label={placeholder}
        controlSize="regular"
        value={query}
        onChange={(event) => onQueryChange(event.target.value)}
        placeholder={placeholder}
      />
      <ItemList presentationLevel="medium" controlSize="regular" className="mt-1 max-h-44 overflow-y-auto">
        {children}
      </ItemList>
    </div>
  );
}

/** Add/edit mode occupies one list position; edit replaces the original row. */
export function CollectionEditorItem({
  mode,
  title,
  children,
  onCancel,
  onSave,
  saving,
  saveDisabled,
}: {
  mode: "add" | "edit";
  title: ReactNode;
  children: ReactNode;
  onCancel: () => void;
  onSave: () => void;
  saving?: boolean;
  saveDisabled?: boolean;
}) {
  return (
    <div
      role="listitem"
      data-collection-mode={mode}
      className="rounded-sm bg-zinc-900/80 px-2 py-2"
    >
      <div className={cn("flex items-center gap-2", controlMinHeightClasses.compact)}>
        <span className="min-w-0 flex-1 truncate font-utility text-regular font-semibold text-content-primary">
          {title}
        </span>
        <span className="font-utility text-compact font-semibold uppercase tracking-label text-content-muted">
          {mode}
        </span>
      </div>
      <div className="grid min-w-0 gap-2 py-1 sm:grid-cols-2">{children}</div>
      <div className="flex justify-end gap-1 pt-1">
        {mode === "edit" ? (
          <>
            <ActionButton action="cancel" context="inlineEdit" accessibleLabel="Cancel editing item" controlSize="compact" onClick={onCancel} disabled={saving} />
            <ActionButton action="save" context="inlineEdit" accessibleLabel="Save item" controlSize="compact" loading={saving} disabled={saveDisabled} onClick={onSave} />
          </>
        ) : (
          <>
            <ActionButton action="cancel" context="form" controlSize="compact" onClick={onCancel} disabled={saving} />
            <ActionButton action="create" context="form" controlSize="compact" loading={saving} disabled={saveDisabled} onClick={onSave} />
          </>
        )}
      </div>
    </div>
  );
}

/** A consequential collection action never fires from a lone icon: the row
 * changes into an explicit confirmation mode. */
export function CollectionConfirmationItem({
  title,
  description,
  action,
  prompt,
  onCancel,
  onConfirm,
  busy,
}: {
  title: ReactNode;
  description: ReactNode;
  action: "delete" | "remove" | "revoke" | "unlink" | "block" | "uninstall";
  prompt: ReactNode;
  onCancel: () => void;
  onConfirm: () => void;
  busy?: boolean;
}) {
  return (
    <div role="listitem" data-collection-mode="delete" className="rounded-sm bg-control px-3 py-2">
      <div className="flex items-start gap-2">
        <AlertTriangle className="h-4 w-4 shrink-0 text-danger-400" aria-hidden="true" />
        <div className="min-w-0 flex-1 space-y-1">
          <p className="break-words font-utility text-regular font-semibold text-content-primary">{title}</p>
          <p className="font-utility text-compact text-danger-400">{prompt}</p>
          <p className="break-words font-utility text-compact text-content-secondary">{description}</p>
        </div>
      </div>
      <div className="mt-2 flex justify-end">
        <ButtonGroup label="Confirmation actions" controlSize="compact">
          <ActionButton action="cancel" context="confirmation" controlSize="compact" onClick={onCancel} disabled={busy} />
          <ActionButton action={action} context="confirmation" controlSize="compact" loading={busy} onClick={onConfirm} />
        </ButtonGroup>
      </div>
    </div>
  );
}

/** Delete-specific compatibility wrapper for existing collection managers. */
export function CollectionDeleteItem({
  title,
  description,
  onCancel,
  onConfirm,
  deleting,
}: {
  title: ReactNode;
  description: ReactNode;
  onCancel: () => void;
  onConfirm: () => void;
  deleting?: boolean;
}) {
  return (
    <CollectionConfirmationItem
      title={title}
      description={description}
      action="delete"
      prompt="Delete?"
      onCancel={onCancel}
      onConfirm={onConfirm}
      busy={deleting}
    />
  );
}

export function CollectionEmptyItem({
  query,
  onClear,
}: {
  query?: string;
  onClear?: () => void;
}) {
  const searching = Boolean(query?.trim());
  // The shared compact empty state, not a row: a fake row with a divider reads
  // as one real (blank) item in the list.
  return (
    <EmptyState
      title={searching ? "No matching items" : "No items yet"}
      className="py-4"
      action={searching && onClear ? (
          <Button action="clear" type="button" variant="ghost" controlSize="compact" onClick={onClear} />
        ) : undefined}
    />
  );
}
