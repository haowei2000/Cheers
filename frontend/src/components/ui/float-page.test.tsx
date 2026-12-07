import { renderToStaticMarkup } from "react-dom/server";
import { Settings } from "@/components/icons/actions/action-icons";
import { describe, expect, it } from "vitest";
import { FloatPage } from "./float-page";
import { PageSubTabs } from "./page-layout";

describe("FloatPage", () => {
  it("renders a floating window with PageLayout navigation and subNavigation slots", () => {
    const html = renderToStaticMarkup(
      <FloatPage
        title="Settings"
        icon={Settings}
        onClose={() => {}}
        navigation={<nav aria-label="Settings nav">Nav</nav>}
        subNavigation={
          <PageSubTabs
            ariaLabel="Settings tabs"
            selected="general"
            onSelect={() => {}}
            items={[
              { id: "general", label: "General" },
              { id: "security", label: "Security" },
            ]}
          />
        }
      >
        <div>FloatPage body</div>
      </FloatPage>,
    );
    expect(html).toContain("Settings");
    expect(html).toContain('aria-label="Settings nav"');
    expect(html).toContain('role="tablist"');
    expect(html).toContain("FloatPage body");
  });
});
