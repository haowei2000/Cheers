import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import { Stepper } from "./stepper";

describe("Stepper", () => {
  it("marks only the current step with aria-current='step' and renders completed check", () => {
    const html = renderToStaticMarkup(
      <Stepper steps={["Choose bot", "Connect host", "Verify"]} currentStep={1} />,
    );
    expect(html).toContain("<nav");
    expect(html).toContain("<ol");
    expect(html.match(/aria-current="step"/g)).toHaveLength(1);
    expect(html).toContain("bg-emphasis");
    expect(html).toContain("bg-control");
    expect(html).toContain("lucide-check");
  });
});
