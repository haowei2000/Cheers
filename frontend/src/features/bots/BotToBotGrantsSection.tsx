import { useCallback, useEffect, useMemo, useState } from "react";
import { Pencil, ShieldCheck, Trash2 } from "@/components/icons/actions/action-icons";
import { notify, messageOf } from "@/lib/notify";
import {
  getBotGrants,
  upsertBotGrant,
  deleteBotGrant,
  type BotGrants,
  type BotGrant,
  type BotGrantKind,
} from "@/api/bots";
import {
  CollectionDeleteItem,
  CollectionEditorItem,
  CollectionManager,
  type CollectionMode,
} from "@/components/ui/collection-manager";
import { controlIconClasses } from "@/components/ui/control-size";
import { Field } from "@/components/ui/field";
import { EmptyState } from "@/components/ui/empty-state";
import { IconButton } from "@/components/ui/icon-button";
import { OperationsItem } from "@/components/ui/item";
import { DropdownSelect } from "@/components/ui/dropdown-select";
import { Badge } from "@/components/ui/badge";
import { Combobox } from "@/components/ui/combobox";
import { EXPIRY_OPTIONS, expiresAtFor } from "./grantLabels";

export function BotToBotGrantsSection({ botId }: { botId: string }) {
  const [data, setData] = useState<BotGrants | null>(null);
  const [busy, setBusy] = useState(false);
  const [query, setQuery] = useState("");
  const [mode, setMode] = useState<CollectionMode>({ kind: "browse" });
  const [editing, setEditing] = useState<BotGrant | null>(null);
  const [grant, setGrant] = useState<BotGrantKind>("workspace_read");
  const [subjectId, setSubjectId] = useState("");
  const [decision, setDecision] = useState<"allow" | "deny">("deny");
  const [expiry, setExpiry] = useState("");

  const load = useCallback(async () => {
    try {
      setData(await getBotGrants(botId));
    } catch (error) {
      notify.error(messageOf(error));
    }
  }, [botId]);

  useEffect(() => { void load(); }, [load]);

  const kindLabel = useMemo(() => Object.fromEntries(
    (data?.grant_kinds ?? []).map((kind) => [kind.kind, kind.label]),
  ) as Record<string, string>, [data]);
  const subjectLabel = useMemo(() => Object.fromEntries(
    (data?.subjects ?? []).map((subject) => [subject.bot_id, subject.label]),
  ) as Record<string, string>, [data]);
  const visibleGrants = useMemo(() => {
    const normalized = query.trim().toLocaleLowerCase();
    const grants = data?.grants ?? [];
    if (!normalized) return grants;
    return grants.filter((rule) => (
      `${kindLabel[rule.grant] ?? rule.grant} ${subjectLabel[rule.subject_id] ?? rule.subject_id} ${rule.decision}`
        .toLocaleLowerCase()
        .includes(normalized)
    ));
  }, [data, kindLabel, query, subjectLabel]);

  const reset = () => {
    setMode({ kind: "browse" });
    setEditing(null);
    setGrant("workspace_read");
    setSubjectId("");
    setDecision("deny");
    setExpiry("");
  };
  const beginAdd = () => {
    reset();
    setMode({ kind: "add" });
  };
  const beginEdit = (rule: BotGrant) => {
    setEditing(rule);
    setGrant(rule.grant);
    setSubjectId(rule.subject_id);
    setDecision(rule.decision);
    setExpiry(rule.expires_at ? "preserve" : "");
    setMode({ kind: "edit", id: `${rule.grant}:${rule.channel_id}:${rule.subject_id}` });
  };

  async function save() {
    if (!subjectId) return;
    setBusy(true);
    try {
      await upsertBotGrant(botId, {
        channel_id: editing?.channel_id || undefined,
        subject_id: subjectId,
        grant,
        decision,
        expires_at: expiresAtFor(expiry, editing?.expires_at),
      });
      await load();
      reset();
    } catch (error) {
      notify.error(messageOf(error));
    } finally {
      setBusy(false);
    }
  }

  async function remove(rule: BotGrant) {
    setBusy(true);
    try {
      await deleteBotGrant(botId, {
        channel_id: rule.channel_id || undefined,
        subject_id: rule.subject_id,
        grant: rule.grant,
      });
      await load();
      reset();
    } catch (error) {
      notify.error(messageOf(error));
    } finally {
      setBusy(false);
    }
  }

  if (!data) return <OperationsItem title="Loading bot-to-bot grants…" />;

  const editor = (editorMode: "add" | "edit", key?: string) => (
    <CollectionEditorItem
      key={key}
      mode={editorMode}
      title={editorMode === "add" ? "Add bot-to-bot rule" : "Edit bot-to-bot rule"}
      onCancel={reset}
      onSave={() => void save()}
      saving={busy}
      saveDisabled={!subjectId}
    >
      <Field label="Permission">
        <DropdownSelect
          ariaLabel="Permission"
          controlWidth="fill"
          label={data.grant_kinds.find((k) => k.kind === grant)?.label ?? grant}
          value={grant}
          options={data.grant_kinds.map((kind) => ({
            value: kind.kind,
            label: kind.label,
            disabled: editorMode === "edit" && kind.kind !== grant,
          }))}
          onSelect={(next) => {
            if (editorMode !== "edit") setGrant(next as BotGrantKind);
          }}
        />
      </Field>
      <Field label="Bot">
        <Combobox
          ariaLabel="Choose a bot"
          placeholder="Search bots…"
          controlSize="regular"
          value={subjectId}
          disabled={editorMode === "edit"}
          options={[
            { value: "*", label: "Any bot", searchText: "all wildcard" },
            ...data.subjects.map((subject) => ({
              value: subject.bot_id,
              label: subject.label,
              searchText: subject.bot_id,
            })),
          ]}
          onValueChange={(value) => setSubjectId(value ?? "")}
        />
      </Field>
      <Field label="Decision">
        <DropdownSelect
          ariaLabel="Decision"
          controlWidth="fill"
          label={decision === "allow" ? "Allow" : "Deny"}
          value={decision}
          options={[
            { value: "deny", label: "Deny" },
            { value: "allow", label: "Allow" },
          ]}
          onSelect={(next) => setDecision(next as "allow" | "deny")}
        />
      </Field>
      <Field label="Expiry">
        <DropdownSelect
          ariaLabel="Expiry"
          controlWidth="fill"
          label={
            expiry === "preserve"
              ? "Keep current expiry"
              : (EXPIRY_OPTIONS.find((o) => o.value === expiry)?.label ?? expiry)
          }
          value={expiry}
          options={[
            ...(editorMode === "edit" && editing?.expires_at
              ? [{ value: "preserve", label: "Keep current expiry" }]
              : []),
            ...EXPIRY_OPTIONS.map((option) => ({
              value: option.value,
              label: option.label,
            })),
          ]}
          onSelect={setExpiry}
        />
      </Field>
    </CollectionEditorItem>
  );

  return (
    <CollectionManager
      label="Bot-to-bot grants"
      tip="Control which other bots may command this bot or read its workspace. Specific rules override the shared-channel default."
      count={data.grants.length}
      query={query}
      onQueryChange={setQuery}
      searchPlaceholder="Search bot grants"
      addLabel="Add rule"
      onAdd={beginAdd}
      addDisabled={mode.kind !== "browse"}
      searchDisabled={mode.kind !== "browse"}
      presentationLevel="medium"
      controlSize="regular"
      className="border-t border-zinc-600/70 pt-5"
    >
      {mode.kind === "add" && editor("add")}
      {visibleGrants.map((rule) => {
        const id = `${rule.grant}:${rule.channel_id}:${rule.subject_id}`;
        if (mode.kind === "edit" && mode.id === id) return editor("edit", id);
        if (mode.kind === "delete" && mode.id === id) return (
          <CollectionDeleteItem
            key={id}
            title={`Remove ${kindLabel[rule.grant] ?? rule.grant} rule?`}
            description="The shared-channel default will apply again."
            onCancel={reset}
            onConfirm={() => void remove(rule)}
            deleting={busy}
          />
        );
        return (
          <OperationsItem
            key={id}
            leading={<ShieldCheck className={controlIconClasses.regular} />}
            title={`${kindLabel[rule.grant] ?? rule.grant} → ${rule.subject_id === "*" ? "any bot" : subjectLabel[rule.subject_id] || `${rule.subject_id.slice(0, 8)}…`}`}
            status={<Badge tone={rule.decision === "allow" ? "success" : "danger"} indicator>{rule.decision}</Badge>}
            criticalStatus={rule.expired ? <Badge tone="warning" indicator>Expired</Badge> : undefined}
            actions={(
              <>
                <IconButton label="Edit bot grant" controlSize="compact" onClick={() => beginEdit(rule)}><Pencil className={controlIconClasses.compact} /></IconButton>
                <IconButton label="Remove bot grant" tone="danger" controlSize="compact" onClick={() => setMode({ kind: "delete", id })}><Trash2 className={controlIconClasses.compact} /></IconButton>
              </>
            )}
          />
        );
      })}
      {visibleGrants.length === 0 && mode.kind !== "add" && (
        <div role="listitem">
          <EmptyState
            icon={ShieldCheck}
            title={query.trim() ? "No matching bot grants" : "No bot-to-bot grants yet"}
            hint={
              query.trim()
                ? "Try a different search term"
                : "Control which other bots may command this bot or read its workspace. Click + to add a rule."
            }
            className="py-6"
          />
        </div>
      )}
    </CollectionManager>
  );
}
