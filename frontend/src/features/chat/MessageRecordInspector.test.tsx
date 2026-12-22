import { createRef } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import type { Message } from "@/types";
import { MessageRecordInspector } from "./MessageRecordInspector";

const testMessage: Message = {
  msg_id: "msg-12345678",
  sender_id: "bot-1",
  sender_type: "bot",
  sender_name: "Cheers Bot",
  content: "Test message",
  created_at: "2026-09-17T15:00:00Z",
};

describe("MessageRecordInspector", () => {
  it("keeps the header with close button pinned while body is scrollable and draggable", () => {
    const triggerRef = createRef<HTMLElement>();
    const markup = renderToStaticMarkup(
      <MessageRecordInspector
        message={testMessage}
        channelId="ch-1"
        meta={{
          hasDetails: true,
          contextCount: 2,
          traceCount: 5,
          hasTrace: true,
          hasFailure: false,
        }}
        triggerRef={triggerRef}
        onClose={() => undefined}
      />,
    );

    // Shell is FloatPage -> FloatingPanel (flex flex-col overflow-hidden with close button)
    expect(markup).toContain("flex flex-col overflow-hidden");
    expect(markup).toContain('aria-label="Close panel"');
    expect(markup).toContain("Test message");
    expect(markup).toContain("Agent record");
    expect(markup).toContain("References");
  });

  it("displays message content as the core header and omits redundant top metadata", () => {
    const triggerRef = createRef<HTMLElement>();
    const markup = renderToStaticMarkup(
      <MessageRecordInspector
        message={testMessage}
        channelId="ch-1"
        meta={{
          hasDetails: true,
          contextCount: 0,
          traceCount: 3,
          hasTrace: true,
          hasFailure: true,
        }}
        triggerRef={triggerRef}
        onClose={() => undefined}
      />,
    );

    expect(markup).toContain("Test message");
    expect(markup).not.toContain("Message record ·");
    expect(markup).not.toContain("One or more agent steps failed.");
  });

  it("renders resize grip on desktop", () => {
    const triggerRef = createRef<HTMLElement>();
    const markup = renderToStaticMarkup(
      <MessageRecordInspector
        message={testMessage}
        channelId="ch-1"
        meta={{
          hasDetails: true,
          contextCount: 1,
          traceCount: 2,
          hasTrace: true,
          hasFailure: false,
        }}
        triggerRef={triggerRef}
        onClose={() => undefined}
      />,
    );

    expect(markup).toContain('data-resize-edge="left"');
    expect(markup).toContain('data-resize-edge="right"');
    expect(markup).toContain('data-resize-edge="bottom"');
    expect(markup).toContain("cursor-ew-resize");
  });
});
