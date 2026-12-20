import { describe, it, expect } from "vitest";
import { renderToStaticMarkup } from "react-dom/server";
import { ChannelToolbar } from "./ChannelToolbar";

const defaultProps = {
  channelId: "test-channel",
  isDm: false,
  memberCount: 5,
  onlineCount: 2,
  filesOpen: false,
  workspaceOpen: false,
  viewBoardOpen: false,
  workbenchOpen: true,
  onManage: () => {},
  onToggleFiles: () => {},
  onToggleWorkspace: () => {},
  onToggleViewBoard: () => {},
  onToggleWorkbench: () => {},
  boards: [],
  onOpenBoard: () => {},
};

describe("ChannelToolbar", () => {
  it("renders roster button with count and aria labels", () => {
    const markup = renderToStaticMarkup(<ChannelToolbar {...defaultProps} />);

    expect(markup).not.toContain("ROSTER");
    expect(markup).toContain(">5</span>");
    expect(markup).toContain('aria-label="Channel roster: 5 members, 2 online"');
  });

  it("orders toolbar controls as icon+text, then icon-only, then settings", () => {
    const markup = renderToStaticMarkup(<ChannelToolbar {...defaultProps} />);

    const viewBoardPos = markup.indexOf('aria-label="ViewBoard"');
    const rosterPos = markup.indexOf('aria-label="Channel roster:');
    const artifactsPos = markup.indexOf('aria-label="Artifacts"');
    const hostPos = markup.indexOf('aria-label="Remote workspace"');
    const boardsPos = markup.indexOf('aria-label="Boards"');
    const settingsPos = markup.indexOf('aria-label="Channel settings"');

    expect(viewBoardPos).toBeGreaterThan(-1);
    expect(rosterPos).toBeGreaterThan(viewBoardPos);
    expect(artifactsPos).toBeGreaterThan(rosterPos);
    expect(hostPos).toBeGreaterThan(artifactsPos);
    expect(boardsPos).toBeGreaterThan(hostPos);
    expect(settingsPos).toBeGreaterThan(boardsPos);
    expect(markup).toContain('data-selected="true"');
  });

  it("omits layout actions section from panels popover", () => {
    const markup = renderToStaticMarkup(<ChannelToolbar {...defaultProps} />);

    expect(markup).not.toContain("Save layout for channel");
    expect(markup).not.toContain("Reset to channel layout");
  });

  it("renders channel settings button in non-DM channels", () => {
    const markup = renderToStaticMarkup(<ChannelToolbar {...defaultProps} />);

    expect(markup).toContain('aria-label="Channel settings"');
  });

  it("omits channel settings button in DM channels", () => {
    const markup = renderToStaticMarkup(<ChannelToolbar {...defaultProps} isDm={true} />);

    expect(markup).not.toContain('aria-label="Channel settings"');
  });
});
