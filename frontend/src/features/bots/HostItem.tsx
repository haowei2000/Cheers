import { useEffect, useState } from "react";
import { useLocation, useNavigate } from "react-router-dom";
import {
  AlertTriangle,
  Ban,
  Check,
  ChevronRight,
  Clock3,
  Laptop,
  PauseCircle,
  Wifi,
  WifiOff,
} from "@/components/icons/actions/action-icons";
import {
  listConnectorHosts,
  type ConnectorHost,
  type McpDeliveryReport,
} from "@/api/bots";
import { Avatar } from "@/components/ui/avatar";
import { ActionButton } from "@/components/icons/actions/action-button";
import { Badge } from "@/components/ui/badge";
import { Banner } from "@/components/ui/banner";
import { Disclosure } from "@/components/ui/disclosure";
import { ItemList, OperationsItem } from "@/components/ui/item";
import { SettingsCard, SettingsCardSection } from "@/components/ui/settings-card";
import { Tip } from "@/components/ui/tip";
import { cn } from "@/lib/cn";
import { messageOf, notify } from "@/lib/notify";
import {
  HostActions,
  hostStatusLabel,
  mcpStateLabel,
  mcpStateTone,
  type HostLifecycleItem,
} from "./hostLifecycle";
import { McpCheckSection } from "./McpCheckSection";

export type HostItemData = HostLifecycleItem & {
  agent_type: string;
  credential_prefix: string;
  created_at: string;
  connector_version?: string | null;
  last_seen_at?: string | null;
  connected_at?: string | null;
  mcp_connection_state: string;
  mcp_state_updated_at?: string | null;
  mcp_connected_at?: string | null;
  mcp_last_seen_at?: string | null;
  bot_name?: string;
};

export function hostIndicator(item: HostLifecycleItem) {
  if (item.revoked_at)
    return { label: "Revoked", Icon: Ban, tone: "text-content-muted" };
  if (item.status === "pending")
    return { label: "Pairing", Icon: Clock3, tone: "text-warning-400" };
  if (item.online)
    return { label: "Online", Icon: Wifi, tone: "text-success-400" };
  if (item.status === "standby")
    return { label: "Standby", Icon: PauseCircle, tone: "text-content-muted" };
  return { label: "Offline", Icon: WifiOff, tone: "text-content-muted" };
}

/** One navigation action per row. Lifecycle controls belong to the detail view,
 * so the entire host remains a keyboard-accessible button without nested buttons. */
export function HostItem({
  item,
  onOpen,
}: {
  item: HostItemData;
  onOpen?: (item: HostItemData) => void;
}) {
  const navigate = useNavigate();
  const location = useLocation();
  const { Icon, label, tone } = hostIndicator(item);
  const needsSignIn =
    !item.revoked_at && mcpStateTone(item.mcp_connection_state) === "warning";
  return (
    <OperationsItem
        title={item.device_name}
        aria-label={`View host ${item.device_name}${item.bot_name ? ` for ${item.bot_name}` : ""}. ${hostStatusLabel(item)}${needsSignIn ? `. ${mcpStateLabel(item.mcp_connection_state)}` : ""}`}
        leading={
          <Tip
            content={`${item.bot_name ?? item.agent_type} · ${item.agent_type}`}
          >
            <span className="inline-flex items-center gap-2">
              <Laptop
                className="h-4 w-4 text-content-muted"
                aria-hidden="true"
              />
              <Avatar
                name={item.bot_name ?? item.agent_type}
                id={item.bot_id}
                size="small"
              />
            </span>
          </Tip>
        }
        criticalStatus={
          <span className="inline-flex shrink-0 items-center gap-2">
            <Tip content={hostStatusLabel(item)}>
              <span
                className={cn(
                  "inline-flex items-center gap-1 text-compact",
                  tone,
                )}
              >
                <Icon className="h-4 w-4" aria-hidden="true" />
                <span>{label}</span>
              </span>
            </Tip>
            {needsSignIn && (
              <Tip content={mcpStateLabel(item.mcp_connection_state)}>
                <span
                  className="inline-flex text-warning-400"
                  role="img"
                  aria-label={mcpStateLabel(item.mcp_connection_state)}
                >
                  <AlertTriangle className="h-4 w-4" aria-hidden="true" />
                </span>
              </Tip>
            )}
          </span>
        }
        trailing={
          <ChevronRight
            className="h-4 w-4 text-content-muted"
            aria-hidden="true"
          />
        }
        onClick={() => onOpen ? onOpen(item) : navigate(`/fleet/hosts/${item.host_id}/${item.bot_id}`, { state: { from: location.pathname } })}
    />
  );
}

