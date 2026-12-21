import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import { Layers } from "@/components/icons/actions/action-icons";
import { TopologyCanvas } from "./topology-canvas";

describe("TopologyCanvas", () => {
  it("renders the React Flow canvas shell and toolbar controls", () => {
    const html = renderToStaticMarkup(
      <TopologyCanvas
        nodes={[
          { id: "n1", label: "Auth Spec", tone: "accent", icon: Layers },
          { id: "n2", label: "Gateway API", tone: "success", icon: Layers },
        ]}
        edges={[{ id: "e1", sourceId: "n1", targetId: "n2" }]}
      />,
    );
    expect(html).toContain('data-testid="rf__wrapper"');
    expect(html).toContain("react-flow__nodes");
    expect(html).toContain("react-flow__edges");
    expect(html).toContain('aria-label="Zoom out"');
    expect(html).toContain('aria-label="Zoom in"');
    expect(html).toContain('aria-label="Fit view"');
  });

  it("renders the empty state when no nodes are supplied", () => {
    const html = renderToStaticMarkup(
      <TopologyCanvas
        nodes={[]}
        edges={[]}
        emptyTitle="No stacks yet"
        emptyHint="Create one to begin."
      />,
    );
    expect(html).toContain("No stacks yet");
    expect(html).toContain('data-managed-tooltip="true"');
  });
});
