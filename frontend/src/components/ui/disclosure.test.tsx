import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import { Disclosure } from "./disclosure";

describe("Disclosure", () => {
  it("links ControlTrigger aria-expanded and aria-controls to its panel", () => {
    const closedHtml = renderToStaticMarkup(
      <Disclosure label="Advanced options">
        <div>Inner fields</div>
      </Disclosure>,
    );
    expect(closedHtml).toContain('aria-expanded="false"');
    const controls = /aria-controls="([^"]+)"/.exec(closedHtml)?.[1];
    expect(controls).toBeTruthy();
    expect(closedHtml).toContain(`id="${controls}"`);
    expect(closedHtml).toContain("hidden");

    const openHtml = renderToStaticMarkup(
      <Disclosure label="Advanced options" defaultOpen>
        <div>Inner fields</div>
      </Disclosure>,
    );
    expect(openHtml).toContain('aria-expanded="true"');
    expect(openHtml).not.toContain('hidden=""');
  });
});
