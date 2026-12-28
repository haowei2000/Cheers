import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import { ControlSizeProvider } from "@/components/ui/control-size";
import { encodeTextSubmission } from "@/api/messageSubmissionContract";
import { ChannelRecovery } from "@/lib/submissions/channelRecovery";
import { SubmissionRecoveryPanel } from "./SubmissionRecoveryPanel";

const id = "019b659f-bc00-7000-8000-000000000001";
describe("send recovery control inheritance", () => {
  it.each(["compact", "regular", "comfortable"] as const)("inherits %s controls while retaining the critical status", (size) => {
    const recovery = { busy: false, active: false, blocked: true, controller: new ChannelRecovery("channel"), pending: {
      version: 1 as const, id, scope: { server: "https://example.test/api/v1/", account: "viewer", channel: "channel" }, request: encodeTextSubmission(id, "Hello"), draft: "Hello",
    } };
    const html = renderToStaticMarkup(<ControlSizeProvider size={size}><SubmissionRecoveryPanel recovery={recovery} /></ControlSizeProvider>);
    expect(html).toContain(`data-control-size="${size}"`);
    expect(html).toContain('role="status"'); expect(html).toContain("Send not confirmed");
    expect(html).toContain('aria-label="Check the original send"');
  });
});
