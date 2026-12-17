import { renderToStaticMarkup } from "react-dom/server";
import { MemoryRouter } from "react-router-dom";
import { Settings } from "@/components/icons/actions/action-icons";
import { describe, expect, it } from "vitest";
import { PageLayout, PageSubTabs } from "./page-layout";

describe("PageLayout", () => {
  it("supports a two-level navigation template with left navigation and top subNavigation", () => {
    const html = renderToStaticMarkup(
      <MemoryRouter>
        <PageLayout
          title="Settings"
          icon={Settings}
          navigation={<nav aria-label="Primary sections">Primary</nav>}
          subNavigation={
            <PageSubTabs
              ariaLabel="Secondary tabs"
              selected="tokens"
              onSelect={() => {}}
              items={[
                { id: "general", label: "General" },
                { id: "tokens", label: "Tokens" },
              ]}
            />
          }
        >
          <div>Content body</div>
        </PageLayout>
      </MemoryRouter>,
    );
    expect(html).toContain('aria-label="Primary sections"');
    expect(html).toContain('role="tablist"');
    expect(html).toContain('aria-label="Secondary tabs"');
    expect(html).toContain('aria-selected="true"');
    expect(html).toContain("Content body");
    expect(html).toContain("sm:overflow-y-auto");
  });

  it("renders Breadcrumb in the top header when breadcrumb items are provided", () => {
    const html = renderToStaticMarkup(
      <MemoryRouter>
        <PageLayout
          title="Settings"
          icon={Settings}
          breadcrumb={[
            { label: "Settings", onClick: () => {} },
            { label: "Account", onClick: () => {} },
            { label: "Credentials" },
          ]}
        >
          <div>Account content</div>
        </PageLayout>
      </MemoryRouter>,
    );
    expect(html).toContain('aria-label="Breadcrumb"');
    expect(html).toContain("Settings");
    expect(html).toContain("Account");
    expect(html).toContain("Credentials");
    expect(html).toContain('aria-current="page"');
  });

  it("derives the header Breadcrumb automatically from sectionLabel and subSectionLabel", () => {
    const html = renderToStaticMarkup(
      <MemoryRouter>
        <PageLayout
          title="Friends"
          icon={Settings}
          sectionLabel="Requests"
          subSectionLabel="Incoming"
          onRootClick={() => {}}
          onSectionClick={() => {}}
        >
          <div>Requests list</div>
        </PageLayout>
      </MemoryRouter>,
    );
    expect(html).toContain('aria-label="Breadcrumb"');
    expect(html).toContain("Friends");
    expect(html).toContain("Requests");
    expect(html).toContain("Incoming");
  });
});
