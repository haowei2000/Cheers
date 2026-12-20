import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it, vi } from "vitest";
import { ArrowRight, Reply } from "@/components/icons/actions/action-icons";
import { Avatar } from "./avatar";
import { ActionTargetChip } from "./action-target-chip";

describe("ActionTargetChip", () => {
  it("renders an action icon, target avatar, label, and remove action", () => {
    const html = renderToStaticMarkup(
      <ActionTargetChip
        icon={Reply}
        actionLabel="Replying to Alice"
        targetLeading={<Avatar name="Alice" id="u-1" size="small" />}
        tone="info"
        onRemove={vi.fn()}
        removeLabel="Cancel reply"
      >
        Alice
      </ActionTargetChip>,
    );

    expect(html).toContain("data-action-target-chip");
    expect(html).toContain('data-tone="info"');
    expect(html).toContain('aria-label="Replying to Alice"');
    expect(html).toContain('aria-label="Cancel reply"');
    expect(html).toContain("Alice");
  });

  it("supports interactive click mode with keyboard button role", () => {
    const html = renderToStaticMarkup(
      <ActionTargetChip
        icon={ArrowRight}
        actionLabel="Delegate to Ada"
        tone="mention"
        onClick={vi.fn()}
      >
        Ada
      </ActionTargetChip>,
    );

    expect(html).toContain('role="button"');
    expect(html).toContain('aria-label="Delegate to Ada"');
    expect(html).toContain('data-tone="mention"');
  });
});
