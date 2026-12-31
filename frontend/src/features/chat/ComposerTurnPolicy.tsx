import { uuidV7 } from "@/lib/submissions/types";
import { useEffect, useCallback, useRef, useState } from "react";
import { BotPermission, TurnProfile, type TurnPolicy } from "@/api/bots";
import { DropdownIndicator } from "@/components/icons";
import { ComposerToolbarButton } from "@/components/ui/composer-toolbar-button";
import { DropdownSelect } from "@/components/ui/dropdown-select";
import { Field } from "@/components/ui/field";
import { PopoverPanel, usePopoverDismiss } from "@/components/ui/popover";
import { PermissionFields } from "@/features/bot-execution/PermissionFields";

const labels: Record<TurnProfile, string> = {
  [TurnProfile.Default]: "Default",
  [TurnProfile.ReadOnly]: "Read only",
  [TurnProfile.Edit]: "Edit",
  [TurnProfile.Custom]: "Custom",
};

const descriptions: Record<TurnProfile, string> = {
  [TurnProfile.Default]: "Use the bot’s current tool permissions.",
  [TurnProfile.ReadOnly]: "Read channels, files and shared workspaces. The bot can still reply.",
  [TurnProfile.Edit]: "Read, post messages and edit files. Moving or deleting files requires approval.",
  [TurnProfile.Custom]: "Only the operations you select below can run.",
};

const defaultPolicy: TurnPolicy = {};

// A late response cannot clear a newer selection or another channel's draft.
export function useTurnPolicy(channelId: string | undefined, confirmedOwner?: string) {
  const [draft, setDraft] = useState<{ channelId?: string; owner: string; policy: TurnPolicy }>();
  const policy = draft && draft.channelId === channelId ? draft.policy : defaultPolicy;
  const change = useCallback((next: TurnPolicy) => setDraft({ channelId, owner: uuidV7(), policy: next }), [channelId]);
  const owner = draft?.channelId === channelId ? draft?.owner : undefined;
  const sent = useCallback((confirmed: string | undefined) => {
    if (confirmed) setDraft((current) => current?.owner === confirmed ? undefined : current);
  }, []);
  useEffect(() => { sent(confirmedOwner); }, [sent, confirmedOwner]);
  return { policy, owner, change, sent };
}

export function ComposerTurnPolicy({ policy, onChange }: {
  policy: TurnPolicy;
  onChange: (policy: TurnPolicy) => void;
}) {
  const [open, setOpen] = useState(false);
  const root = useRef<HTMLDivElement>(null);
  const trigger = useRef<HTMLButtonElement>(null);
  const close = useCallback(() => setOpen(false), []);
  usePopoverDismiss(open, close, root, trigger);
  const profile = policy.turn_profile ?? TurnProfile.Default;
  const title = "Tool permissions for next message";
  const active = profile !== TurnProfile.Default;

  return (
    <div className="relative inline-flex shrink-0" ref={root}>
      <ComposerToolbarButton
        ref={trigger}
        type="button"
        selected={open || active}
        aria-label={title + " · " + labels[profile]}
        title={title + " · " + labels[profile]}
        aria-expanded={open}
        aria-haspopup="dialog"
        onClick={() => setOpen((value) => !value)}
      >
        <span className="min-w-0 flex-1 truncate">{active ? labels[profile] : "Tools"}</span>
        <DropdownIndicator expanded={open} />
      </ComposerToolbarButton>
      {open && (
        <PopoverPanel align="end" className="w-80 max-w-[calc(100vw-2rem)] max-h-[min(70vh,28rem)] overflow-y-auto p-3">
          <div className="flex flex-col gap-4" role="dialog" aria-label={title}>
            <Field label={title} status={descriptions[profile]}>
              <DropdownSelect
                ariaLabel="Turn profile"
                label={labels[profile]}
                value={profile}
                options={Object.values(TurnProfile).map((value) => ({ value, label: labels[value] }))}
                onSelect={(value) => {
                  const next = Object.values(TurnProfile).find((candidate) => candidate === value);
                  if (!next || next === profile) return;
                  if (next === TurnProfile.Default) onChange({});
                  else if (next === TurnProfile.Custom) onChange({ turn_profile: next, turn_permissions: {} });
                  else onChange({ turn_profile: next });
                }}
              />
            </Field>
            <p className="text-compact text-content-secondary">
              Applies to Cheers tools for this message only. Both you and the bot must have access.
            </p>
            {policy.turn_profile === TurnProfile.Custom && (
              <PermissionFields
                values={policy.turn_permissions}
                approvable={[BotPermission.FilesWrite, BotPermission.FilesDelete, BotPermission.MessagesWrite]}
                onChange={(key, effect) => onChange({
                  turn_profile: TurnProfile.Custom,
                  turn_permissions: { ...policy.turn_permissions, [key]: effect },
                })}
              />
            )}
          </div>
        </PopoverPanel>
      )}
    </div>
  );
}
