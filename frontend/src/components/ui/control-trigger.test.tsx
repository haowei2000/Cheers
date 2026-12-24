import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import { ControlTrigger } from "./control-trigger";

describe("ControlTrigger", () => {
  it("keeps transparent resting surface by default for toolbars and tabs", () => {
    const html = renderToStaticMarkup(<ControlTrigger>Filter</ControlTrigger>);
    expect(html).toContain('data-surface="transparent"');
    expect(html).toContain("bg-transparent");
    expect(html).not.toContain("bg-control/40");
  });

  it("applies a subtle resting surface for standalone interactive rows and pills", () => {
    const html = renderToStaticMarkup(
      <ControlTrigger surface="subtle" controlWidth="content">
        Details
      </ControlTrigger>,
    );
    expect(html).toContain('data-surface="subtle"');
    expect(html).toContain("bg-control/40");
    expect(html).not.toContain("bg-transparent");
  });

  it("lets selected state override the resting surface", () => {
    const html = renderToStaticMarkup(
      <ControlTrigger surface="subtle" selected>
        Active
      </ControlTrigger>,
    );
    expect(html).toContain('data-selected="true"');
    expect(html).not.toContain("bg-control/40");
  });
});
