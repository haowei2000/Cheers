import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import { BotPermission, PermissionEffect, type BotMcpPolicy } from "@/api/bots";
import { BotPermissionFields } from "./BotMcpPolicySection";

const policy: BotMcpPolicy = {
  bot_id: "bot-a",
  defaults: {
    [BotPermission.ChannelRead]: PermissionEffect.Allow,
    [BotPermission.ChannelWrite]: PermissionEffect.Allow,
    [BotPermission.MessagesWrite]: PermissionEffect.Allow,
    [BotPermission.FilesRead]: PermissionEffect.Allow,
    [BotPermission.FilesWrite]: PermissionEffect.Allow,
    [BotPermission.FilesDelete]: PermissionEffect.Ask,
    [BotPermission.WorkspaceRead]: PermissionEffect.Allow,
    [BotPermission.MembershipWrite]: PermissionEffect.Allow,
    [BotPermission.ProfileWrite]: PermissionEffect.Allow,
  },
  permissions: { [BotPermission.FilesWrite]: PermissionEffect.Deny },
  approvable: [BotPermission.FilesWrite, BotPermission.FilesDelete, BotPermission.MessagesWrite],
};

describe("BotPermissionFields", () => {
  it("shows effective values and mandatory limits without an opt-out", () => {
    const html = renderToStaticMarkup(<BotPermissionFields policy={policy} busy={false} onChange={() => {}} />);
    expect(html).toContain("Both the bot and the requester need access");
    expect(html).toContain("Ask every time");
    expect(html).toContain(">Deny<");
    expect(html).toContain(">Allow<");
    expect(html).not.toContain('role="switch"');
  });

  it("locks all policy fields while the server saves a change", () => {
    const html = renderToStaticMarkup(<BotPermissionFields policy={policy} busy onChange={() => {}} />);
    expect(html).toContain("Saving…");
    expect(html.match(/<button[^>]*disabled/g)).toHaveLength(Object.keys(policy.defaults).length);
  });
});