export function HostDetailPanel({
  item,
  view = "connection",
  onChanged,
}: {
  item: HostItemData;
  view?: "agent" | "connection";
  onChanged: () => void | Promise<void>;
}) {
  const [details, setDetails] = useState<ConnectorHost | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [loading, setLoading] = useState(true);
  const [revision, setRevision] = useState(0);
  const [copiedKey, setCopiedKey] = useState<"host" | "bot" | null>(null);
  useEffect(() => {
    let cancelled = false;
    setLoading(true);
    setError(null);
    void listConnectorHosts(item.bot_id)
      .then((hosts) => {
        if (cancelled) return;
        const found = hosts.find((host) => host.host_id === item.host_id);
        if (!found) {
          setError("This host is no longer registered. Refresh the host list.");
          return;
        }
        setDetails(found);
      })
      .catch((error) => {
        if (!cancelled) setError(messageOf(error));
      })
      .finally(() => {
        if (!cancelled) setLoading(false);
      });
    return () => {
      cancelled = true;
    };
  }, [item.bot_id, item.host_id, revision]);
  const host = { ...item, ...details };
  const statusBadgeTone =
    host.revoked_at
      ? "neutral"
      : host.status === "pending"
        ? "warning"
        : host.online
          ? "success"
          : "neutral";
  const mcpBadgeTone =
    mcpStateTone(host.mcp_connection_state) === "warning"
      ? "warning"
      : host.mcp_connection_state === "connected"
        ? "success"
        : "neutral";

  const copyValue = (key: "host" | "bot", label: string, value: string) => {
    void navigator.clipboard
      .writeText(value)
      .then(() => {
        setCopiedKey(key);
        window.setTimeout(() => setCopiedKey((curr) => (curr === key ? null : curr)), 1500);
        notify.success(`${label} copied`);
      })
      .catch(() => notify.error("Could not copy to clipboard"));
  };

  const agentLabel = details?.agent_profile?.display_name ?? host.agent_type;
  const tokenRefreshStatus = details?.mcp_header_refresh;
  const refresh = async () => {
    setRevision((value) => value + 1);
    try {
      await onChanged();
    } catch (error) {
      notify.error(messageOf(error));
    }
  };
  return (
    <SettingsCard
      title={view === "agent" ? "Agent" : "Cheers connection"}
      icon={Laptop}
      status={
        <div className="flex flex-wrap items-center gap-2">
          {item.bot_name && <span className="font-utility text-regular text-content-secondary">{item.bot_name}</span>}
          {view === "connection" && <>
          <Badge tone={statusBadgeTone} indicator>
            {hostStatusLabel(host)}
          </Badge>
          <Tip content={`Host ID: ${host.host_id}`}>
            <span className="inline-flex items-center gap-1 font-code text-compact text-content-muted">
              <span>{copiedKey === "host" ? "Copied Host" : `Host ${host.host_id.slice(0, 8)}`}</span>
              <ActionButton
                action="copy"
                context="resourceCard"
                controlSize="compact"
                accessibleLabel="Copy Host ID"
                onClick={() => copyValue("host", "Host ID", host.host_id)}
              />
            </span>
          </Tip>
          <Tip content={`Bot ID: ${host.bot_id}`}>
            <span className="inline-flex items-center gap-1 font-code text-compact text-content-muted">
              <span>{copiedKey === "bot" ? "Copied Bot" : `Bot ${host.bot_id.slice(0, 8)}`}</span>
              <ActionButton
                action="copy"
                context="resourceCard"
                controlSize="compact"
                accessibleLabel="Copy Bot ID"
                onClick={() => copyValue("bot", "Bot ID", host.bot_id)}
              />
            </span>
          </Tip>
          </>}
        </div>
      }
      actions={view === "connection" && !error && <HostActions item={host} presentation="primary" onChanged={refresh} />}
    >
      <div className="space-y-4">
        {error && <Banner severity="error">{error}</Banner>}

        {view === "agent" && <ItemList presentationLevel="medium" controlSize="regular">
          <OperationsItem title="Agent type" status={agentLabel} />
          <OperationsItem title="Connector version" status={host.connector_version ? `v${host.connector_version}` : "Unknown"} />
          <OperationsItem title="Token refresh" status={<Badge
            tone={tokenRefreshStatus === true ? "success" : tokenRefreshStatus === false ? "warning" : "neutral"}
            icon={tokenRefreshStatus === true ? Check : tokenRefreshStatus === false ? AlertTriangle : undefined}>
            {tokenRefreshStatus === true ? "Healthy" : tokenRefreshStatus === false ? "Keeps old tokens" : "Not tested"}
          </Badge>} />
          {details?.agent_profile?.verified_version_range && <OperationsItem title="Verified versions" status={details.agent_profile.verified_version_range} />}
          {details && <OperationsItem title="MCP delivery" status={mcpDeliveryLabel(details.mcp_delivery)} />}
        </ItemList>}

        {view === "connection" && <ItemList presentationLevel="medium" controlSize="regular">
          <OperationsItem title="Agent sign-in" status={<Badge tone={mcpBadgeTone} indicator>{mcpStateLabel(host.mcp_connection_state)}</Badge>} />
        </ItemList>}

        {view === "connection" && <SettingsCardSection title="Device & credentials">
          <ItemList presentationLevel="medium" controlSize="regular">
            {item.bot_name && <OperationsItem title="Bot" status={item.bot_name} />}
            <OperationsItem
              title="Key prefix"
              status={<span className="font-code">{host.credential_prefix}</span>}
            />
            <OperationsItem title="Registered" status={dateLabel(host.created_at)} />
            {details?.credential_rotated_at && (
              <OperationsItem
                title="Key rotated"
                status={dateLabel(details.credential_rotated_at)}
              />
            )}
            {host.revoked_at && (
              <OperationsItem title="Revoked" status={dateLabel(host.revoked_at)} />
            )}
          </ItemList>
        </SettingsCardSection>}

        {view === "connection" && <SettingsCardSection
          title="Connection"
          actions={
            <ActionButton
              action="refresh"
              context="windowChrome"
              accessibleLabel="Refresh connection status"
              controlSize="compact"
              loading={loading}
              disabled={loading}
              onClick={() => void refresh()}
            />
          }
        >
          <ItemList presentationLevel="medium" controlSize="regular">
            <OperationsItem title="Last seen" status={dateLabel(host.last_seen_at)} />
            {details && (
              <OperationsItem
                title="MCP delivery"
                subtitle={details.mcp_delivery?.reason}
                status={
                  <Badge tone={details.mcp_delivery ? "accent" : "neutral"}>
                    {mcpDeliveryLabel(details.mcp_delivery)}
                  </Badge>
                }
              />
            )}
            {details?.agent_profile?.verified_version_range && (
              <OperationsItem
                title="Verified versions"
                status={details.agent_profile.verified_version_range}
              />
            )}
          </ItemList>
          <div className="mt-3">
            <Disclosure label="Connection timestamps" controlSize="compact">
              <ItemList presentationLevel="medium" controlSize="compact">
                <OperationsItem
                  title="Last connected"
                  status={dateLabel(host.connected_at)}
                />
                <OperationsItem
                  title="Sign-in updated"
                  status={dateLabel(host.mcp_state_updated_at)}
                />
                <OperationsItem
                  title="Last sign-in"
                  status={dateLabel(host.mcp_connected_at)}
                />
                <OperationsItem
                  title="Last request"
                  status={dateLabel(host.mcp_last_seen_at)}
                />
              </ItemList>
            </Disclosure>
          </div>
          {!host.revoked_at &&
            host.mcp_connection_state !== "connected" &&
            details?.agent_profile?.login_hint && (
              <Banner severity="info" className="mt-3">
                <span className="whitespace-pre-wrap wrap-break-word">
                  {details.agent_profile.login_hint}
                </span>
              </Banner>
            )}
        </SettingsCardSection>}

        {view === "agent" && !host.revoked_at && (
          <SettingsCardSection title="MCP check">
            <McpCheckSection
              botId={host.bot_id}
              hostId={host.host_id}
              deviceName={host.device_name}
            />
          </SettingsCardSection>
        )}
      </div>
    </SettingsCard>
  );
}

