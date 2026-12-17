import type { FormEvent, ReactNode } from "react";
import { Check } from "@/components/icons/actions/action-icons";
import { ActionButton } from "@/components/icons/actions/action-button";
import { Banner } from "./banner";
import { ButtonGroup } from "./button-group";
import { SettingsCardSection } from "./settings-card";
import { Spinner } from "./spinner";

export type AutoSaveState = "idle" | "saving" | "saved" | "error";

export interface AutoSaveSectionProps {
  title: ReactNode;
  description?: ReactNode;
  saveState?: AutoSaveState;
  error?: string | null;
  actions?: ReactNode;
  className?: string;
  children: ReactNode;
}

/**
 * Default settings pattern: instant auto-save on change/blur with a quiet
 * `Saving…` / `Saved` indicator in the section header and no explicit Save button.
 */
export function AutoSaveSection({
  title,
  description,
  saveState = "idle",
  error,
  actions,
  className,
  children,
}: AutoSaveSectionProps) {
  const statusNode =
    saveState === "saving" ? (
      <span className="inline-flex items-center gap-2 text-compact text-content-muted">
        <Spinner contentSize="small" />
        <span>Saving…</span>
      </span>
    ) : saveState === "saved" ? (
      <span className="inline-flex items-center gap-1 text-compact text-success-400">
        <Check className="h-3.5 w-3.5" aria-hidden="true" />
        <span>Saved</span>
      </span>
    ) : undefined;

  return (
    <SettingsCardSection
      title={title}
      description={description}
      status={statusNode}
      actions={actions}
      className={className}
    >
      <div className="space-y-4">
        {error && <Banner severity="error">{error}</Banner>}
        {children}
      </div>
    </SettingsCardSection>
  );
}

export interface ExplicitSaveFormProps {
  title?: ReactNode;
  description?: ReactNode;
  dirty: boolean;
  canSave?: boolean;
  saving?: boolean;
  error?: string | null;
  saveLabel?: string;
  onSave: () => void;
  onDiscard?: () => void;
  actionsLabel?: string;
  className?: string;
  children: ReactNode;
}

/**
 * Explicit-commit form pattern for multi-field validation, destructive, or
 * security-sensitive changes that must only take effect on explicit Save.
 */
export function ExplicitSaveForm({
  title,
  description,
  dirty,
  canSave,
  saving = false,
  error,
  saveLabel = "Save",
  onSave,
  onDiscard,
  actionsLabel = "Form actions",
  className,
  children,
}: ExplicitSaveFormProps) {
  const readyToSave = canSave ?? dirty;
  function handleSubmit(event: FormEvent) {
    event.preventDefault();
    if (readyToSave && !saving) onSave();
  }

  const formBody = (
    <form onSubmit={handleSubmit} className={title ? "space-y-4" : className}>
      {error && <Banner severity="error">{error}</Banner>}
      <fieldset disabled={saving} className="min-w-0 space-y-4">
        {children}
      </fieldset>
      <ButtonGroup label={actionsLabel} className="justify-end">
        {dirty && onDiscard && (
          <ActionButton
            action="cancel"
            context="dialog"
            accessibleLabel="Discard changes"
            disabled={saving}
            onClick={onDiscard}
          />
        )}
        <ActionButton
          action="save"
          context="settings"
          type="submit"
          accessibleLabel={saveLabel}
          disabled={!readyToSave || saving}
          loading={saving}
        />
      </ButtonGroup>
    </form>
  );

  if (!title) return formBody;

  return (
    <SettingsCardSection title={title} description={description} className={className}>
      {formBody}
    </SettingsCardSection>
  );
}
