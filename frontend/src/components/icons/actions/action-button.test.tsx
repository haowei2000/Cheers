import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import { ActionButton } from "@/components/icons";

describe("ActionButton", () => {
  it.each(["request", "copy", "open", "refresh", "retry"] as const)("keeps card %s icon-only with an accessible name and tooltip", (action) => {
    const markup = renderToStaticMarkup(<ActionButton action={action} context="resourceCard" controlSize="compact" accessibleLabel={`${action} report`} />);
    expect(markup).toContain('data-button-content="icon"');
    expect(markup).toContain('data-control-size="compact"');
    expect(markup).toContain(`aria-label="${action} report"`);
    expect(markup).toContain(`title="${action} report"`);
    expect(markup).not.toContain('data-button-slot="label"');
  });
  it("keeps full-form save visible and primary", () => {
    const markup = renderToStaticMarkup(
      <ActionButton action="save" context="form" accessibleLabel="Save profile" />,
    );
    expect(markup).toContain('aria-label="Save profile"');
    expect(markup).toContain('data-button-content="iconText"');
    expect(markup).toContain(">Save</span>");
    expect(markup).toContain('data-button-slot="icon"');
  });

  it("uses a contextual icon-only name for inline save", () => {
    const markup = renderToStaticMarkup(
      <ActionButton action="save" context="inlineEdit" accessibleLabel="Save channel purpose" />,
    );
    expect(markup).toContain('aria-label="Save channel purpose"');
    expect(markup).toContain('data-button-content="icon"');
    expect(markup).not.toContain('data-button-slot="label"');
  });

  it("keeps dialog cancel as a visible text action", () => {
    const markup = renderToStaticMarkup(<ActionButton action="cancel" context="dialog" />);
    expect(markup).toContain('data-button-content="text"');
    expect(markup).toContain("Cancel");
  });

  it("keeps destructive confirmation explicit", () => {
    const markup = renderToStaticMarkup(
      <ActionButton action="delete" context="confirmation" aria-label="Delete channel" />,
    );
    expect(markup).toContain('aria-label="Delete channel"');
    expect(markup).toContain('data-button-content="iconText"');
    expect(markup).toContain(">Delete</span>");
  });

  it("uses an icon-only close button for window chrome", () => {
    const markup = renderToStaticMarkup(
      <ActionButton action="close" context="windowChrome" accessibleLabel="Close settings" />,
    );
    expect(markup).toContain('aria-label="Close settings"');
    expect(markup).toContain('data-button-content="icon"');
    expect(markup).toContain('data-control-size="compact"');
  });

  it("uses labelled icon-only actions in toolbars", () => {
    const markup = renderToStaticMarkup(
      <ActionButton action="add" context="toolbar" accessibleLabel="Add bot" />,
    );
    expect(markup).toContain('aria-label="Add bot"');
    expect(markup).toContain('title="Add bot"');
    expect(markup).toContain('data-button-content="icon"');
    expect(markup).not.toContain('data-button-slot="label"');

    const searchMarkup = renderToStaticMarkup(
      <ActionButton action="search" context="toolbar" accessibleLabel="Search discussions" />,
    );
    expect(searchMarkup).toContain('aria-label="Search discussions"');
    expect(searchMarkup).toContain('title="Search discussions"');
    expect(searchMarkup).toContain('data-button-content="icon"');
    expect(searchMarkup).toContain('data-control-size="compact"');
  });

  it("keeps disabled security actions labelled and legible", () => {
    const markup = renderToStaticMarkup(
      <ActionButton
        action="update"
        context="security"
        accessibleLabel="Update account password"
        disabled
      />,
    );
    expect(markup).toContain('data-button-content="iconText"');
    expect(markup).toContain(">Update</span>");
    expect(markup).toContain("font-utility");
    expect(markup).toContain("text-regular");
    expect(markup).toContain("bg-content-strong");
    expect(markup).toContain("text-content-on-light");
    expect(markup).not.toContain("bg-indigo-100");
    expect(markup).toContain("disabled:opacity-50");
  });

  it("keeps settings actions on dark surfaces", () => {
    const enable = renderToStaticMarkup(
      <ActionButton action="enable" context="settings" accessibleLabel="Turn on notifications" />,
    );
    const retry = renderToStaticMarkup(
      <ActionButton action="retry" context="settings" />,
    );
    expect(enable).toContain("bg-content-strong");
    expect(enable).toContain("text-content-on-light");
    expect(retry).toContain("bg-control");
  });

  it("keeps recovery actions labelled, secondary, and regular", () => {
    const markup = renderToStaticMarkup(
      <ActionButton action="check" context="recovery" accessibleLabel="Check host" />,
    );
    expect(markup).toContain('data-button-content="iconText"');
    expect(markup).toContain('data-control-size="regular"');
    expect(markup).toContain("bg-control");
    expect(markup).toContain(">Check</span>");
  });

  it("uses secondary and danger tones for security row actions", () => {
    const link = renderToStaticMarkup(
      <ActionButton action="link" context="security" accessibleLabel="Link Google" />,
    );
    const unlink = renderToStaticMarkup(
      <ActionButton action="unlink" context="security" accessibleLabel="Unlink Google" />,
    );
    expect(link).toContain("bg-control");
    expect(link).toContain(">Link</span>");
    expect(unlink).toContain("text-danger-400");
    expect(unlink).toContain(">Unlink</span>");
  });

  it("uses registered full labels for account action launchers", () => {
    const changePassword = renderToStaticMarkup(
      <ActionButton action="changePassword" context="security" controlWidth="fill" />,
    );
    const twoFactor = renderToStaticMarkup(
      <ActionButton action="manageTwoFactor" context="security" controlWidth="fill" />,
    );

    expect(changePassword).toContain(">Change password</span>");
    expect(changePassword).toContain("w-full");
    expect(changePassword).toContain('data-button-slot="icon"');
    expect(changePassword).toContain('data-button-slot="label"');
    expect(twoFactor).toContain(">2FA settings</span>");
  });
});
