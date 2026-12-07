import { AsyncContent } from "@/components/ui/async-content";
import { useCallback, useEffect, useState } from "react";
import { ActionButton } from "@/components/icons/actions/action-button";
import { Banner } from "@/components/ui/banner";
import { EmptyState } from "@/components/ui/empty-state";
import { Field } from "@/components/ui/field";
import { Input } from "@/components/ui/input";
import { ItemList, OperationsItem } from "@/components/ui/item";
import { SettingsCard } from "@/components/ui/settings-card";
import { AutoSaveSection, type AutoSaveState } from "@/components/ui/settings-form";
import { Textarea } from "@/components/ui/textarea";
import toast from "react-hot-toast";
import { History } from "@/components/icons/actions/action-icons";
import { useIsAdmin } from "@/stores/authStore";
import {
  listRuntimeSettingRevisions,
  listRuntimeSettings,
  putRuntimeSetting,
  type RuntimeSetting,
  type RuntimeSettingRevision,
} from "@/api/adminSettings";

export function describeValue(value: number | null, setting: RuntimeSetting) {
  return value === null
    ? `default (${setting.default_value} ${setting.unit})`
    : `${value} ${setting.unit}`;
}

// What saving the form would do. A blank draft means "return to the default".
export function reviewDraft(draft: string, setting: RuntimeSetting) {
  const next = draft.trim() === "" ? null : Number(draft);
  return {
    next,
    changed: next !== setting.override_value,
    outOfRange: next !== null && !(Number.isInteger(next) && next >= setting.min && next <= setting.max),
  };
}

function RuntimeSettingCard({
  setting,
  onSaved,
}: {
  setting: RuntimeSetting;
  onSaved: (settings: RuntimeSetting[]) => void;
}) {
  const [draft, setDraft] = useState(String(setting.override_value ?? ""));
  const [reason, setReason] = useState("");
  const [busy, setBusy] = useState(false);
  const [saveState, setSaveState] = useState<AutoSaveState>("idle");
  const [saveError, setSaveError] = useState<string | null>(null);
  const [revisionsLoading, setRevisionsLoading] = useState(true);
  const [revisionsError, setRevisionsError] = useState<string | null>(null);
  const [revisions, setRevisions] = useState<RuntimeSettingRevision[] | null>(null);

  const reloadRevisions = useCallback(async () => {
    setRevisionsLoading(true);
    try {
      setRevisions(await listRuntimeSettingRevisions(setting.key));
      setRevisionsError(null);
    } catch (e) {
      setRevisionsError(e instanceof Error ? e.message : "Couldn't load change history");
    } finally { setRevisionsLoading(false); }
  }, [setting.key]);

  useEffect(() => {
    void reloadRevisions();
  }, [reloadRevisions]);

  const { next, changed, outOfRange } = reviewDraft(draft, setting);

  async function save(overrideDraft?: string) {
    const review = reviewDraft(overrideDraft ?? draft, setting);
    if (!review.changed || review.outOfRange || busy) return;
    setBusy(true);
    setSaveState("saving");
    setSaveError(null);
    try {
      onSaved(await putRuntimeSetting(setting.key, {
        value: review.next,
        reason: reason.trim() || "Updated via admin settings",
      }));
      setReason("");
      setSaveState("saved");
      await reloadRevisions();
    } catch (e) {
      setSaveError(e instanceof Error ? e.message : "Failed to save");
      setSaveState("error");
    } finally {
      setBusy(false);
    }
  }

  return (
    <SettingsCard
      title={setting.label}
      description={setting.description}
      status={`Live value: ${setting.effective_value} ${setting.unit}`}
    >
      <AutoSaveSection
        title="Configuration"
        className="max-w-lg"
        saveState={saveState}
        error={saveError}
      >
        <Field
          label={`Value (${setting.unit})`}
          htmlFor={`runtime-${setting.key}`}
          status={`Leave blank to use the default, ${setting.default_value}. Allowed: ${setting.min}–${setting.max}.`}
          error={outOfRange ? `Enter a whole number from ${setting.min} to ${setting.max}.` : undefined}
        >
          <Input
            id={`runtime-${setting.key}`}
            type="number"
            min={setting.min}
            max={setting.max}
            value={draft}
            onChange={(e) => setDraft(e.target.value)}
            onBlur={() => void save()}
            placeholder={String(setting.default_value)}
            disabled={busy}
          />
        </Field>

        <Field label="Reason for change (optional)" htmlFor={`runtime-${setting.key}-reason`} status="Recorded in change history when you edit the value.">
          <Textarea
            id={`runtime-${setting.key}-reason`}
            value={reason}
            onChange={(e) => setReason(e.target.value)}
            maxLength={500}
            rows={2}
            disabled={busy}
          />
        </Field>

        {changed && !outOfRange && (
          <Banner severity="info">
            Changes {describeValue(setting.override_value, setting)} to {describeValue(next, setting)} on blur.
          </Banner>
        )}
      </AutoSaveSection>

      <AsyncContent loading={revisionsLoading} error={revisionsError} onRetry={() => void reloadRevisions()}>
      <ItemList presentationLevel="medium" controlSize="regular" className="mt-4">
        {revisions?.length === 0 && <EmptyState icon={History} title="No changes yet" className="py-4" />}
        {revisions?.map((revision) => (
          <OperationsItem
            key={revision.id}
            title={`${revision.old_value ?? "default"} → ${revision.new_value ?? "default"}`}
            subtitle={<span title={revision.reason}>{revision.reason}</span>}
            metadata={`${revision.actor_name ?? "Deleted user"} · ${new Date(revision.created_at).toLocaleString()}`}
            actions={
              <ActionButton
                action="review"
                context="settings"
                accessibleLabel={`Review restoring ${describeValue(revision.old_value, setting)}`}
                title="Load the previous value into the form to review before saving"
                controlSize="compact"
                disabled={busy}
                onClick={() => {
                  setDraft(String(revision.old_value ?? ""));
                  setReason(`Restore value from before: ${revision.reason}`.slice(0, 500));
                }}
              />
            }
          />
        ))}
      </ItemList>
      </AsyncContent>
    </SettingsCard>
  );
}

// Admin-only: settings that apply without a restart. Each change shows its diff
// before saving and needs a reason, and the history can restore earlier values.
// Renders nothing for non-admins (route-level nav is also admin-gated).
export function AdminRuntimeSettings() {
  const isAdmin = useIsAdmin();
  const [settings, setSettings] = useState<RuntimeSetting[] | null>(null);

  const [loading, setLoading] = useState(true);
  const [loadError, setLoadError] = useState<string | null>(null);
  const load = useCallback(async () => {
    if (!isAdmin) return;
    setLoading(true);
    try { setSettings(await listRuntimeSettings()); setLoadError(null); }
    catch (error) { setLoadError(error instanceof Error ? error.message : "Couldn't load runtime settings"); }
    finally { setLoading(false); }
  }, [isAdmin]);
  useEffect(() => { void load(); }, [load]);

  if (!isAdmin) return null;

  return (
    <AsyncContent loading={loading} error={loadError} onRetry={() => void load()}>
      <div className="space-y-4">
        {settings?.map((setting) => (
          <RuntimeSettingCard key={setting.key} setting={setting} onSaved={setSettings} />
        ))}
      </div>
    </AsyncContent>
  );
}
