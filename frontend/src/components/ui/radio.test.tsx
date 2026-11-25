import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import { ControlSizeProvider } from "./control-size";
import { Radio, RadioGroup } from "./radio";

describe("Radio", () => {
  it("keeps native radio semantics behind the shared visual", () => {
    const html = renderToStaticMarkup(
      <Radio name="visibility" value="public" label="Public" defaultChecked />,
    );
    expect(html).toContain('type="radio"');
    expect(html).toContain('class="peer sr-only"');
    expect(html).toContain("Public");
    const id = /id="([^"]+)"/.exec(html)?.[1];
    expect(id).toBeTruthy();
    expect(html).toContain(`for="${id}"`);
  });

  it("inherits the ambient control size and marks disabled state", () => {
    const html = renderToStaticMarkup(
      <ControlSizeProvider size="comfortable">
        <Radio label="Private" disabled />
      </ControlSizeProvider>,
    );
    expect(html).toContain("min-h-11");
    expect(html).toContain("text-comfortable");
    expect(html).toContain("disabled");
    expect(html).toContain("cursor-not-allowed");
  });
});

describe("RadioGroup", () => {
  it("renders a radiogroup with shared name and single checked option", () => {
    const html = renderToStaticMarkup(
      <RadioGroup
        ariaLabel="Notification mode"
        name="notify"
        value="mentions"
        onChange={() => {}}
        options={[
          { value: "all", label: "All messages" },
          { value: "mentions", label: "Mentions only" },
          { value: "none", label: "Muted", disabled: true },
        ]}
      />,
    );
    expect(html).toContain('role="radiogroup"');
    expect(html).toContain('aria-label="Notification mode"');
    expect(html.match(/name="notify"/g)).toHaveLength(3);
    expect(html.match(/checked=""/g)).toHaveLength(1);
    expect(html).toContain("disabled");
  });

  it("exposes group-level validation error", () => {
    const html = renderToStaticMarkup(
      <RadioGroup
        ariaLabel="Plan"
        value="free"
        onChange={() => {}}
        error="Select a plan"
        options={[{ value: "free", label: "Free" }]}
      />,
    );
    expect(html).toContain('aria-invalid="true"');
    expect(html).toContain('role="alert"');
    expect(html).toContain("Select a plan");
  });
});
