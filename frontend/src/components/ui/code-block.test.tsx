import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import { CodeBlock } from "./code-block";

describe("CodeBlock", () => {
  it("renders monospace code on semantic surface with optional copy button", () => {
    const html = renderToStaticMarkup(
      <CodeBlock code="pnpm --dir frontend ui-pyramid" copyable copyLabel="Copy command" />,
    );
    expect(html).toContain("font-code");
    expect(html).toContain("bg-control");
    expect(html).toContain("pnpm --dir frontend ui-pyramid");
    expect(html).toContain('aria-label="Copy command"');
  });

  it("supports canvas surface without copy button", () => {
    const html = renderToStaticMarkup(<CodeBlock code="SECRET_KEY" surface="canvas" />);
    expect(html).toContain("bg-canvas");
    expect(html).not.toContain("<button");
  });
});
