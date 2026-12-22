import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it, vi } from "vitest";
import { ComposerMentionPicker } from "./ComposerOverlays";

describe("ComposerMentionPicker", () => {
  it("renders a roster avatar for a member candidate", () => {
    const markup = renderToStaticMarkup(
      <ComposerMentionPicker
        candidates={[{
          id: "user-1",
          type: "user",
          label: "Alice",
          avatarUrl: "https://example.test/alice.png",
        }]}
        activeIndex={0}
        onSelect={vi.fn()}
      />,
    );

    expect(markup).toContain('src="https://example.test/alice.png"');
    expect(markup).toContain('alt="Alice"');
  });

  it("omits the leading @ for group mention descriptions", () => {
    const markup = renderToStaticMarkup(
      <ComposerMentionPicker
        candidates={[{
          id: "all",
          type: "group",
          label: "all",
          sublabel: "Everyone in the channel",
        }]}
        activeIndex={0}
        onSelect={vi.fn()}
      />,
    );

    expect(markup).toContain("Everyone in the channel");
    expect(markup).not.toContain("@Everyone in the channel");
    expect(markup).toContain('data-mention-active="true"');
  });
});