const MCP_DELIVERY_LABELS: Record<McpDeliveryReport["mode"], string> = {
  direct: "Direct (the Agent holds the token)",
  gateway: "Loopback gateway (the connector holds the token)",
  acp: "Over ACP (the connector answers MCP)",
};

/** The mode the connector last reported in `ready`; older connectors report none. */
export function mcpDeliveryLabel(delivery?: McpDeliveryReport | null) {
  return delivery ? MCP_DELIVERY_LABELS[delivery.mode] : "Not reported";
}

/** Whether this Agent build picks up a renewed token, as the Gateway observed it. */
export function headerRefreshLabel(
  host: Pick<
    ConnectorHost,
    "mcp_header_refresh" | "mcp_header_refresh_agent" | "mcp_header_refresh_at"
  >,
) {
  if (host.mcp_header_refresh == null) return "Not tested yet";
  const verdict = host.mcp_header_refresh
    ? "Picks up renewed tokens"
    : "Keeps old tokens";
  return [
    verdict,
    host.mcp_header_refresh_agent,
    host.mcp_header_refresh_at && dateLabel(host.mcp_header_refresh_at),
  ]
    .filter(Boolean)
    .join(" · ");
}

function dateLabel(value?: string | null) {
  return value ? new Date(value).toLocaleString() : "Never";
}
