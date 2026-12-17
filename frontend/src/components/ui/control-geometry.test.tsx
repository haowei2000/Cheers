import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import { Button } from "./button";
import { slotActionLabels } from "@/components/icons/actions/action-labels";
import { InputWithLeadingIcon } from "./input-with-leading-icon";
import { Select } from "./select";
import { ControlTrigger } from "./control-trigger";

describe("shared control geometry", () => {
  it("defaults buttons to compact content-width geometry and supports explicit slot widths", () => {
    const short = renderToStaticMarkup(<Button>OK</Button>);
    const slotText = renderToStaticMarkup(<Button controlWidth="slot" controlSize="regular">OK</Button>);
    const iconText = renderToStaticMarkup(<Button content="iconText"><span aria-hidden>+</span>Add</Button>);
    const slotIconText = renderToStaticMarkup(<Button content="iconText" controlWidth="slot"><span aria-hidden>+</span>Add</Button>);
    const icon = renderToStaticMarkup(<Button content="icon" aria-label="Add"><span aria-hidden>+</span></Button>);

    expect(short).toContain("w-auto");
    expect(short).toContain("h-7");
    expect(short).toContain("justify-center");
    expect(slotText).toContain("w-24");
    expect(slotText).toContain("h-9");
    expect(iconText).toContain("w-auto");
    expect(iconText).toContain('data-button-slot="icon"');
    expect(iconText).toContain('data-button-slot="label"');
    expect(iconText).toContain("h-7 w-7");
    expect(iconText).toContain("pl-1 pr-3");
    expect(iconText).toContain("gap-0");
    expect(slotIconText).toContain("w-32");
    expect(icon).toContain("h-7 w-7");
    expect(short).toContain("text-regular");
    expect(iconText).toContain("text-regular");
    expect(icon).toContain("text-regular");
  });

  it("requires an explicit fill mode for container-width actions", () => {
    const markup = renderToStaticMarkup(<Button controlWidth="fill">Continue</Button>);
    expect(markup).toContain("w-full");
    expect(markup).not.toContain("w-24");
  });

  it("renders ActionKey labels and keeps every Latin label within the iconText slot budget", () => {
    const markup = renderToStaticMarkup(
      <Button content="iconText" action="create" aria-label="Create a new discussion"><span aria-hidden>+</span></Button>,
    );
    expect(markup).toContain("Create");
    expect(markup).toContain('data-button-slot="label"');
    expect(markup).not.toContain('data-button-slot="label" class="inline-flex min-w-0 flex-1 items-center justify-center self-stretch px-3">New discussion');
    // The budget is a property of the fixed 128px slot, so it applies to the
    // slot registry only. Fill-width actions carry unabbreviated copy.
    for (const label of Object.values(slotActionLabels)) {
      expect(label.split(/\s+/)).toHaveLength(label.includes(" ") ? 2 : 1);
      expect(label.length).toBeLessThanOrEqual(8);
    }
  });

  it("drops no author-written label when an iconText button carries an action key", () => {
    expect(() =>
      renderToStaticMarkup(
        <Button content="iconText" action="create"><span aria-hidden>+</span>New discussion</Button>,
      ),
    ).toThrow(/never render/);
  });

  it("keeps fill-only action labels off the fixed slot", () => {
    expect(() =>
      renderToStaticMarkup(<Button content="iconText" action="continueWithApple" />),
    ).toThrow(/controlWidth="fill"/);
    const filled = renderToStaticMarkup(
      <Button content="iconText" action="continueWithApple" controlWidth="fill" />,
    );
    expect(filled).toContain("Continue with Apple");
  });

  it("keeps a specific text label when an action key is also provided", () => {
    const markup = renderToStaticMarkup(
      <Button action="setup">Add host</Button>,
    );
    expect(markup).toContain("Add host");
    expect(markup).not.toContain(">Set up<");
  });

  it("owns leading-icon field padding inside the shared input composite", () => {
    const markup = renderToStaticMarkup(
      <InputWithLeadingIcon leading={<span aria-hidden>#</span>} aria-label="Channel name" />,
    );
    expect(markup).toContain("px-3");
    expect(markup).toContain("pl-9");
  });

  it("keeps toolbar selects in the shared slot width", () => {
    const markup = renderToStaticMarkup(
      <Select controlWidth="slot" aria-label="Workspace"><option>Personal</option></Select>,
    );
    expect(markup).toContain("w-24");
    expect(markup).toContain("h-9");
    expect(markup).toContain("text-regular");
  });

  it("supports an icon-sized select without product-level width overrides", () => {
    const markup = renderToStaticMarkup(
      <Select controlWidth="icon" aria-label="Add scene"><option>Add scene</option></Select>,
    );
    expect(markup).toContain("h-9");
    expect(markup).toContain("w-9");
    expect(markup).not.toContain("w-32");
  });

  it("keeps resting selects filled without a border and reveals outline on focus", () => {
    const markup = renderToStaticMarkup(
      <Select aria-label="Role"><option>Member</option></Select>,
    );
    expect(markup).toContain('aria-haspopup="listbox"');
    expect(markup).toContain("bg-control/60");
    expect(markup).toContain("ring-transparent");
    expect(markup).toContain("focus-visible:ring-2");
  });

  it("supports compact content-width control triggers with matching typography and height", () => {
    const defaultTrigger = renderToStaticMarkup(<ControlTrigger>Default</ControlTrigger>);
    const compactContent = renderToStaticMarkup(
      <ControlTrigger controlSize="compact" controlWidth="content">
        2
      </ControlTrigger>,
    );

    expect(defaultTrigger).toContain("w-24");
    expect(defaultTrigger).toContain("h-9");
    expect(defaultTrigger).toContain("text-regular");

    expect(compactContent).toContain("w-auto");
    expect(compactContent).toContain("px-2");
    expect(compactContent).toContain("h-7");
    expect(compactContent).toContain("text-compact");
    expect(compactContent).not.toContain("w-24");
  });

  it("keeps every icon+text label beside its icon, including surfaced and fill-width actions", () => {
    const label = (markup: string) => markup.match(/data-button-slot="label" class="([^"]+)"/)?.[1] ?? "";
    for (const variant of ["primary", "emphasis", "secondary", "plain", "ghost", "danger", "destructive"] as const) {
      const markup = renderToStaticMarkup(<Button variant={variant} content="iconText" action="revoke"><span /></Button>);
      expect(label(markup)).toContain("justify-start");
      expect(label(markup)).not.toContain("justify-center");
    }
    const fill = renderToStaticMarkup(<Button variant="plain" content="iconText" controlWidth="fill" label="Row"><span /></Button>);
    expect(label(fill)).toContain("justify-start");
  });

  it("outlines the destructive variant but keeps row-level danger quiet", () => {
    const destructive = renderToStaticMarkup(<Button variant="destructive" content="iconText" action="delete"><span /></Button>);
    expect(destructive).toContain("ring-danger-400/60");
    const danger = renderToStaticMarkup(<Button variant="danger" content="iconText" action="revoke"><span /></Button>);
    expect(danger).not.toContain("ring-danger-400/60");
  });
});
