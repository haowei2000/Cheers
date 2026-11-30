import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import { Breadcrumb } from "./breadcrumb";
import { ControlSizeProvider } from "./control-size";

describe("Breadcrumb", () => {
  it("renders landmark navigation with ordered list and current-page semantics on the last item", () => {
    const html = renderToStaticMarkup(
      <Breadcrumb
        items={[
          { label: "Workspace", href: "/workspace" },
          { label: "Settings", onClick: () => {} },
          { label: "Members" },
        ]}
      />,
    );
    expect(html).toContain("<nav");
    expect(html).toContain('aria-label="Breadcrumb"');
    expect(html).toContain("<ol");
    expect(html).toContain('href="/workspace"');
    expect(html).toContain('type="button"');
    expect(html).toContain('aria-current="page"');
    expect(html.match(/aria-current="page"/g)).toHaveLength(1);
    expect(html.match(/<li\b/g)).toHaveLength(3);
    expect(html).toContain('aria-hidden="true"');
  });

  it("supports custom separator and ariaLabel", () => {
    const html = renderToStaticMarkup(
      <Breadcrumb
        ariaLabel="File path"
        separator="/"
        items={[{ label: "src", href: "#src" }, { label: "App.tsx" }]}
      />,
    );
    expect(html).toContain('aria-label="File path"');
    expect(html).toContain(">/<");
  });

  it("inherits the ambient control size", () => {
    const html = renderToStaticMarkup(
      <ControlSizeProvider size="comfortable">
        <Breadcrumb items={[{ label: "Home", href: "/" }, { label: "Profile" }]} />
      </ControlSizeProvider>,
    );
    expect(html).toContain("text-comfortable");
    expect(html).toContain("min-h-11");
  });
});
