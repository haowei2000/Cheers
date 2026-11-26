import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import { TextLink } from "./text-link";

describe("TextLink", () => {
  it("renders external target/rel and icon when configured", () => {
    const html = renderToStaticMarkup(
      <TextLink href="https://example.com" external externalIcon>
        Privacy
      </TextLink>,
    );
    expect(html).toContain('target="_blank"');
    expect(html).toContain('rel="noreferrer"');
    expect(html).toContain("Privacy");
    expect(html).toContain("<svg");
  });

  it("supports accent tone without forcing external attributes", () => {
    const html = renderToStaticMarkup(
      <TextLink href="otpauth://totp/test" tone="accent">
        Open authenticator app
      </TextLink>,
    );
    expect(html).not.toContain('target="_blank"');
    expect(html).toContain("text-accent-300");
  });
});
