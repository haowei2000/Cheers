import { useEffect, useState } from "react";
import {
  BotPermission,
  PermissionEffect,
  getBotMcpPolicy,
  updateBotMcpPolicy,
  type BotMcpPolicy,
} from "@/api/bots";
import { Banner } from "@/components/ui/banner";
import { PermissionFields } from "@/features/bot-execution/PermissionFields";
import { SettingsCardSection } from "@/components/ui/settings-card";
import { SurfaceSpinner } from "@/components/ui/spinner";
import { messageOf, notify } from "@/lib/notify";

export function BotMcpPolicySection({ botId }: { botId: string }) {
  // Remount on navigation so a late save can never replace another bot's policy.
  return <PolicyEditor key={botId} botId={botId} />;
}

function PolicyEditor({ botId }: { botId: string }) {
  const [policy, setPolicy] = useState<BotMcpPolicy | null>(null);
  const [busy, setBusy] = useState(false);
  const [failure, setFailure] = useState<string>();
  const [attempt, setAttempt] = useState(0);

  useEffect(() => {
    let live = true;
    setFailure(undefined);
    getBotMcpPolicy(botId)
      .then((result) => {
        if (live) setPolicy(result);
      })
      .catch((error) => {
        if (live) setFailure(messageOf(error));
      });
    return () => {
      live = false;
    };
  }, [botId, attempt]);

  if (failure) {
    return (
      <Banner severity="error" action={{ label: "Retry", onClick: () => setAttempt(attempt + 1) }}>
        Could not load tool permissions. {failure}
      </Banner>
    );
  }
  if (!policy) return <SurfaceSpinner />;

  const change = async (permission: BotPermission, effect: PermissionEffect) => {
    if (busy) return;
    setBusy(true);
    try {
      setPolicy(await updateBotMcpPolicy(botId, permission, effect));
    } catch (error) {
      notify.error(messageOf(error));
    } finally {
      setBusy(false);
    }
  };

  return <BotPermissionFields policy={policy} busy={busy} onChange={change} />;
}

export function BotPermissionFields({ policy, busy, onChange }: {
  policy: BotMcpPolicy;
  busy: boolean;
  onChange: (permission: BotPermission, effect: PermissionEffect) => void;
}) {
  return (
    <SettingsCardSection
      title="Tool permissions"
      status={busy ? "Saving…" : "Restrictions apply immediately. New access starts with the next turn."}
    >
      <div className="space-y-4">
        <p className="text-regular text-content-secondary">
          Both the bot and the requester need access. “Ask every time” requires the requester’s
          approval and blocks unattended tasks.
        </p>
        <div className="grid gap-4 md:grid-cols-2">
          <PermissionFields
            values={{ ...policy.defaults, ...policy.permissions }}
            approvable={policy.approvable}
            busy={busy}
            onChange={onChange}
          />
        </div>
        <p className="text-compact text-content-secondary">
          Deleting or moving files requires an admin or owner role. On a person’s task,
          even “Allow” requires their approval.
        </p>
      </div>
    </SettingsCardSection>
  );
}
