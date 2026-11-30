import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import { AutoSaveSection, ExplicitSaveForm } from "./settings-form";

describe("AutoSaveSection", () => {
  it("renders quiet Saving and Saved indicators without a Save button", () => {
    const savingHtml = renderToStaticMarkup(
      <AutoSaveSection title="Profile" saveState="saving">
        <div>Field</div>
      </AutoSaveSection>,
    );
    expect(savingHtml).toContain("Saving…");
    expect(savingHtml).not.toContain('type="submit"');

    const savedHtml = renderToStaticMarkup(
      <AutoSaveSection title="Profile" saveState="saved">
        <div>Field</div>
      </AutoSaveSection>,
    );
    expect(savedHtml).toContain("Saved");
  });
});

describe("ExplicitSaveForm", () => {
  it("renders an explicit Save button and shows Cancel only when dirty", () => {
    const cleanHtml = renderToStaticMarkup(
      <ExplicitSaveForm title="Credentials" dirty={false} onSave={() => {}} onDiscard={() => {}}>
        <div>Field</div>
      </ExplicitSaveForm>,
    );
    expect(cleanHtml).toContain('type="submit"');
    expect(cleanHtml).not.toContain("Discard changes");

    const dirtyHtml = renderToStaticMarkup(
      <ExplicitSaveForm title="Credentials" dirty onSave={() => {}} onDiscard={() => {}}>
        <div>Field</div>
      </ExplicitSaveForm>,
    );
    expect(dirtyHtml).toContain("Discard changes");
  });
});
