import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import { DropdownIndicator } from "./dropdown-indicator";

describe("DropdownIndicator", () => {
  it("uses registered content sizes and exposes expanded visual state", () => {
    expect(renderToStaticMarkup(<DropdownIndicator contentSize="small" />)).toContain("h-3.5");
    const expanded = renderToStaticMarkup(<DropdownIndicator expanded />);
    expect(expanded).toContain("rotate-180");
    expect(expanded).toContain('data-expanded="true"');
    expect(expanded).toContain('aria-hidden="true"');
  });
});
