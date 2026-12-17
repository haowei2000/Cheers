import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import { Layers } from "@/components/icons/actions/action-icons";
import { TopologyCanvas } from "./topology-canvas";

describe("TopologyCanvas", () => {
  it("renders single-line badge nodes with icons and SVG edges", () => {
    const html = renderToStaticMarkup(
      <TopologyCanvas
        nodes={[
          { id: "n1", label: "Auth Spec", tone: "accent", icon: Layers },
          { id: "n2", label: "Gateway API", tone: "success", icon: Layers },
        ]}
        edges={[{ id: "e1", sourceId: "n1", targetId: "n2" }]}
      />,
    );
    expect(html).toContain("Auth Spec");
    expect(html).toContain("Gateway API");
    expect(html).toContain("lucide-layers");
    expect(html).toContain("Topology connections");
  });
});
