import { Button } from "@/components/ui/button";
import { SectionHead } from "@/components/ui/field";
import { HelpLabel } from "@/components/ui/help-text";
import { Laptop, Plus } from "@/components/icons/actions/action-icons";

import { isTauri } from "@/lib/serverConfig";
import { EmptyState } from "@/components/ui/empty-state";
import { ItemList } from "@/components/ui/item";
import type { FleetHost } from "@/api/fleet";
import { HostItem } from "@/features/bots/HostItem";
import { ConnectorManager } from "@/features/desktop/ConnectorManager";

export function FleetHosts({
  items,
  refresh,
  onAddHost,
}: {
  items: FleetHost[];
  refresh: () => Promise<void>;
  onAddHost: () => void;
}) {
  return (
    <div className="space-y-7">
      {items.length === 0 ? (
        <EmptyState
          icon={Laptop}
          title="No hosts yet"
          hint="Choose a bot and connect the device that will run it."
          action={<Button action="add" content="iconText" variant="secondary" label="Add host" onClick={onAddHost}><Plus aria-hidden="true" /></Button>}
        />
      ) : (
        <ItemList presentationLevel="medium" controlSize="regular">
          {items.map((item) => <HostItem key={item.host_id} item={item} onChanged={refresh} />)}
        </ItemList>
      )}
      {isTauri() && (
        <div className="space-y-3">
          <SectionHead><HelpLabel help={<>Local connector processes, logs, workspaces, and runtime health.</>}>This Mac</HelpLabel></SectionHead>
          <ConnectorManager />
        </div>
      )}
    </div>
  );
}
