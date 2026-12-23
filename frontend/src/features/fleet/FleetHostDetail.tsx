import { useLocation, useNavigate } from "react-router-dom";
import { Laptop } from "@/components/icons/actions/action-icons";
import { EmptyState } from "@/components/ui/empty-state";
import { ItemList, NavigationItem, OperationsItem } from "@/components/ui/item";
import { SettingsSection } from "@/components/ui/settings-card";
import type { FleetHost } from "@/api/fleet";
import type { Host } from "@/api/hosts";
import { HostDetailPanel } from "@/features/bots/HostItem";

export function FleetHostDetail({ host, binding, bindings, onChanged }: {
  host?: Host;
  binding?: FleetHost;
  bindings: FleetHost[];
  onChanged: () => void | Promise<void>;
}) {
  const navigate = useNavigate();
  const location = useLocation();

  return <div className="space-y-6">
    {host && <SettingsSection title="Device" icon={Laptop}>
      <ItemList presentationLevel="medium" controlSize="regular">
        <OperationsItem title="Name" status={host.device_name} />
        <OperationsItem title="Status" status={host.status} />
        <OperationsItem title="Allowed roots" status={host.allowed_roots.length} />
        <OperationsItem title="Registered" status={new Date(host.created_at).toLocaleString()} />
      </ItemList>
    </SettingsSection>}

    {bindings.length > 1 && <SettingsSection title="Bot bindings">
      <ItemList presentationLevel="medium" controlSize="regular">
        {bindings.map((item) => <NavigationItem key={item.bot_id} title={item.bot_name}
          subtitle={item.agent_type} status={item.status} selected={item.bot_id === binding?.bot_id}
          onClick={() => navigate(`/fleet/hosts/${item.host_id}/${item.bot_id}`, { state: location.state })} />)}
      </ItemList>
    </SettingsSection>}

    {binding ? <HostDetailPanel key={binding.bot_id} item={binding} onChanged={onChanged} />
      : <EmptyState icon={Laptop} title="No bot bound" hint="Connect a bot to this device to see its runtime details." />}
  </div>;
}
