import { AsyncContent } from "@/components/ui/async-content";
import { useCallback, useEffect, useState } from "react";
import { ActionButton } from "@/components/icons/actions/action-button";
import { Banner } from "@/components/ui/banner";
import { CheckboxField } from "@/components/ui/checkbox-field";
import { Field } from "@/components/ui/field";
import { Input } from "@/components/ui/input";
import { SettingsCard } from "@/components/ui/settings-card";
import { AutoSaveSection, type AutoSaveState } from "@/components/ui/settings-form";
import toast from "react-hot-toast";
import { AlertCircle, CircleCheck } from "@/components/icons/actions/action-icons";
import { useIsAdmin } from "@/stores/authStore";
import {
  getSttSettings,
  putSttSettings,
  testSttSettings,
  type SttSettings,
} from "@/api/adminSettings";

// Admin-only: the instance-wide speech-to-text endpoint used by the gateway's
// transcription worker (voice notes / audio uploads → transcript). Runtime
// setting — saving takes effect on the worker's next poll, no restart. Renders
// nothing for non-admins (route-level nav is also admin-gated; defense in depth).
export function AdminSttSettings() {
  const isAdmin = useIsAdmin();
  const [loading, setLoading] = useState(true);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [saveError, setSaveError] = useState<string | null>(null);
  const [loaded, setLoaded] = useState<SttSettings | null>(null);
  const [enabled, setEnabled] = useState(false);
  const [endpoint, setEndpoint] = useState("");
  const [model, setModel] = useState("");
  const [apiKey, setApiKey] = useState(""); // empty = keep the stored key
  const [clearKey, setClearKey] = useState(false);
  const [busy, setBusy] = useState<"save" | "test" | null>(null);
  const [saveState, setSaveState] = useState<AutoSaveState>("idle");
  const [testResult, setTestResult] = useState<{ ok: boolean; message: string } | null>(null);

  const load = useCallback(async () => {
    if (!isAdmin) return;
    setLoading(true);
    try {
      const value = await getSttSettings();
      setLoaded(value); setEnabled(value.enabled); setEndpoint(value.endpoint); setModel(value.model);
      setLoadError(null);
    } catch (error) { setLoadError(error instanceof Error ? error.message : "Couldn't load speech-to-text settings"); }
    finally { setLoading(false); }
  }, [isAdmin]);
  useEffect(() => { void load(); }, [load]);

  if (!isAdmin) return null;

  async function savePatch(patch?: Partial<{ enabled: boolean; endpoint: string; model: string; apiKey: string; clearKey: boolean }>) {
    if (!loaded || loading || loadError || busy) return;
    const nextEnabled = patch?.enabled ?? enabled;
    const nextEndpoint = patch?.endpoint ?? endpoint;
    const nextModel = patch?.model ?? model;
    const nextApiKey = patch?.apiKey ?? apiKey;
    const nextClearKey = patch?.clearKey ?? clearKey;
    const isDirty =
      nextEnabled !== loaded.enabled ||
      nextEndpoint !== loaded.endpoint ||
      nextModel !== loaded.model ||
      nextApiKey !== "" ||
      nextClearKey;
    if (!isDirty) return;

    setSaveError(null);
    setBusy("save");
    setSaveState("saving");
    setTestResult(null);
    try {
      const s = await putSttSettings({
        enabled: nextEnabled,
        endpoint: nextEndpoint,
        model: nextModel,
        // Omit to keep the stored key; "" clears it; non-empty replaces it.
        ...(nextClearKey ? { api_key: "" } : nextApiKey ? { api_key: nextApiKey } : {}),
      });
      setLoaded(s);
      setApiKey("");
      setClearKey(false);
      setSaveState("saved");
    } catch (e) {
      setSaveError(e instanceof Error ? e.message : "Failed to save");
      setSaveState("error");
    } finally {
      setBusy(null);
    }
  }

  async function test() {
    setBusy("test");
    setTestResult(null);
    try {
      const r = await testSttSettings();
      setTestResult({
        ok: r.ok,
        message: r.ok ? "Connected — the saved endpoint is reachable." : (r.error ?? "Connection test failed."),
      });
    } catch (e) {
      setTestResult({
        ok: false,
        message: e instanceof Error ? e.message : "Connection test failed.",
      });
    } finally {
      setBusy(null);
    }
  }

  return (
    <SettingsCard
      title="Transcription service"
      status="Audio leaves this instance, so only configure a service you trust."
      description={
        <>
          Voice messages and audio files are sent to the configured OpenAI-compatible
          <span className="mx-1 font-code text-compact text-content-secondary">/audio/transcriptions</span>
          endpoint.
        </>
      }
    >
      <AsyncContent loading={loading} error={loadError} onRetry={() => void load()}>
      <div className="max-w-lg space-y-4">
      <AutoSaveSection
        title="Endpoint configuration"
        saveState={saveState}
        error={saveError}
        actions={
          <ActionButton
            action="test"
            context="settings"
            controlSize="compact"
            accessibleLabel="Test the saved speech-to-text connection"
            onClick={() => void test()}
            disabled={busy !== null || !loaded?.configured}
            loading={busy === "test"}
            title={
              loaded?.configured
                ? "Send a short test clip using the saved settings"
                : "Configure the endpoint first to test"
            }
          />
        }
      >
        <CheckboxField
          label="Enable speech-to-text"
          hint="Transcripts are shown with messages and delivered to bots automatically."
          checked={enabled}
          onChange={(e) => {
            const next = e.target.checked;
            setEnabled(next);
            void savePatch({ enabled: next });
          }}
          disabled={busy !== null}
        />

        <Field label="Endpoint" htmlFor="stt-endpoint" hint="Base URL including /v1">
          <Input
            id="stt-endpoint"
            type="url"
            value={endpoint}
            onChange={(e) => setEndpoint(e.target.value)}
            onBlur={() => void savePatch()}
            placeholder="https://api.openai.com/v1 or http://cheers-stt:8000/v1"
            disabled={busy !== null}
          />
        </Field>

        <Field label="Model" htmlFor="stt-model">
          <Input
            id="stt-model"
            value={model}
            onChange={(e) => setModel(e.target.value)}
            onBlur={() => void savePatch()}
            placeholder="whisper-1"
            disabled={busy !== null}
          />
        </Field>

        <Field
          label="API key"
          htmlFor="stt-api-key"
          status={loaded?.api_key_set && !clearKey ? `Saved ${loaded.api_key_hint}` : undefined}
          hint={loaded?.api_key_set && !clearKey
            ? "Leave blank to keep the saved key."
            : "Leave blank if the service does not require authentication."}
        >
          <Input
            id="stt-api-key"
            type="password"
            value={apiKey}
            onChange={(e) => setApiKey(e.target.value)}
            onBlur={() => void savePatch()}
            disabled={clearKey || busy !== null}
            placeholder={
              loaded?.api_key_set
                ? "Enter a new key to replace it"
                : "sk-…"
            }
            autoComplete="off"
          />
          {loaded?.api_key_set && (
            <CheckboxField
              label="Clear the saved key"
              checked={clearKey}
              onChange={(e) => {
                const next = e.target.checked;
                setClearKey(next);
                void savePatch({ clearKey: next });
              }}
              controlSize="compact"
              disabled={busy !== null}
            />
          )}
        </Field>
      </AutoSaveSection>

      {testResult && (
        <Banner
          severity={testResult.ok ? "success" : "error"}
          icon={testResult.ok ? CircleCheck : AlertCircle}
        >
          {testResult.message}
        </Banner>
      )}
      </div>
      </AsyncContent>
    </SettingsCard>
  );
}
