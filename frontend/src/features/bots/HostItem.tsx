import { BotHostBindingStatus, HostLifecycle } from "@/api/hosts";
import { useEffect, useState } from "react";
import { useLocation, useNavigate } from "react-router-dom";
import {
  AlertTriangle,
  Ban,
  Check,
  ChevronRight,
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
import { DateTimeText, formatDateTime } from "@/components/ui/date-time-text";
import { Banner } from "@/components/ui/banner";
import { MetaRow } from "@/components/ui/field";
import { OperationsItem } from "@/components/ui/item";
import { SettingsCard, SettingsCardSection } from "@/components/ui/settings-card";
import { Tip } from "@/components/ui/tip";
import { cn } from "@/lib/cn";
import { messageOf, notify } from "@/lib/notify";
import { hostDisplayName } from "@/lib/hostName";
import { AgentGlyph, agentIconFor } from "@/components/icons/brands";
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
  if (item.revoked_at || item.lifecycle === HostLifecycle.Revoked)
    return { label: "Revoked", Icon: Ban, tone: "text-content-muted" };
  if (item.lifecycle === HostLifecycle.Disabled || item.status === BotHostBindingStatus.Disabled)
    return { label: hostStatusLabel(item), Icon: PauseCircle, tone: "text-warning-400" };
  if (item.online)
    return { label: "Online", Icon: Wifi, tone: "text-success-400" };
  if (item.status === BotHostBindingStatus.Standby)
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
  const deviceName = hostDisplayName(item.device_name, item.host_id);
  const needsSignIn =
    !item.revoked_at && mcpStateTone(item.mcp_connection_state) === "warning";
  return (
    <OperationsItem
        title={deviceName}
        aria-label={`View host ${deviceName}${item.bot_name ? ` for ${item.bot_name}` : ""}. ${hostStatusLabel(item)}${needsSignIn ? `. ${mcpStateLabel(item.mcp_connection_state)}` : ""}`}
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
  onOpenBotSettings,
}: {
  item: HostItemData;
  view?: "agent" | "connection";
  onChanged: () => void | Promise<void>;
  onOpenBotSettings?: () => void;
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
  const disabled = host.lifecycle === HostLifecycle.Disabled || host.status === BotHostBindingStatus.Disabled;
  const deviceName = hostDisplayName(host.device_name, host.host_id);
  const statusBadgeTone =
    host.revoked_at
      ? "neutral"
      : disabled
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
  const agentBrand = agentIconFor(agentLabel);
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
      title={view === "agent" ? (
        <span className="inline-flex min-w-0 items-center gap-2">
          {agentBrand && (
            <span
              data-design-system-exempt="identity"
              className="inline-flex size-5 shrink-0 items-center justify-center rounded-full"
              style={{ backgroundColor: agentBrand.bg, color: agentBrand.fg }}
              title={agentBrand.title}
            >
              <AgentGlyph icon={agentBrand} className="size-3" />
            </span>
          )}
          <span className="truncate">{item.bot_name ?? agentLabel}</span>
        </span>
      ) : "Cheers connection"}
      icon={view === "connection" ? Laptop : undefined}
      status={
        <div className="flex flex-wrap items-center gap-2">
          {view === "connection" && <Badge tone={statusBadgeTone} indicator>{hostStatusLabel(host)}</Badge>}
        </div>
      }
      actions={view === "connection" && !error && <HostActions item={{ ...host, device_name: deviceName }} presentation="primary" onChanged={refresh} />}
    >
      <div className="space-y-4">
        {error && <Banner severity="error">{error}</Banner>}

        {view === "agent" && <div className="space-y-3">
          <MetaRow label="Agent type">
            <span className="inline-flex min-w-0 items-center gap-2 font-medium">
              {agentBrand && (
                <span
                  data-design-system-exempt="identity"
                  className="inline-flex size-5 shrink-0 items-center justify-center rounded-full"
                  style={{ backgroundColor: agentBrand.bg, color: agentBrand.fg }}
                  title={agentBrand.title}
                >
                  <AgentGlyph icon={agentBrand} className="size-3" />
                </span>
              )}
              <span className="truncate">{agentBrand?.title ?? agentLabel}</span>
            </span>
          </MetaRow>
          {details?.agent_profile?.verified_version_range && <MetaRow label="Verified versions">{details.agent_profile.verified_version_range}</MetaRow>}
          {onOpenBotSettings && <SettingsCardSection
            title="Bot settings"
            description="Permissions and session configuration"
            actions={<ActionButton
              action="open"
              context="settings"
              wideLabel="Open settings"
              accessibleLabel="Open bot settings"
              onClick={onOpenBotSettings}
            />}
          />}
        </div>}

        {view === "connection" && !disabled && <div className="space-y-3">
          <MetaRow label="Agent sign-in"><Badge tone={mcpBadgeTone} indicator>{mcpStateLabel(host.mcp_connection_state)}</Badge></MetaRow>
          {tokenRefreshStatus != null && <MetaRow label="Token refresh"><Badge
            tone={tokenRefreshStatus ? "success" : "warning"}
            icon={tokenRefreshStatus ? Check : AlertTriangle}>
            {tokenRefreshStatus ? "Healthy" : "Keeps old tokens"}
          </Badge></MetaRow>}
          {details?.mcp_delivery && <MetaRow label="MCP delivery"><Tip content={mcpDeliveryLabel(details.mcp_delivery)}><Badge tone="info">
            {details.mcp_delivery.mode === "acp" ? "Via ACP" : details.mcp_delivery.mode === "gateway" ? "Gateway" : "Direct"}
          </Badge></Tip></MetaRow>}
        </div>}
        {view === "connection" && disabled && <Banner severity="info">{host.lifecycle === HostLifecycle.Disabled ? "Enable the device to reconnect its bots." : "Activate this binding to reconnect the bot."}</Banner>}

        {view === "connection" && <SettingsCardSection title="Device & credentials">
          <div className="space-y-3">
            {item.bot_name && <MetaRow label="Bot">{item.bot_name}</MetaRow>}
            {host.credential_prefix && <MetaRow label="Key prefix"><span className="font-code">{host.credential_prefix}</span></MetaRow>}
            <MetaRow label="Registered">{dateLabel(host.created_at)}</MetaRow>
            {host.credential_prefix && details?.credential_rotated_at && (
              <MetaRow label="Credential updated">{dateLabel(details.credential_rotated_at)}</MetaRow>
            )}
            {host.revoked_at && (
              <MetaRow label="Revoked">{dateLabel(host.revoked_at)}</MetaRow>
            )}
            {(["host", "bot"] as const).map((key) => {
              const value = key === "host" ? host.host_id : host.bot_id;
              const label = key === "host" ? "Host ID" : "Bot ID";
              return <MetaRow key={key} label={label}>
                <Tip content={value}><span className="font-code">{value.slice(0, 8)}</span></Tip>
                <ActionButton action="copy" context="resourceCard" controlSize="compact"
                  accessibleLabel={copiedKey === key ? `${label} copied` : `Copy ${label}`}
                  onClick={() => copyValue(key, label, value)} />
              </MetaRow>;
            })}
          </div>
        </SettingsCardSection>}

        {view === "connection" && !disabled && <SettingsCardSection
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
          <div className="space-y-3">
            <MetaRow label="Last seen">{dateLabel(host.last_seen_at)}</MetaRow>
            {host.connected_at && <MetaRow label="Last connected">{dateLabel(host.connected_at)}</MetaRow>}
            {host.mcp_state_updated_at && <MetaRow label="Sign-in updated">{dateLabel(host.mcp_state_updated_at)}</MetaRow>}
            {host.mcp_connected_at && <MetaRow label="Last sign-in">{dateLabel(host.mcp_connected_at)}</MetaRow>}
            {host.mcp_last_seen_at && <MetaRow label="Last request">{dateLabel(host.mcp_last_seen_at)}</MetaRow>}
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

        {view === "connection" && !disabled && !host.revoked_at && (
            <McpCheckSection
              botId={host.bot_id}
              hostId={host.host_id}
              deviceName={deviceName}
            />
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
    host.mcp_header_refresh_at && formatDateTime(host.mcp_header_refresh_at),
  ]
    .filter(Boolean)
    .join(" · ");
}

function dateLabel(value?: string | null) {
  return value ? <DateTimeText value={value} /> : "Not recorded";
}
