import { AsyncContent } from "@/components/ui/async-content";
import { Banner } from "@/components/ui/banner";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { EmptyState } from "@/components/ui/empty-state";
import { CalendarClock, CirclePause, CirclePlay, History, Plus, Trash2 } from "lucide-react";
import toast from "react-hot-toast";
import { listChannels, listChannelMembers } from "@/api/channels";
import {
  createScheduledMessage,
  deleteScheduledMessage,
  listScheduledMessageRuns,
  listScheduledMessages,
  runScheduledMessageNow,
  updateScheduledMessage,
  type ScheduledMessage,
  type ScheduledMessageInput,
  type ScheduledMessageRun,
} from "@/api/scheduledMessages";
import { ActionButton } from "@/components/ui/action-button";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { ButtonGroup } from "@/components/ui/button-group";
import { Dialog } from "@/components/ui/dialog";
import { Field } from "@/components/ui/field";
import { IconButton } from "@/components/ui/icon-button";
import { InlineEditActions } from "@/components/ui/inline-edit-actions";
import { Input as UiInput } from "@/components/ui/input";
import { ItemSection, WorkbenchItem } from "@/components/ui/item";
import { Select as UiSelect } from "@/components/ui/select";
import { Textarea } from "@/components/ui/textarea";
import { CollectionConfirmationItem } from "@/components/ui/collection-manager";
import { SettingsCard } from "@/components/ui/settings-card";
import { listExtensions, type ExtensionSummary } from "@/features/chat/workbench/extensions/api";
import type { AutomationContribution } from "@/features/chat/workbench/extensions/package";
import { parsePersonalExtension } from "@/features/chat/workbench/extensions/parseOffThread";
import { listPersonalExtensions } from "@/lib/desktop";
import { isTauri } from "@/lib/serverConfig";
import type { Channel, MemberItem } from "@/types";

interface TemplateOption {
  extensionId: string;
  extensionTitle: string;
  automation: AutomationContribution;
}

interface FormState {
  id?: string;
  title: string;
  channelId: string;
  botId: string;
  content: string;
  kind: "once" | "interval" | "daily";
  runAt: string;
  everyMinutes: number;
  localTime: string;
  timezone: string;
  enabled: boolean;
  sourceExtensionId?: string;
  sourceAutomationId?: string;
}

