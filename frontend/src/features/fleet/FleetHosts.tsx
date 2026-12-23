import { useState } from "react";
import { Button } from "@/components/ui/button";
import { IconButton } from "@/components/ui/icon-button";
import { Badge, type BadgeTone } from "@/components/ui/badge";
import { SectionHead } from "@/components/ui/field";
import { HelpLabel } from "@/components/ui/help-text";
import { ChevronRight, Laptop, Plus } from "@/components/icons/actions/action-icons";

import { isTauri } from "@/lib/serverConfig";
import { EmptyState } from "@/components/ui/empty-state";
import { ItemList, OperationsItem } from "@/components/ui/item";
import { rebindHostBot, type Host, type HostStatus } from "@/api/hosts";
import type { FleetHost } from "@/api/fleet";
import { HostItem } from "@/features/bots/HostItem";
import { ConnectorManager } from "@/features/desktop/ConnectorManager";
import { TagPickerDialog } from "@/features/tags/TagPickerDialog";
import { TagList } from "@/features/tags/TagList";
import { useEntityTags } from "@/features/tags/useEntityTags";
import { hostDisplayName } from "@/lib/hostName";
import { Tag as TagIcon } from "@/components/icons/actions/action-icons";

function hostTone(status: HostStatus): BadgeTone {
  if (status === "active") return "success";
  if (status === "pending") return "warning";
  return "neutral";
}

export function FleetHosts({
  items,
  myHosts,
  refresh,
  onAddHost,
  onOpenHost,
}: {
  items: FleetHost[];
  myHosts: Host[];
  refresh: () => Promise<void>;
  onAddHost: () => void;
  onOpenHost: (hostId: string) => void;
}) {
  const [rebindingKey, setRebindingKey] = useState<string | null>(null);
  const [tagTargetUri, setTagTargetUri] = useState<string | null>(null);
  const hostTags = useEntityTags(myHosts.map((host) => host.uri));
  const ownedIds = new Set(myHosts.map((host) => host.host_id));
  const managedHosts = [...new Map(items.filter((item) => !ownedIds.has(item.host_id))
    .map((item) => [item.host_id, item])).values()];

  async function handleActivateBinding(hostId: string, botId: string) {
    const key = `${hostId}:${botId}`;
    setRebindingKey(key);
    try {
      await rebindHostBot(hostId, { bot_id: botId });
      await refresh();
    } finally {
      setRebindingKey(null);
    }
  }

  return (
    <div className="space-y-7">
      {myHosts.length > 0 && (
        <div className="space-y-3">
          <SectionHead>
            <HelpLabel help={<>Devices you own (<code>cheers:host/&lt;id&gt;</code>) and the bots currently bound to each machine.</>}>
              My hosts
            </HelpLabel>
          </SectionHead>
          <ItemList presentationLevel="max" controlSize="regular">
            {myHosts.map((host) => {
              const deviceName = hostDisplayName(host.device_name, host.host_id, host.status === "pending");
              const activeBindings = host.bindings.filter((b) => b.status === "active").length;
              return (
                <OperationsItem
                  key={host.host_id}
                  onDoubleClick={(event) => {
                    if ((event.target as Element).closest("button, a, [data-item-actions]")) return;
                    onOpenHost(host.host_id);
                  }}
                  leading={<Laptop className="size-4 text-content-muted" aria-hidden="true" />}
                  title={deviceName}
                  subtitle={`${host.uri} · ${host.bindings.length} bound (${activeBindings} active)`}
                  metadata={
                    <div className="flex flex-wrap items-center gap-2">
                      <Badge tone={host.revoked_at ? "neutral" : hostTone(host.status)} indicator>
                        {host.revoked_at ? "Revoked" : host.status === "pending" ? "Waiting for pairing" : host.status === "active" ? "Active" : "Disabled"}
                      </Badge>
                      <TagList tags={hostTags[host.uri] ?? []} maxVisible={3} />
                    </div>
                  }
                  actions={<div className="flex items-center gap-1">
                    <IconButton label={`Open ${deviceName}`} controlSize="compact" onClick={() => onOpenHost(host.host_id)}>
                      <ChevronRight className="size-4 text-content-muted" aria-hidden="true" />
                    </IconButton>
                    <IconButton
                      label="Manage tags"
                      controlSize="compact"
                      onClick={() => setTagTargetUri(host.uri)}
                    >
                      <TagIcon className="size-4 text-content-muted" aria-hidden="true" />
                    </IconButton>
                  </div>}
                  preview={
                    host.bindings.length > 0 ? (
                      <div className="flex flex-wrap items-center gap-2">
                        {host.bindings.map((binding) => {
                          const label = binding.display_name || binding.username;
                          const isBusy = rebindingKey === `${host.host_id}:${binding.bot_id}`;
                          if (binding.status === "standby" && host.status === "active") {
                            return (
                              <Button
                                key={binding.binding_id}
                                action="activate"
                                variant="secondary"
                                controlSize="compact"
                                disabled={isBusy}
                                label={isBusy ? `Activating ${label}...` : `Use ${label}`}
                                onClick={() => void handleActivateBinding(host.host_id, binding.bot_id)}
                              />
                            );
                          }
                          return (
                            <Badge
                              key={binding.binding_id}
                              tone={host.status === "pending" ? "warning" : binding.status === "active" ? "success" : "neutral"}
                              indicator
                            >
                              {label} · {host.status === "pending" ? "Waiting for pairing" : binding.status === "active" ? "Active" : binding.status === "disabled" ? "Disabled" : "Standby"}
                            </Badge>
                          );
                        })}
                      </div>
                    ) : <div className="flex items-center"><Badge tone="neutral">{host.revoked_at ? "Connections revoked" : "No bot bound"}</Badge></div>
                  }
                />
              );
            })}
          </ItemList>
        </div>
      )}
      {myHosts.length === 0 && managedHosts.length === 0 ? (
        <EmptyState
          icon={Laptop}
          title="No hosts yet"
          hint="Choose a bot and connect the device that will run it."
          action={<Button action="add" content="iconText" variant="secondary" label="Add host" onClick={onAddHost}><Plus aria-hidden="true" /></Button>}
        />
      ) : managedHosts.length > 0 && (
        <div className="space-y-3">
        <SectionHead>Managed hosts</SectionHead>
        <ItemList presentationLevel="medium" controlSize="regular">
          {managedHosts.map((item) => <HostItem key={`${item.host_id}:${item.bot_id}`} item={item} />)}
        </ItemList>
        </div>
      )}
      {isTauri() && (
        <div className="space-y-3">
          <SectionHead><HelpLabel help={<>Local connector processes, logs, workspaces, and runtime health.</>}>This Mac</HelpLabel></SectionHead>
          <ConnectorManager />
        </div>
      )}
      {tagTargetUri && (
        <TagPickerDialog
          targetUri={tagTargetUri}
          title="Tag host"
          onClose={() => setTagTargetUri(null)}
        />
      )}
    </div>
  );
}
