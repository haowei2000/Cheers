import { BotHostBindingStatus } from "@/api/hosts";
import { renderToStaticMarkup } from "react-dom/server";
import { MemoryRouter } from "react-router-dom";
import { describe, expect, it } from "vitest";
import {
  HostItem,
  HostDetailPanel,
  headerRefreshLabel,
  hostIndicator,
  mcpDeliveryLabel,
  type HostItemData,
} from "./HostItem";

const host: HostItemData = {
  bot_id: "bot-1",
  bot_name: "OpenCode",
  host_id: "host-1",
  device_name: "My Mac",
  agent_type: "opencode",
  credential_prefix: "agbi_privateprefix",
  created_at: "2026-09-06T10:00:00Z",
  status: BotHostBindingStatus.Active,
  online: false,
  mcp_connection_state: "unconfigured",
};

describe("HostItem", () => {
  it("offers one accessible detail action and moves diagnostic text out of the row", () => {
    const html = renderToStaticMarkup(
      <MemoryRouter><HostItem item={host} /></MemoryRouter>,
    );
    expect(html.match(/<button\b/g)).toHaveLength(1);
    expect(html).toContain("View host My Mac for OpenCode");
    expect(html).toContain("Offline");
    expect(html).not.toContain(host.credential_prefix);
    expect(html).not.toContain(host.created_at);
    expect(html).not.toContain("Last seen");
  });
  it("retains an actionable sign-in warning even in the compact row", () => {
    const html = renderToStaticMarkup(
      <MemoryRouter><HostItem item={{ ...host, mcp_connection_state: "refresh_failed" }} /></MemoryRouter>,
    );
    expect(html).toContain('aria-label="Sign-in expired"');
    expect(html.match(/<button\b/g)).toHaveLength(1);
  });
  it("does not mistake a revoked or disabled device for a usable online host", () => {
    expect(
      hostIndicator({ ...host, online: true, revoked_at: host.created_at })
        .label,
    ).toBe("Revoked");
    expect(
      hostIndicator({ ...host, online: true, status: BotHostBindingStatus.Disabled }).label,
    ).toBe("Binding disabled");
    expect(hostIndicator({ ...host, online: true }).label).toBe("Online");
    expect(hostIndicator({ ...host, status: BotHostBindingStatus.Standby }).label).toBe("Standby");
  });
  it("names the MCP delivery mode and the token-refresh verdict", () => {
    expect(mcpDeliveryLabel(null)).toBe("Not reported");
    expect(
      mcpDeliveryLabel({ modes: ["direct", "gateway"], mode: "gateway", reason: "" }),
    ).toBe("Loopback gateway (the connector holds the token)");
    expect(headerRefreshLabel({ mcp_header_refresh: null })).toBe("Not tested yet");
    const verdict = headerRefreshLabel({
      mcp_header_refresh: false,
      mcp_header_refresh_agent: "codex-acp@2.2.2",
      mcp_header_refresh_at: "2026-11-01T10:00:00Z",
    });
    expect(verdict).toMatch(/^Keeps old tokens · codex-acp@2\.2\.2 · /);
  });

  it("shows only known facts while a binding is disabled", () => {
    const html = renderToStaticMarkup(<MemoryRouter><HostDetailPanel
      item={{ ...host, status: BotHostBindingStatus.Disabled, device_name: "Unnamed terminal", credential_prefix: "" }}
      view="connection" onChanged={() => undefined} /></MemoryRouter>);
    expect(html).toContain("Activate this binding to reconnect the bot.");
    expect(html).not.toContain("Key prefix");
    expect(html).not.toContain("Key rotated");
    expect(html).not.toContain("Agent sign-in");
    expect(html).toContain("Host ID");
    expect(html).toContain("Bot ID");
  });
});
