import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import { MarkdownRenderer } from "./MarkdownRenderer";

describe("MarkdownRenderer mentions", () => {
  it("renders verified user and bot mentions as styled spans while skipping code and unknown @tokens", () => {
    const html = renderToStaticMarkup(
      <MarkdownRenderer
        content="Hi @Alice and @Ada Bot, skip @unknown, `@Alice`, and a@Alice.com."
        mentions={[
          { member_id: "u-1", member_type: "user", username: "alice", display_name: "Alice" },
          { member_id: "b-1", member_type: "bot", username: "ada", display_name: "Ada Bot" },
        ]}
        resolveMentionAvatar={(id) => (id === "u-1" ? "https://example.test/alice.png" : undefined)}
        onMentionClick={() => {}}
      />,
    );

    expect(html).toContain('role="button"');
    expect(html).toContain('data-mention-uri="cheers:user/u-1"');
    expect(html).toContain('data-mention-type="user"');
    expect(html).toContain('src="https://example.test/alice.png"');
    expect(html).toContain('data-mention-uri="cheers:bot/b-1"');
    expect(html).toContain('data-mention-type="bot"');
    expect(html).toContain(">@Alice</span>");
    expect(html).toContain(">@Ada Bot</span>");
    expect(html).toContain("@unknown");
    expect(html).not.toContain(">@unknown</span>");
    expect(html).toContain(">@Alice</code>");
  });
});