function errorText(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

function localInput(date: Date): string {
  const shifted = new Date(date.getTime() - date.getTimezoneOffset() * 60_000);
  return shifted.toISOString().slice(0, 16);
}

function emptyForm(): FormState {
  const timezone = Intl.DateTimeFormat().resolvedOptions().timeZone || "UTC";
  return {
    title: "",
    channelId: "",
    botId: "",
    content: "",
    kind: "daily",
    runAt: localInput(new Date(Date.now() + 60 * 60_000)),
    everyMinutes: 1440,
    localTime: "09:00",
    timezone,
    enabled: true,
  };
}

export function toInput(form: FormState): ScheduledMessageInput {
  return {
    title: form.title,
    channelId: form.channelId,
    content: form.content,
    mentionIds: form.botId ? [form.botId] : [],
    schedule: form.kind === "once"
      ? { kind: "once", runAt: new Date(form.runAt).toISOString() }
      : form.kind === "interval" ? {
          kind: "interval",
          everyMinutes: form.everyMinutes,
          startAt: form.enabled ? new Date(Date.now() + form.everyMinutes * 60_000).toISOString() : undefined,
        } : { kind: "daily", localTime: form.localTime, timezone: form.timezone },
    enabled: form.enabled,
    sourceExtensionId: form.sourceExtensionId,
    sourceAutomationId: form.sourceAutomationId,
  };
}

function editForm(task: ScheduledMessage): FormState {
  return {
    id: task.id,
    title: task.title,
    channelId: task.channelId,
    botId: task.mentionIds[0] ?? "",
    content: task.content,
    kind: task.schedule.kind,
    runAt: localInput(new Date(task.schedule.runAt ?? Date.now() + 60 * 60_000)),
    everyMinutes: task.schedule.everyMinutes ?? 1440,
    localTime: task.schedule.localTime ?? "09:00",
    timezone: task.schedule.timezone ?? Intl.DateTimeFormat().resolvedOptions().timeZone ?? "UTC",
    enabled: task.enabled,
    sourceExtensionId: task.sourceExtensionId,
    sourceAutomationId: task.sourceAutomationId,
  };
}

export function scheduleLabel(task: ScheduledMessage): string {
  if (task.retryAttempt > 0 && task.nextRunAt) return `Retry ${task.retryAttempt}/3 · ${new Date(task.nextRunAt).toLocaleString()}`;
  if (task.schedule.kind === "once" && !task.nextRunAt && task.lastRunAt) return task.lastError ? "Failed" : "Completed";
  if (!task.enabled) return task.lastError ? "Failed" : "Paused";
  if (!task.nextRunAt) return "Completed";
  const cadence = task.schedule.kind === "interval"
    ? `Every ${task.schedule.everyMinutes} min`
    : task.schedule.kind === "daily"
      ? `Daily ${task.schedule.localTime} · ${task.schedule.timezone}`
      : "Once";
  return `${cadence} · Next ${new Date(task.nextRunAt).toLocaleString()}`;
}

export function ScheduledMessagesManager() {
  const [tasks, setTasks] = useState<ScheduledMessage[]>([]);
  const [channels, setChannels] = useState<Channel[]>([]);
  const [extensions, setExtensions] = useState<ExtensionSummary[]>([]);
  const [personalTemplates, setPersonalTemplates] = useState<TemplateOption[]>([]);
  const [members, setMembers] = useState<MemberItem[]>([]);
  const [form, setForm] = useState<FormState | null>(null);
  const initialForm = useRef<FormState | null>(null);
  function openForm(value: FormState) { initialForm.current = value; setForm(value); setFormError(null); }
  const [saving, setSaving] = useState(false);
  const [loading, setLoading] = useState(true);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [formError, setFormError] = useState<string | null>(null);
  const [actionError, setActionError] = useState<string | null>(null);
  const [deleteBusy, setDeleteBusy] = useState(false);
  const deleteInFlight = useRef(false);
  const [deletingId, setDeletingId] = useState<string | null>(null);
  const [history, setHistory] = useState<{ task: ScheduledMessage; runs: ScheduledMessageRun[] } | null>(null);

  const reload = useCallback(async () => {
    setLoading(true);
    try {
    const [nextTasks, nextChannels, nextExtensions, nextPersonal] = await Promise.all([
      listScheduledMessages(),
      listChannels(),
      listExtensions().catch(() => []),
      isTauri()
        ? listPersonalExtensions().then(async (stored) => Promise.all(stored.map(async (entry) => {
            const extension = await parsePersonalExtension(entry);
            return (extension.manifest.contributes.automations ?? []).map((automation) => ({
              extensionId: extension.manifest.id,
              extensionTitle: `${extension.manifest.title} (This Mac)`,
              automation,
            }));
          }))).then((groups) => groups.flat()).catch(() => [])
        : Promise.resolve([]),
    ]);
    setTasks(nextTasks);
    setChannels(nextChannels.filter((channel) => channel.is_member !== false));
    setExtensions(nextExtensions);
    setPersonalTemplates(nextPersonal);
    setLoadError(null);
    } catch (error) { setLoadError(errorText(error)); }
    finally { setLoading(false); }
  }, []);

  useEffect(() => { void reload(); }, [reload]);
  useEffect(() => {
    if (!form?.channelId) { setMembers([]); return; }
    void listChannelMembers(form.channelId)
      .then(setMembers)
      .catch((error) => toast.error(String(error)));
  }, [form?.channelId]);

  const templates = useMemo<TemplateOption[]>(() => [
    ...extensions.flatMap((extension) => extension.automations.map((automation) => ({
      extensionId: extension.id,
      extensionTitle: extension.title,
      automation,
    }))),
    ...personalTemplates,
  ], [extensions, personalTemplates]);
  const bots = members.filter((member) => member.member_type === "bot" && member.status !== "pending");
  const timezoneOptions = useMemo(() => Array.from(new Set([
    form?.timezone,
    Intl.DateTimeFormat().resolvedOptions().timeZone,
    "UTC",
    "Europe/Berlin",
    "America/New_York",
    "America/Los_Angeles",
    "Asia/Shanghai",
    "Asia/Tokyo",
    "Australia/Sydney",
  ].filter((value): value is string => Boolean(value)))), [form?.timezone]);

  const save = async () => {
    if (!form || saving) return;
    setFormError(null);
    if (!form.channelId || !form.title.trim() || !form.content.trim()) {
      setFormError("Title, channel, and message are required");
      return;
    }
    setSaving(true);
    try {
      if (form.id) await updateScheduledMessage(form.id, toInput(form));
      else await createScheduledMessage(toInput(form));
      setForm(null);
      await reload();
      toast.success(form.id ? "Scheduled task updated" : "Scheduled task created");
    } catch (error) {
      setFormError(errorText(error));
    } finally {
      setSaving(false);
    }
  };

  async function confirmDelete(id: string) {
    if (deleteInFlight.current) return;
    deleteInFlight.current = true;
    setDeleteBusy(true); setActionError(null);
    try {
      await deleteScheduledMessage(id);
      setDeletingId(null);
      await reload();
    } catch (error) { setActionError(errorText(error)); }
    finally { deleteInFlight.current = false; setDeleteBusy(false); }
  }

  const toggle = async (task: ScheduledMessage) => {
    const next = editForm(task);
    next.enabled = !task.enabled;
    try {
      await updateScheduledMessage(task.id, toInput(next));
      await reload();
    } catch (error) {
      toast.error(errorText(error));
    }
  };

  return (
    <>
      <SettingsCard
        title="Channel messages"
        description="Create, pause, and inspect recurring or one-time channel messages."
      >
      {actionError && <Banner severity="error">{actionError}</Banner>}
      <AsyncContent loading={loading} error={loadError} onRetry={() => void reload()}>
      <ItemSection
        label="Tasks"
        presentationLevel="medium"
        controlSize="regular"
        action={<IconButton label="New scheduled task" controlSize="compact" onClick={() => openForm(emptyForm())}><Plus className="h-3.5 w-3.5" aria-hidden="true" /></IconButton>}
      >
        {tasks.map((task) => deletingId === task.id ? (
          <CollectionConfirmationItem
            key={task.id}
            title={task.title}
            description="This scheduled task and its future runs will be removed."
            action="delete"
            prompt="Delete?"
            busy={deleteBusy}
            onCancel={() => { setDeletingId(null); setActionError(null); }}
            onConfirm={() => void confirmDelete(task.id)}
          />
        ) : (() => {
          const isCompletedOnce = task.schedule.kind === "once" && !task.nextRunAt && Boolean(task.lastRunAt);
          const taskBadge = task.lastError
            ? { label: "Failed", tone: "danger" as const }
            : isCompletedOnce || !task.nextRunAt
              ? { label: "Completed", tone: "success" as const }
              : !task.enabled
                ? { label: "Paused", tone: "neutral" as const }
                : { label: "Active", tone: "accent" as const };
          return (
          <WorkbenchItem
            key={task.id}
            title={task.title}
            subtitle={`#${task.channelName}`}
            preview={task.content}
            criticalStatus={<Badge tone={taskBadge.tone}>{taskBadge.label}</Badge>}
            status={scheduleLabel(task)}
            metadata={task.sourceExtensionId ? `Extension: ${task.sourceExtensionId}:${task.sourceAutomationId}` : undefined}
            actions={<ButtonGroup label={`${task.title} actions`}>
              <IconButton label={`Run ${task.title} now`} controlSize="compact" onClick={async () => { try { await runScheduledMessageNow(task.id); toast.success("Message sent"); await reload(); } catch (error) { toast.error(errorText(error)); } }}><CirclePlay className="h-3.5 w-3.5" aria-hidden="true" /></IconButton>
              <IconButton label={`Run history for ${task.title}`} controlSize="compact" onClick={async () => { try { setHistory({ task, runs: await listScheduledMessageRuns(task.id) }); } catch (error) { toast.error(errorText(error)); } }}><History className="h-3.5 w-3.5" aria-hidden="true" /></IconButton>
              {!(task.schedule.kind === "once" && !task.nextRunAt && task.lastRunAt) && <IconButton label={`${task.enabled ? "Pause" : "Resume"} ${task.title}`} controlSize="compact" onClick={() => void toggle(task)}>{task.enabled ? <CirclePause className="h-3.5 w-3.5" aria-hidden="true" /> : <CirclePlay className="h-3.5 w-3.5" aria-hidden="true" />}</IconButton>}
              <InlineEditActions
                label={task.title}
                editing={false}
                controlSize="compact"
                onEdit={() => openForm(editForm(task))}
                onSave={() => undefined}
                onCancel={() => undefined}
              />
              <Button action="delete" content="icon" variant="danger" controlSize="compact" title="Delete" aria-label={`Delete ${task.title}`} disabled={deleteBusy} onClick={() => { setDeletingId(task.id); setActionError(null); }}><Trash2 className="h-3.5 w-3.5" aria-hidden="true" /></Button>
            </ButtonGroup>}
          />
          );
        })())}
        {tasks.length === 0 && <EmptyState icon={CalendarClock} title="No scheduled tasks" className="py-4" />}
      </ItemSection>
      </AsyncContent>
      </SettingsCard>

      {form && <Dialog title={form.id ? "Edit scheduled task" : "New scheduled task"} onClose={() => setForm(null)} dirty={JSON.stringify(form) !== JSON.stringify(initialForm.current)} busy={saving} maxWidth="max-w-lg">
        <div className="space-y-4 p-5">
          {formError && <Banner severity="error">{formError}</Banner>}
          {!form.id && templates.length > 0 && <Field label="Extension template">
            <UiSelect defaultValue="" onChange={(event) => {
              const template = templates.find((item) => `${item.extensionId}:${item.automation.id}` === event.target.value);
              if (!template) return;
              setForm((current) => current && ({
                ...current,
                title: template.automation.title,
                content: template.automation.message,
                kind: template.automation.defaultSchedule.kind,
                everyMinutes: template.automation.defaultSchedule.kind === "interval" ? template.automation.defaultSchedule.everyMinutes : current.everyMinutes,
                localTime: template.automation.defaultSchedule.kind === "daily" ? template.automation.defaultSchedule.localTime : current.localTime,
                timezone: template.automation.defaultSchedule.kind === "daily" ? template.automation.defaultSchedule.timezone ?? Intl.DateTimeFormat().resolvedOptions().timeZone ?? "UTC" : current.timezone,
                sourceExtensionId: template.extensionId,
                sourceAutomationId: template.automation.id,
              }));
            }}>
              <option value="">Blank task</option>
              {templates.map((template) => <option key={`${template.extensionId}:${template.automation.id}`} value={`${template.extensionId}:${template.automation.id}`}>{template.extensionTitle} · {template.automation.title}</option>)}
            </UiSelect>
          </Field>}
          <Field label="Title" htmlFor="scheduled-title"><UiInput id="scheduled-title" value={form.title} maxLength={120} onChange={(event) => setForm({ ...form, title: event.target.value })} /></Field>
          <Field label="Channel" htmlFor="scheduled-channel"><UiSelect id="scheduled-channel" value={form.channelId} onChange={(event) => setForm({ ...form, channelId: event.target.value, botId: "" })}><option value="">Select channel</option>{channels.map((channel) => <option key={channel.channel_id} value={channel.channel_id}>{channel.name}</option>)}</UiSelect></Field>
          <Field label="Bot" htmlFor="scheduled-bot" hint="Optional. Selecting a bot mentions it and starts its normal channel workflow."><UiSelect id="scheduled-bot" value={form.botId} disabled={!form.channelId} onChange={(event) => setForm({ ...form, botId: event.target.value })}><option value="">No bot mention</option>{bots.map((bot) => <option key={bot.member_id} value={bot.member_id}>{bot.display_name || bot.username || bot.member_id}</option>)}</UiSelect></Field>
          <Field label="Message" htmlFor="scheduled-content"><Textarea id="scheduled-content" rows={6} maxLength={4000} value={form.content} onChange={(event) => setForm({ ...form, content: event.target.value })} /></Field>
          <div className="grid grid-cols-2 gap-3 max-sm:grid-cols-1">
            <Field label="Schedule"><UiSelect value={form.kind} onChange={(event) => setForm({ ...form, kind: event.target.value as FormState["kind"] })}><option value="daily">Daily</option><option value="interval">Interval</option><option value="once">Once</option></UiSelect></Field>
            {form.kind === "once"
              ? <Field label="Run at"><UiInput type="datetime-local" value={form.runAt} onChange={(event) => setForm({ ...form, runAt: event.target.value })} /></Field>
              : form.kind === "interval"
                ? <Field label="Every minutes"><UiInput type="number" min={5} max={10080} value={form.everyMinutes} onChange={(event) => setForm({ ...form, everyMinutes: Number(event.target.value) })} /></Field>
                : <Field label="Local time"><UiInput type="time" value={form.localTime} onChange={(event) => setForm({ ...form, localTime: event.target.value })} /></Field>}
          </div>
          {form.kind === "daily" && <Field label="Timezone"><UiSelect value={form.timezone} onChange={(event) => setForm({ ...form, timezone: event.target.value })}>{timezoneOptions.map((timezone) => <option key={timezone} value={timezone}>{timezone}</option>)}</UiSelect></Field>}
          <div className="flex justify-end pt-2">
            <ButtonGroup label="Scheduled task form actions">
              <ActionButton
                action="cancel"
                context="dialog"
                disabled={saving}
                onClick={() => setForm(null)}
              />
              <ActionButton
                action="save"
                context="settings"
                loading={saving}
                disabled={saving}
                onClick={() => void save()}
              />
            </ButtonGroup>
          </div>
        </div>
      </Dialog>}

      {history && <Dialog title={`${history.task.title} · Run history`} onClose={() => setHistory(null)} maxWidth="max-w-lg">
        <div className="p-5">
          <ItemSection label="Recent runs" presentationLevel="medium" controlSize="regular">
            {history.runs.map((run) => <WorkbenchItem
              key={run.id}
              title={run.status === "succeeded" ? "Message sent" : run.status === "failed" ? "Run failed" : "Running"}
              subtitle={`${run.trigger === "manual" ? "Manual" : "Scheduled"} · Attempt ${run.attempt} · ${new Date(run.scheduledFor).toLocaleString()}`}
              metadata={run.messageId ? `Message ${run.messageId}` : undefined}
              preview={run.error ?? undefined}
              criticalStatus={
                <Badge tone={run.status === "failed" ? "danger" : run.status === "succeeded" ? "success" : "warning"}>
                  {run.status}
                </Badge>
              }
            />)}
            {history.runs.length === 0 && <EmptyState icon={History} title="No runs yet" className="py-4" />}
          </ItemSection>
        </div>
      </Dialog>}
    </>
  );
}
