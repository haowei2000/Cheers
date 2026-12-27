import { BotPermission, PermissionEffect, type TurnPermissions } from "@/api/bots";
import { DropdownSelect } from "@/components/ui/dropdown-select";
import { Field } from "@/components/ui/field";

const labels: Record<BotPermission, string> = {
  [BotPermission.ChannelRead]: "Read channels and messages",
  [BotPermission.ChannelWrite]: "Update channel activity and tags",
  [BotPermission.MessagesWrite]: "Post messages and cards",
  [BotPermission.FilesRead]: "Read files and artifacts",
  [BotPermission.FilesWrite]: "Create, edit and upload files",
  [BotPermission.FilesDelete]: "Delete or move files",
  [BotPermission.WorkspaceRead]: "Read shared workspaces",
  [BotPermission.MembershipWrite]: "Leave channels or open DMs",
  [BotPermission.ProfileWrite]: "Update bot status",
};

const effectLabels: Record<PermissionEffect, string> = {
  [PermissionEffect.Allow]: "Allow",
  [PermissionEffect.Ask]: "Ask every time",
  [PermissionEffect.Deny]: "Deny",
};

export function PermissionFields({ values, approvable, busy, onChange }: {
  values: TurnPermissions;
  approvable: BotPermission[];
  busy?: boolean;
  onChange: (permission: BotPermission, effect: PermissionEffect) => void;
}) {
  return Object.values(BotPermission).map((key) => {
    const current = values[key] ?? PermissionEffect.Deny;
    const choices = Object.values(PermissionEffect).filter(
      (effect) => effect !== PermissionEffect.Ask || approvable.includes(key),
    );
    return (
      <Field key={key} label={labels[key]}>
        <DropdownSelect
          ariaLabel={labels[key]}
          disabled={busy}
          label={effectLabels[current]}
          value={current}
          options={choices.map((value) => ({ value, label: effectLabels[value] }))}
          onSelect={(value) => {
            const next = choices.find((effect) => effect === value);
            if (next && next !== current) onChange(key, next);
          }}
        />
      </Field>
    );
  });
}
