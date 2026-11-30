import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import { ContentPreview } from "./content-preview";

describe("ContentPreview", () => {
  it("renders markdown content using MarkdownRenderer", () => {
    const html = renderToStaticMarkup(
      <ContentPreview content="# Heading\n\nSome **bold** text." language="markdown" />,
    );
    expect(html).toContain("<h1");
    expect(html).toContain("Heading");
    expect(html).toContain("<strong>bold</strong>");
  });

  it("highlights yaml and code files using font-code and highlight.js", () => {
    const html = renderToStaticMarkup(
      <ContentPreview content={"name: cheers\nreplicas: 2"} filename="deploy.yml" copyable />,
    );
    expect(html).toContain("font-code");
    expect(html).toContain("hljs");
    expect(html).toContain("language-yaml");
    expect(html).toContain('aria-label="Copy content"');
  });
});
